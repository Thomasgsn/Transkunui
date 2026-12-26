//! Inference for the Transkun 2.0 checkpoint (Yujia Yan and Zhiyao Duan).
use anyhow::{Result, ensure};
use std::{collections::HashMap, fs::File, io::Read};
use tch::{Device, Kind, Tensor};
use zip::ZipArchive;

pub const RATE: usize = 44100;
pub const HOP: usize = 1024;
pub const WINDOW: usize = 16 * RATE;
pub const TRACKS: usize = 90;
pub struct Model {
    weights: HashMap<String, Tensor>,
    device: Device,
}

impl Model {
    pub fn load(device: Device) -> Result<Self> {
        // The fixed manifest indexes contiguous float32 storages directly.
        // Never execute the pickle embedded in a checkpoint.
        let layout: HashMap<String, (usize, Vec<i64>)> =
            serde_json::from_str(include_str!("weights.json"))?;
        let installed = std::env::current_exe()?.parent().unwrap().join("../2.0.pt");
        let checkpoint = if installed.is_file() {
            installed
        } else {
            ".native/2.0.pt".into()
        };
        let mut archive = ZipArchive::new(File::open(checkpoint)?)?;
        let mut weights = HashMap::new();
        for (name, (idx, shape)) in layout {
            let mut raw = archive.by_name(&format!("2.0/data/{idx}"))?;
            ensure!(
                raw.size() == 4 * shape.iter().product::<i64>() as u64,
                "Unexpected shape for {name}"
            );
            let mut buf = vec![0; raw.size() as usize];
            raw.read_exact(&mut buf)?;
            let t = Tensor::f_from_data_size(&buf, &shape, Kind::Float)?.f_to_device(device)?;
            weights.insert(name, t);
        }
        Ok(Self { weights, device })
    }

    fn w(&self, key: &str) -> &Tensor {
        &self.weights[key]
    }
    fn pair(&self, name: &str) -> (&Tensor, Option<&Tensor>) {
        (
            self.w(&format!("{name}.weight")),
            Some(self.w(&format!("{name}.bias"))),
        )
    }
    fn linear(&self, name: &str, x: &Tensor) -> Tensor {
        let (w, b) = self.pair(name);
        x.linear(w, b)
    }
    fn mlp(&self, name: &str, x: &Tensor) -> Tensor {
        self.linear(
            &format!("{name}.3"),
            &self.linear(&format!("{name}.0"), x).gelu("none"),
        )
    }
    fn range(&self, n: i64) -> Tensor {
        Tensor::arange(n, (Kind::Float, self.device))
    }
    fn position(&self, suffix: &str, coords: &[Tensor]) -> Tensor {
        let name = format!("backbone.posEmbedBuilder{suffix}");
        let grid = Tensor::stack(&Tensor::meshgrid_indexing(coords, "ij"), -1);
        let phase = self.linear(&format!("{name}.proj"), &grid);
        let z = phase.cos() / ((phase.size().last().unwrap() / 2) as f64).sqrt();
        self.mlp(&format!("{name}.mlp"), &z)
    }
    fn features(&self, samples: &[f32]) -> Tensor {
        let x = Tensor::from_slice(samples)
            .to_device(self.device)
            .constant_pad_nd([2048, 2048 + (WINDOW.next_multiple_of(HOP) - WINDOW) as i64])
            .unfold(0, 4096, HOP as i64);
        let x = (&x - x.mean(Kind::Float)) / (x.std(true) + 1e-8);
        let win = self.w("framewiseFeatureExtractor.spectrogramExtractor.win");
        let center = self
            .w("framewiseFeatureExtractor.spectrogramExtractor.winGen.center")
            .sigmoid();
        let sigma = self
            .w("framewiseFeatureExtractor.spectrogramExtractor.winGen.sigma")
            .sigmoid();
        let norm = (self.range(4096).unsqueeze(1) - center * 4096.) / (sigma * 2048.);
        let windows = Tensor::cat(&[win.unsqueeze(0), (norm.square() * -0.5).exp().tr()], 0);
        let power = (x.unsqueeze(1) * windows)
            .fft_rfft(None, -1, "ortho")
            .abs()
            .square();
        let mel = power.matmul(self.w("framewiseFeatureExtractor.freq2mels"));
        let eps = 1e-5_f64;
        (((mel + eps).log() - eps.ln()) / (-eps.ln()))
            .permute([1, 0, 2])
            .unsqueeze(0)
    }
    fn downsample(&self, x: &Tensor) -> Tensor {
        let (w, b) = self.pair("backbone.inputConv");
        let pos = self.position("", &[self.range(229)]).tr().unsqueeze(1);
        let mut h = (x.conv2d(w, b, 1, 1, 1, 1) + pos).constant_pad_nd([2, 1, 4, 3]);
        for (idx, stride) in [(1, [2, 1]), (5, [2, 2]), (9, [2, 2]), (13, [1, 1])] {
            let (w, b) = self.pair(&format!("backbone.downConv.{idx}"));
            h = h.conv2d(w, b, stride, 1, 1, 1);
            let (w, b) = self.pair(&format!("backbone.downConv.{}", idx + 1));
            h = h.group_norm(4, Some(w), b, 1e-5, true);
            if idx != 13 {
                h = h.gelu("none");
            }
        }
        h.permute([0, 2, 3, 1]).constant_pad_nd([0, 0, 1, 0, 1, 0])
    }
    fn norm(x: &Tensor) -> Tensor {
        x * (x.square().mean_dim(-1, true, Kind::Float) + 1e-6).rsqrt()
    }
    fn block(&self, layer: usize, axis: char, x: &Tensor, memory: &Tensor) -> Tensor {
        let base = format!("backbone.encoderLayers.{layer}");
        let att = format!("{base}.mhaBlock{axis}");
        let ff = format!("{base}.fnnBlock{axis}");
        let project = |input: &Tensor, k: char| {
            input
                .matmul(self.w(&format!("{att}.module.{k}_proj_weight")))
                .unflatten(-1, [8, 32])
                .transpose(-2, -3)
        };
        let q = project(&Self::norm(x), 'q');
        let k = project(memory, 'k');
        let v = project(memory, 'v');
        let value = Tensor::scaled_dot_product_attention(
            &q,
            &k,
            &v,
            None::<&Tensor>,
            0.,
            false,
            None,
            false,
        )
        .transpose(-2, -3)
        .flatten(-2, -1);
        let h = x + self.linear(&format!("{att}.module.out_proj"), &value)
            * self.w(&format!("{att}.scale"));
        &h + self.mlp(&format!("{ff}.module"), &Self::norm(&h)) * self.w(&format!("{ff}.scale"))
    }

    pub fn encode(&self, samples: &[f32]) -> Tensor {
        let x = self.features(samples);
        let h = self.downsample(&x);
        let (_, t, f, _) = h.size4().unwrap();
        let pitches = Tensor::from_slice(&[-64f32, -67.]).to_device(self.device);
        let tracks = Tensor::cat(&[pitches, self.range(88) + 21.], 0);
        let pos = self.position("AttnTF", &[self.range(t), self.range(f)]);
        let target = self
            .position("AttnTE", &[self.range(t), tracks])
            .unsqueeze(0);
        let mut all = Tensor::cat(&[h + pos, target], 2);
        // Both attention axes use the original layer input for keys and values.
        for layer in 0..6 {
            let freq = self.block(layer, 'F', &all, &all);
            all = self
                .block(layer, 'T', &freq.transpose(1, 2), &all.transpose(1, 2))
                .transpose(1, 2);
        }
        let target = all
            .squeeze_dim(0)
            .narrow(0, 1, t - 1)
            .narrow(1, f, TRACKS as i64)
            .permute([1, 2, 0]);
        let (w, b) = self.pair("backbone.upConv1dSkip");
        target
            .conv_transpose1d(w, b, 8, 0, 0, 1, 1)
            .narrow(2, 0, x.size()[2])
            .transpose(1, 2)
    }

    // One score matrix per pitch, indexed by start and then end.
    pub fn scores(&self, ctx: &Tensor) -> Tensor {
        let map = self.linear("scorer.map.0", ctx);
        let ends = map.narrow(-1, 0, 256) / 16.;
        let starts = map.narrow(-1, 256, 256);
        let time = self.range(ctx.size()[1]);
        let lengths = (time.unsqueeze(1) - time.unsqueeze(0)).abs();
        let scores = ends.matmul(&starts.transpose(-1, -2)) * lengths
            + map.select(-1, 512).diag_embed(0, -2, -1);
        scores.transpose(1, 2).contiguous().to_device(Device::Cpu)
    }

    pub fn attributes(&self, ctx: &Tensor, indices: &[(i64, i64)]) -> Vec<Vec<f32>> {
        let lookup = |ids: Vec<i64>| {
            ctx.flatten(0, 1)
                .index_select(0, &Tensor::from_slice(&ids).to_device(self.device))
        };
        let a = lookup(indices.iter().map(|p| p.0).collect());
        let b = lookup(indices.iter().map(|p| p.1).collect());
        let features = Tensor::cat(&[&a, &b, &(&a * &b)], 1);
        let velocity = self
            .mlp("velocityPredictor", &features)
            .argmax(-1, true)
            .to_kind(Kind::Float);
        let times = self.mlp("refinedOFPredictor", &features);
        Vec::try_from(Tensor::cat(&[velocity, times], 1).to_device(Device::Cpu)).unwrap()
    }
}
