//! Click track rendering from a detected tempo grid.

use crate::Stereo;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub bpm: f64,
    /// Time of one beat (any beat) in seconds.
    pub beat_offset_sec: f64,
    /// Time of one bar line in seconds.
    pub downbeat_offset_sec: f64,
    pub beats_per_bar: u32,
}

impl Grid {
    pub fn period(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Every beat from the start to `duration_sec`: (time, is_downbeat).
    pub fn beats(&self, duration_sec: f64) -> Vec<(f64, bool)> {
        let p = self.period();
        if !(p.is_finite() && p > 0.0) {
            return Vec::new();
        }
        let first = self.beat_offset_sec.rem_euclid(p);
        let bpb = self.beats_per_bar.max(1) as i64;
        let mut out = Vec::new();
        let mut k = 0u64;
        loop {
            let t = first + k as f64 * p;
            if t >= duration_sec {
                break;
            }
            let bar_pos = ((t - self.downbeat_offset_sec) / p).round() as i64;
            out.push((t, bar_pos.rem_euclid(bpb) == 0));
            k += 1;
        }
        out
    }
}

/// One click: a short sine "tick" with a smooth attack and release, so it
/// never produces a digital click of its own.
fn tick(sample_rate: f64, freq: f64, gain: f32) -> Vec<f32> {
    let len = (0.045 * sample_rate) as usize;
    let attack = (0.0007 * sample_rate).max(1.0);
    let release = 0.008 * sample_rate;
    let tau = 0.009 * sample_rate;
    (0..len)
        .map(|i| {
            let i = i as f64;
            let a = if i < attack { 0.5 - 0.5 * (std::f64::consts::PI * i / attack).cos() } else { 1.0 };
            let rem = len as f64 - 1.0 - i;
            let r = if rem < release { 0.5 - 0.5 * (std::f64::consts::PI * rem / release).cos() } else { 1.0 };
            let env = a * r * (-i / tau).exp();
            (gain as f64 * env * (2.0 * std::f64::consts::PI * freq * i / sample_rate).sin()) as f32
        })
        .collect()
}

/// Renders a click track of `frames` samples (accent on the first beat of every bar).
pub fn render(grid: &Grid, frames: usize, sample_rate: u32) -> Stereo {
    let sr = sample_rate as f64;
    let accent = tick(sr, 1760.0, 0.70);
    let normal = tick(sr, 1175.0, 0.50);
    let mut out = vec![0.0f32; frames];
    for (t, down) in grid.beats(frames as f64 / sr) {
        let start = (t * sr).round() as usize;
        let sound = if down { &accent } else { &normal };
        for (i, s) in sound.iter().enumerate() {
            if let Some(o) = out.get_mut(start + i) {
                *o += *s;
            }
        }
    }
    Stereo { right: out.clone(), left: out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_cover_the_song_with_accents_on_bar_lines() {
        let g = Grid { bpm: 120.0, beat_offset_sec: 2.25, downbeat_offset_sec: 2.75, beats_per_bar: 4 };
        let beats = g.beats(10.0);
        // Starts before the detected beat (0.25 s) and continues to the end.
        assert!((beats[0].0 - 0.25).abs() < 1e-9);
        assert_eq!(beats.len(), 20);
        let downs: Vec<f64> = beats.iter().filter(|b| b.1).map(|b| b.0).collect();
        assert!((downs[0] - 0.75).abs() < 1e-9 && (downs[1] - 2.75).abs() < 1e-9);
    }

    #[test]
    fn click_is_smooth_and_peaks_below_full_scale() {
        let g = Grid { bpm: 100.0, beat_offset_sec: 0.0, downbeat_offset_sec: 0.0, beats_per_bar: 4 };
        let s = render(&g, 44_100 * 5, 44_100);
        let peak = s.left.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.3 && peak < 0.75, "peak {peak}");
        // No sample-to-sample jump larger than a 1760 Hz sine allows: no discontinuities.
        let max_step = s.left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 0.70 * 2.0 * std::f32::consts::PI * 1760.0 / 44_100.0 * 1.05, "step {max_step}");
    }
}
