use crate::model::RATE;
use anyhow::{Context, Result, ensure};
use rubato::{FftFixedInOut, Resampler};
use std::io::{Cursor, ErrorKind};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions,
    io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

pub fn decode(bytes: Vec<u8>, ext: &str) -> Result<Vec<f32>> {
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut reader = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )?
        .format;
    let track = reader.default_track().context("Missing audio track")?;
    let id = track.id;
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    let mut samples = Vec::new();
    let mut rate = 0;
    loop {
        let packet = match reader.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let data = decoder.decode(&packet)?;
        let spec = *data.spec();
        let channels = spec.channels.count();
        ensure!(
            (1..=2).contains(&channels) && (1000..=192000).contains(&spec.rate),
            "Unsupported channels or sample rate"
        );
        ensure!(
            rate == 0 || rate == spec.rate as usize,
            "Sample rate changed"
        );
        rate = spec.rate as usize;
        ensure!(
            samples.len() + data.frames() <= 1800 * rate,
            "Audio exceeds 30 minutes"
        );
        let mut buf = SampleBuffer::<f32>::new(data.frames() as u64, spec);
        buf.copy_interleaved_ref(data);
        samples.extend(
            buf.samples()
                .chunks_exact(channels)
                .map(|s| s.iter().sum::<f32>() / channels as f32),
        );
    }
    ensure!(
        rate > 0 && samples.len() * 10 >= rate && samples.iter().all(|v| v.is_finite()),
        "Invalid or short input"
    );
    if rate == RATE {
        return Ok(samples);
    }
    let mut resampler = FftFixedInOut::<f32>::new(rate, RATE, 4096, 1)?;
    let delay = resampler.output_delay();
    let length = samples.len() * RATE / rate;
    let mut out = Vec::with_capacity(length + delay);
    for chunk in samples.chunks(resampler.input_frames_next()) {
        out.extend_from_slice(&resampler.process_partial(Some(&[chunk]), None)?[0]);
    }
    while out.len() < delay + length {
        out.extend_from_slice(&resampler.process_partial::<&[f32]>(None, None)?[0]);
    }
    out.drain(..delay);
    out.truncate(length);
    Ok(out)
}

#[test]
fn rejects_invalid_audio() {
    assert!(decode(vec![0; 64], "wav").is_err());
}
