//! Short-time Fourier transform exactly as HTDemucs computes it
//! (`HTDemucs._spec` / `_ispec`, built on `torch.stft` / `torch.istft` with
//! `normalized=True`, `center=True`, reflect padding and a periodic Hann
//! window). The ONNX graph excludes these steps, so they must match the
//! PyTorch reference bit-for-bit in behaviour (verified by tests).

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

pub const NFFT: usize = 4096;
pub const HOP: usize = NFFT / 4;
/// Frequency bins kept by the model (the Nyquist bin is dropped).
pub const BINS: usize = NFFT / 2;

/// Reflect padding like `torch.nn.functional.pad(mode="reflect")` (edge sample not repeated).
fn reflect_pad(x: &[f32], left: usize, right: usize) -> Vec<f32> {
    let n = x.len() as isize;
    assert!(n > 1 && (left as isize) < n && (right as isize) < n, "signal too short for reflect padding");
    let mut out = Vec::with_capacity(x.len() + left + right);
    for i in -(left as isize)..(n + right as isize) {
        let j = if i < 0 {
            -i
        } else if i >= n {
            2 * (n - 1) - i
        } else {
            i
        };
        out.push(x[j as usize]);
    }
    out
}

pub struct Stft {
    window: Vec<f32>,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
}

impl Default for Stft {
    fn default() -> Self {
        Self::new()
    }
}

impl Stft {
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        // Periodic Hann (torch.hann_window default).
        let window = (0..NFFT)
            .map(|i| {
                let s = (std::f64::consts::PI * i as f64 / NFFT as f64).sin();
                (s * s) as f32
            })
            .collect();
        Self { window, forward: planner.plan_fft_forward(NFFT), inverse: planner.plan_fft_inverse(NFFT) }
    }

    /// Number of spectrogram frames for a signal of `len` samples.
    pub fn frames(len: usize) -> usize {
        len.div_ceil(HOP)
    }

    /// `_spec` for one channel. Writes `frames(len)` columns of `BINS` complex
    /// values as two planes: `re[f * frames + t]`, `im[f * frames + t]`.
    pub fn spec(&self, x: &[f32], re: &mut [f32], im: &mut [f32]) {
        let le = Self::frames(x.len());
        assert_eq!(re.len(), BINS * le);
        assert_eq!(im.len(), BINS * le);
        let pad = HOP / 2 * 3;
        let xp = reflect_pad(x, pad, pad + le * HOP - x.len());
        // torch.stft(center=True) pads n_fft/2 more, also with reflection.
        let xp = reflect_pad(&xp, NFFT / 2, NFFT / 2);
        let scale = 1.0 / (NFFT as f32).sqrt();
        let mut buf = vec![Complex32::default(); NFFT];
        for t in 0..le {
            // Frames 2 .. 2 + le of the torch output are kept.
            let start = (t + 2) * HOP;
            for (k, b) in buf.iter_mut().enumerate() {
                *b = Complex32::new(xp[start + k] * self.window[k], 0.0);
            }
            self.forward.process(&mut buf);
            for f in 0..BINS {
                re[f * le + t] = buf[f].re * scale;
                im[f * le + t] = buf[f].im * scale;
            }
        }
    }

    /// `_ispec` for one channel: inverse of [`Stft::spec`] for a signal of `len` samples.
    pub fn ispec(&self, re: &[f32], im: &[f32], len: usize, out: &mut [f32]) {
        let le = Self::frames(len);
        assert_eq!(re.len(), BINS * le);
        assert_eq!(out.len(), len);
        // Zero Nyquist bin and two empty frames on each side (F.pad in _ispec).
        let frames = le + 4;
        let pad = HOP / 2 * 3;
        let le_out = HOP * le + 2 * pad;
        let total = (frames - 1) * HOP + NFFT;
        let mut y = vec![0.0f32; total];
        let mut env = vec![0.0f32; total];
        let mut buf = vec![Complex32::default(); NFFT];
        let scale = 1.0 / (NFFT as f32).sqrt();
        for t in 0..frames {
            let start = t * HOP;
            for k in 0..NFFT {
                env[start + k] += self.window[k] * self.window[k];
            }
            if t < 2 || t >= le + 2 {
                continue; // zero frame
            }
            let tc = t - 2;
            buf[0] = Complex32::new(re[tc], 0.0); // DC: imaginary part ignored by irfft
            for f in 1..BINS {
                let v = Complex32::new(re[f * le + tc], im[f * le + tc]);
                buf[f] = v;
                buf[NFFT - f] = v.conj();
            }
            buf[BINS] = Complex32::default(); // Nyquist (padded with zero)
            self.inverse.process(&mut buf);
            for k in 0..NFFT {
                y[start + k] += buf[k].re * scale * self.window[k];
            }
        }
        // center=True: drop n_fft/2, keep `le_out`, then the _ispec crop.
        let off = NFFT / 2 + pad;
        for (i, o) in out.iter_mut().enumerate() {
            let j = off + i;
            debug_assert!(j < NFFT / 2 + le_out);
            let e = env[j];
            *o = if e > 1e-11 { y[j] / e } else { y[j] };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflect_matches_torch() {
        let x = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(reflect_pad(&x, 2, 3), vec![3.0, 2.0, 1.0, 2.0, 3.0, 4.0, 3.0, 2.0, 1.0]);
    }

    fn fixture(name: &str) -> Vec<f32> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        std::fs::read(&p).unwrap().chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
    }

    fn max_diff(a: &[f32], b: &[f32]) -> f32 {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
    }

    /// Same numbers as PyTorch HTDemucs._spec (tests/make_fixtures.py).
    #[test]
    fn spec_matches_pytorch() {
        let x = fixture("stft_x.bin");
        let le = Stft::frames(x.len());
        let (mut re, mut im) = (vec![0.0; BINS * le], vec![0.0; BINS * le]);
        Stft::new().spec(&x, &mut re, &mut im);
        assert!(max_diff(&re, &fixture("stft_re.bin")) < 1e-4);
        assert!(max_diff(&im, &fixture("stft_im.bin")) < 1e-4);
    }

    /// Same numbers as PyTorch HTDemucs._ispec on an edited spectrogram.
    #[test]
    fn ispec_matches_pytorch() {
        let (mut re, mut im) = (fixture("stft_re.bin"), fixture("stft_im.bin"));
        let n = 20_000;
        let le = Stft::frames(n);
        for f in (1..BINS).step_by(2) {
            for t in 0..le {
                re[f * le + t] *= 0.5;
                im[f * le + t] *= 0.5;
            }
        }
        let mut y = vec![0.0; n];
        Stft::new().ispec(&re, &im, n, &mut y);
        let d = max_diff(&y, &fixture("stft_y.bin"));
        assert!(d < 1e-4, "max diff {d}");
    }
}
