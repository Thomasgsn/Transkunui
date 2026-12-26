use crate::model::{HOP, Model, RATE, TRACKS, WINDOW};
use anyhow::{Result, ensure};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

const PAD: usize = 8 * RATE;
const STEP: usize = PAD.next_multiple_of(HOP);

#[derive(Debug)]
struct Event {
    start: f64,
    end: f64,
    velocity: u8,
    complete: bool,
}

// Backward semi-Markov Viterbi. Skipping a frame has zero cost in this model.
fn intervals(scores: &[f32], n: usize, mut start: usize) -> Vec<(usize, usize)> {
    let mut next = vec![0; n];
    let mut value = vec![0f32; n + 1];
    for i in (0..n).rev() {
        let row = &scores[i * n..(i + 1) * n];
        let mut best = value[i + 1];
        for j in i + 1..n {
            let v = value[j] + row[j];
            if v > best {
                best = v;
                next[i] = j;
            }
        }
        value[i] = best + row[i].max(0.);
    }
    let mut out = Vec::new();
    while start < n {
        if scores[start * n + start] > 0. {
            out.push((start, start));
        }
        let end = next[start];
        if end > 0 {
            out.push((start, end));
            start = end;
        } else {
            start += 1;
        }
    }
    out
}

// Centered mean of a continuous Bernoulli, with its finite limit around zero.
fn offset(logit: f32) -> f64 {
    let x = f64::from(logit);
    let mean = if x.abs() < 0.001 {
        x / 12.
    } else {
        0.5 / (x / 2.).tanh() - 1. / x
    };
    (mean / 0.99).clamp(-0.5, 0.5)
}

pub fn convert(model: &Model, audio: &[f32]) -> Result<(Vec<u8>, usize)> {
    let _guard = tch::no_grad_guard();
    let mut tracks: Vec<Vec<Event>> = (0..TRACKS).map(|_| Vec::new()).collect();
    let mut starts = [PAD / HOP; TRACKS];
    let mut samples = vec![0f32; WINDOW];
    for base in (0..audio.len() + PAD * 2).step_by(STEP) {
        let first = base.saturating_sub(PAD);
        if first >= audio.len() {
            break;
        }
        let dst = PAD.saturating_sub(base);
        let len = (WINDOW - dst).min(audio.len() - first);
        samples.fill(0.);
        samples[dst..dst + len].copy_from_slice(&audio[first..first + len]);
        let ctx = model.encode(&samples);
        let n = ctx.size()[1] as usize;
        let scores = model.scores(&ctx);
        let mut matrix = vec![0f32; n * n];
        let mut paths = Vec::new();
        let mut indices = Vec::new();
        for (k, start) in starts.iter_mut().enumerate() {
            scores.get(k as i64).copy_data(&mut matrix, n * n);
            let path = intervals(&matrix, n, *start);
            for &(a, b) in &path {
                indices.push(((k * n + a) as i64, (k * n + b) as i64));
            }
            paths.push(path);
            *start = 0;
        }
        if indices.is_empty() {
            continue;
        }
        let mut attrs = model.attributes(&ctx, &indices).into_iter();
        let origin = (base as f64 - PAD as f64) / RATE as f64;
        for (k, path) in paths.into_iter().enumerate() {
            let mut last_end = 0f64;
            for (a, b) in path {
                let p = attrs.next().unwrap();
                let onset = a > 0 || p[3] > 0.;
                let complete = b < (WINDOW + HOP / 2) / HOP || p[4] > 0.;
                if complete {
                    starts[k] = b.saturating_sub(STEP / HOP);
                }
                let time = |i: usize, v| (i as f64 + offset(v)) * HOP as f64 / RATE as f64;
                let start = time(a, p[1]).max(last_end);
                last_end = time(b, p[2]).max(start + 1e-8);
                let event = Event {
                    start: (origin + start).max(0.),
                    end: (origin + last_end).max(0.),
                    velocity: p[0] as u8,
                    complete,
                };
                if let Some(last) = tracks[k].last_mut()
                    && event.start < last.end
                {
                    if onset {
                        *last = event;
                    } else {
                        last.end = last.end.max(event.end);
                        last.complete = complete;
                    }
                } else if onset {
                    tracks[k].push(event);
                }
            }
        }
    }
    midi(tracks)
}

fn midi(mut tracks: Vec<Vec<Event>>) -> Result<(Vec<u8>, usize)> {
    let mut messages = Vec::new();
    let mut count = 0;
    for (i, events) in tracks.iter_mut().enumerate() {
        if let Some(last) = events.last_mut() {
            last.complete = true;
        }
        for e in events.iter().filter(|e| e.complete && e.end > e.start) {
            let on = (e.start * 1920.).round() as u32;
            let off = ((e.end * 1920.).round() as u32).max(on + 1);
            let velocity = e.velocity.min(127);
            if i < 2 {
                let controller = [64, 67][i].into();
                messages.push((
                    on,
                    1,
                    MidiMessage::Controller {
                        controller,
                        value: velocity.into(),
                    },
                ));
                messages.push((
                    off,
                    0,
                    MidiMessage::Controller {
                        controller,
                        value: 0.into(),
                    },
                ));
            } else {
                let key = (i as u8 + 19).into();
                messages.push((
                    on,
                    1,
                    MidiMessage::NoteOn {
                        key,
                        vel: velocity.max(1).into(),
                    },
                ));
                messages.push((off, 0, MidiMessage::NoteOff { key, vel: 0.into() }));
                count += 1;
            }
        }
    }
    ensure!(
        count > 0,
        "No notes detected. Try a clearer solo piano recording."
    );
    messages.sort_by_key(|m| (m.0, m.1));
    let mut smf = Smf::new(Header::new(
        Format::SingleTrack,
        Timing::Metrical(960.into()),
    ));
    let mut track = vec![TrackEvent {
        delta: 0.into(),
        kind: TrackEventKind::Meta(MetaMessage::Tempo(500000.into())),
    }];
    let mut tick = 0;
    for (time, _, message) in messages {
        track.push(TrackEvent {
            delta: (time - tick).into(),
            kind: TrackEventKind::Midi {
                channel: 0.into(),
                message,
            },
        });
        tick = time;
    }
    track.push(TrackEvent {
        delta: 0.into(),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    smf.tracks.push(track);
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)?;
    Ok((bytes, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backward_path() {
        assert_eq!(
            intervals(&[0., 2., 3., 0., 0., 2., 0., 0., 1.], 3, 0),
            [(0, 1), (1, 2), (2, 2)]
        );
        assert_eq!(
            intervals(&[0., 2., 3., 0., 0., 2., 0., 0., 1.], 3, 1),
            [(1, 2), (2, 2)]
        );
        assert_eq!(offset(0.), 0.);
    }
    #[test]
    fn pedal_events_have_independent_release_times() {
        let event = |end| Event {
            start: 0.,
            end,
            velocity: 100,
            complete: true,
        };
        let (bytes, count) =
            midi(vec![vec![event(1.)], vec![event(2.)], vec![event(0.5)]]).unwrap();
        assert_eq!(count, 1);
        let smf = Smf::parse(&bytes).unwrap();
        let mut tick = 0;
        let mut pedals = Vec::new();
        for e in &smf.tracks[0] {
            tick += e.delta.as_int();
            if let TrackEventKind::Midi {
                message: MidiMessage::Controller { controller, value },
                ..
            } = e.kind
            {
                pedals.push((tick, controller.as_int(), value.as_int()));
            }
        }
        assert_eq!(
            pedals,
            [(0, 64, 100), (0, 67, 100), (1920, 64, 0), (3840, 67, 0)]
        );
    }

    #[test]
    #[ignore = "requires installed checkpoint"]
    fn chord() {
        tch::set_num_threads(6);
        let model = Model::load(tch::Device::cuda_if_available()).unwrap();
        // Place the onset just before the first overlap boundary.
        let mut samples = vec![0.; RATE * 77 / 10];
        for i in 0..RATE * 3 {
            let t = i as f64 / RATE as f64;
            let mut y = 0.;
            for f in [261.63, 329.63, 392.] {
                for j in 1..8 {
                    let h = j as f64;
                    y += (std::f64::consts::TAU * t * f * h).sin() / h.powf(1.6);
                }
            }
            samples.push((0.15 * y * (-1.3 * t).exp()) as f32);
        }
        samples.extend(vec![0.; RATE / 2]);
        let (bytes, _) = convert(&model, &samples).unwrap();
        let song = Smf::parse(&bytes).unwrap();
        let mut keys: Vec<u8> = song.tracks[0]
            .iter()
            .filter_map(|e| match e.kind {
                TrackEventKind::Midi {
                    message: MidiMessage::NoteOn { key, .. },
                    ..
                } => Some(key.as_int()),
                _ => None,
            })
            .collect();
        let mut elapsed = 0;
        for event in &song.tracks[0] {
            elapsed += event.delta.as_int();
            if let TrackEventKind::Midi {
                message: MidiMessage::NoteOff { .. },
                ..
            } = event.kind
            {
                assert!(elapsed > 10 * 1920, "Held note cut off at segment edge");
            }
        }
        keys.sort();
        assert_eq!(keys, [60, 64, 67]);
    }
}
