//! LIVEPLAYER stem separator.
//!
//! Splits a finished song into drums, bass, vocals, guitar, piano and other
//! with Demucs v4 (Meta, MIT licence) running in ONNX Runtime, entirely on the
//! user's computer. Pipeline ("drums first"):
//!  1. the fine-tuned drum specialist (`htdemucs_ft` drums) extracts the drums
//!     from the full mix;
//!  2. the 6-source model (`htdemucs_6s`) splits the rest (mix - drums);
//!  3. any drums still found in the rest go back to the drum stem, and the
//!     model's residual goes to "other", so the non-drum stems add up to
//!     exactly (mix - drums): muting the drum stem leaves no drums behind
//!     except what the drum model could not tell apart.

pub mod click;
pub mod demucs;
pub mod runtime;
pub mod stft;
pub mod wav;

use std::path::Path;
use std::sync::atomic::AtomicBool;

pub use demucs::SAMPLE_RATE;

#[derive(Debug, thiserror::Error)]
pub enum StemError {
    #[error("el separador no está disponible: {0}")]
    Runtime(String),
    #[error("error del modelo de separación: {0}")]
    Model(String),
    #[error("separación cancelada")]
    Cancelled,
    #[error("{0}")]
    Io(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stereo {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Stereo {
    pub fn zeros(n: usize) -> Self {
        Self { left: vec![0.0; n], right: vec![0.0; n] }
    }
    pub fn len(&self) -> usize {
        self.left.len()
    }
    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }
    pub fn peak(&self) -> f32 {
        self.left.iter().chain(&self.right).fold(0.0f32, |m, v| m.max(v.abs()))
    }
    /// Mono sum (L + R) / 2.
    pub fn mono(&self) -> Vec<f32> {
        self.left.iter().zip(&self.right).map(|(l, r)| 0.5 * (l + r)).collect()
    }
    fn map_each(&mut self, f: impl Fn(f32) -> f32) {
        for v in self.left.iter_mut().chain(self.right.iter_mut()) {
            *v = f(*v);
        }
    }
}

pub const DRUM_MODEL_FILE: &str = "htdemucs_ft_drums.onnx";
pub const SIX_MODEL_FILE: &str = "htdemucs_6s.onnx";
const DRUM_MODEL_SOURCES: [&str; 4] = ["drums", "bass", "other", "vocals"];
const SIX_MODEL_SOURCES: [&str; 6] = ["drums", "bass", "other", "vocals", "guitar", "piano"];

/// True when the models and ONNX Runtime are in `dir`.
pub fn is_installed(dir: &Path) -> bool {
    [DRUM_MODEL_FILE, SIX_MODEL_FILE, runtime::library_file_name()].iter().all(|f| dir.join(f).is_file())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Drums,
    Instruments,
}

#[derive(Debug, Clone, Default)]
pub struct Stems {
    pub drums: Stereo,
    pub bass: Stereo,
    pub vocals: Stereo,
    pub guitar: Stereo,
    pub piano: Stereo,
    pub other: Stereo,
}

/// Mean and (unbiased) standard deviation of the mono mix, as `demucs.separate` uses.
fn mono_stats(x: &Stereo) -> (f32, f32) {
    let n = x.len().max(2) as f64;
    let mono = x.left.iter().zip(&x.right).map(|(l, r)| 0.5 * (*l as f64 + *r as f64));
    let mean = mono.clone().sum::<f64>() / n;
    let var = mono.map(|m| (m - mean) * (m - mean)).sum::<f64>() / (n - 1.0);
    (mean as f32, (var.sqrt() as f32).max(1e-8))
}

fn run_normalised(
    model: &mut demucs::Model,
    mix: &Stereo,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize),
) -> Result<Vec<Stereo>, StemError> {
    let (mean, std) = mono_stats(mix);
    let mut norm = mix.clone();
    norm.map_each(|v| (v - mean) / std);
    let mut out = model.separate(&norm, cancel, progress)?;
    for s in &mut out {
        s.map_each(|v| v * std + mean);
    }
    Ok(out)
}

/// Separates a 44.1 kHz stereo song. `progress(fraction 0..1, stage)`.
pub fn separate(
    models_dir: &Path,
    mix: &Stereo,
    threads: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64, Stage),
) -> Result<Stems, StemError> {
    if mix.len() < demucs::SEGMENT / 8 {
        return Err(StemError::Io("la canción es demasiado corta para separarla (mínimo 1 segundo)".into()));
    }
    runtime::init(models_dir)?;
    let segs = demucs::segments_for(mix.len()) as f64;

    // 1) drum specialist on the full mix.
    let mut drums = {
        let mut model = demucs::Model::load(&models_dir.join(DRUM_MODEL_FILE), &DRUM_MODEL_SOURCES, threads)?;
        let di = model.source_index("drums").expect("drum source");
        let mut out = run_normalised(&mut model, mix, cancel, &mut |k| progress(0.5 * k as f64 / segs, Stage::Drums))?;
        out.swap_remove(di)
    };

    // 2) six-source model on the rest.
    let mut rest = mix.clone();
    for (r, d) in rest.left.iter_mut().zip(&drums.left).chain(rest.right.iter_mut().zip(&drums.right)) {
        *r -= *d;
    }
    let mut model = demucs::Model::load(&models_dir.join(SIX_MODEL_FILE), &SIX_MODEL_SOURCES, threads)?;
    let mut out = run_normalised(&mut model, &rest, cancel, &mut |k| progress(0.5 + 0.5 * k as f64 / segs, Stage::Instruments))?;
    drop(model);
    let mut take = |name: &str| std::mem::take(&mut out[SIX_MODEL_SOURCES.iter().position(|s| *s == name).unwrap()]);
    let d2 = take("drums");
    let mut stems = Stems {
        bass: take("bass"),
        vocals: take("vocals"),
        guitar: take("guitar"),
        piano: take("piano"),
        other: take("other"),
        drums: Stereo::default(),
    };
    // 3) leftover drums back to the drum stem; exact sum of the others = rest - d2.
    for (d, x) in drums.left.iter_mut().zip(&d2.left).chain(drums.right.iter_mut().zip(&d2.right)) {
        *d += *x;
    }
    for ch in 0..2 {
        let pick = |s: &Stereo| if ch == 0 { s.left.clone() } else { s.right.clone() };
        let (r, d) = (pick(&rest), pick(&d2));
        let parts = [pick(&stems.bass), pick(&stems.vocals), pick(&stems.guitar), pick(&stems.piano)];
        let other = if ch == 0 { &mut stems.other.left } else { &mut stems.other.right };
        for i in 0..r.len() {
            let known: f32 = parts.iter().map(|p| p[i]).sum();
            other[i] = r[i] - d[i] - known;
        }
    }
    stems.drums = drums;
    progress(1.0, Stage::Instruments);
    Ok(stems)
}
