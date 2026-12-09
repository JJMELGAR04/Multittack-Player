//! Runs one exported HTDemucs network (ONNX) over a whole song, reproducing
//! `demucs.apply.apply_model(split=True, overlap=0.25, shifts=0)`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;

use crate::stft::{BINS, Stft};
use crate::{Stereo, StemError};

pub const SAMPLE_RATE: u32 = 44_100;
/// Training segment of HTDemucs v4: 7.8 s (39/5 s) at 44.1 kHz.
pub const SEGMENT: usize = 343_980;
const OVERLAP: f64 = 0.25;

pub struct Model {
    session: Session,
    pub sources: Vec<String>,
    stft: Stft,
}

/// Stride between segments (`int((1 - overlap) * segment_length)`).
pub fn stride() -> usize {
    ((1.0 - OVERLAP) * SEGMENT as f64) as usize
}

/// Segments needed for `len` samples.
pub fn segments_for(len: usize) -> usize {
    len.div_ceil(stride())
}

impl Model {
    pub fn load(path: &Path, sources: &[&str], threads: usize) -> Result<Self, StemError> {
        let env = crate::runtime::environment()?;
        let session = Session::builder(&env)
            .and_then(|b| b.with_optimization_level(GraphOptimizationLevel::Level3).map_err(Into::into))
            .and_then(|b| b.with_intra_threads(threads).map_err(Into::into))
            .and_then(|mut b| b.commit_from_file(path))
            .map_err(|e| StemError::Model(format!("{}: {e}", path.display())))?;
        Ok(Self { session, sources: sources.iter().map(|s| s.to_string()).collect(), stft: Stft::new() })
    }

    pub fn source_index(&self, name: &str) -> Option<usize> {
        self.sources.iter().position(|s| s == name)
    }

    /// One segment of exactly SEGMENT samples per channel -> `[S][2][SEGMENT]`.
    fn run_segment(&mut self, left: &[f32], right: &[f32]) -> Result<Vec<f32>, StemError> {
        let t = Stft::frames(SEGMENT);
        let plane = BINS * t;
        // Complex-as-channels: [L.re, L.im, R.re, R.im].
        let mut spec = vec![0.0f32; 4 * plane];
        {
            let (l, r) = spec.split_at_mut(2 * plane);
            let (lre, lim) = l.split_at_mut(plane);
            let (rre, rim) = r.split_at_mut(plane);
            self.stft.spec(left, lre, lim);
            self.stft.spec(right, rre, rim);
        }
        let mut mix = Vec::with_capacity(2 * SEGMENT);
        mix.extend_from_slice(left);
        mix.extend_from_slice(right);
        let mix = Tensor::from_array(([1usize, 2, SEGMENT], mix)).map_err(|e| StemError::Model(e.to_string()))?;
        let spec = Tensor::from_array(([1usize, 4, BINS, t], spec)).map_err(|e| StemError::Model(e.to_string()))?;
        let outputs = self
            .session
            .run(ort::inputs!["mix" => mix, "spec" => spec])
            .map_err(|e| StemError::Model(e.to_string()))?;
        let (_, zout) = outputs["zout"].try_extract_tensor::<f32>().map_err(|e| StemError::Model(e.to_string()))?;
        let (_, xt) = outputs["xt"].try_extract_tensor::<f32>().map_err(|e| StemError::Model(e.to_string()))?;
        let s = self.sources.len();
        if zout.len() != s * 4 * plane || xt.len() != s * 2 * SEGMENT {
            return Err(StemError::Model("el modelo devolvió un tamaño inesperado".into()));
        }
        let mut out = xt.to_vec();
        let mut wave = vec![0.0f32; SEGMENT];
        for src in 0..s {
            for ch in 0..2 {
                let base = (src * 4 + ch * 2) * plane;
                self.stft.ispec(&zout[base..base + plane], &zout[base + plane..base + 2 * plane], SEGMENT, &mut wave);
                let o = &mut out[(src * 2 + ch) * SEGMENT..(src * 2 + ch + 1) * SEGMENT];
                for (a, b) in o.iter_mut().zip(&wave) {
                    *a += *b;
                }
            }
        }
        Ok(out)
    }

    /// Separates a whole (normalised) song. Returns one stereo signal per source.
    /// `progress(done_segments)` is called after every segment.
    pub fn separate(
        &mut self,
        mix: &Stereo,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize),
    ) -> Result<Vec<Stereo>, StemError> {
        let n = mix.len();
        let s = self.sources.len();
        let mut out: Vec<Stereo> = (0..s).map(|_| Stereo::zeros(n)).collect();
        let mut sum_weight = vec![0.0f32; n];
        // Triangle weight, maximal in the middle of the segment.
        let half = SEGMENT / 2;
        let weight: Vec<f32> = (1..=half).chain((1..=SEGMENT - half).rev()).map(|w| w as f32 / half.max(SEGMENT - half) as f32).collect();

        let (mut l, mut r) = (vec![0.0f32; SEGMENT], vec![0.0f32; SEGMENT]);
        for (k, offset) in (0..n).step_by(stride()).enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(StemError::Cancelled);
            }
            let chunk = SEGMENT.min(n - offset);
            // TensorChunk.padded: centred, real context where available, zeros outside the song.
            let delta = SEGMENT - chunk;
            let start = offset as isize - (delta / 2) as isize;
            for i in 0..SEGMENT {
                let j = start + i as isize;
                let inside = j >= 0 && (j as usize) < n;
                l[i] = if inside { mix.left[j as usize] } else { 0.0 };
                r[i] = if inside { mix.right[j as usize] } else { 0.0 };
            }
            let y = self.run_segment(&l, &r)?;
            // center_trim back to the chunk.
            let trim = delta / 2;
            for (src, stereo) in out.iter_mut().enumerate() {
                for (ch, dst) in [&mut stereo.left, &mut stereo.right].into_iter().enumerate() {
                    let seg = &y[(src * 2 + ch) * SEGMENT + trim..(src * 2 + ch) * SEGMENT + trim + chunk];
                    for i in 0..chunk {
                        dst[offset + i] += weight[i] * seg[i];
                    }
                }
            }
            for i in 0..chunk {
                sum_weight[offset + i] += weight[i];
            }
            progress(k + 1);
        }
        for stereo in &mut out {
            for ch in [&mut stereo.left, &mut stereo.right] {
                for (v, w) in ch.iter_mut().zip(&sum_weight) {
                    *v /= *w;
                }
            }
        }
        Ok(out)
    }
}
