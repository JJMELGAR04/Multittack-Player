//! End-to-end separation with the real models (needs the installed resources:
//! `node tools/fetch-stem-separator.mjs`). Slow on a laptop (~1 min), so it is
//! ignored by default:  cargo test -p liveplayer-stems --release -- --ignored

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use liveplayer_stems::{SAMPLE_RATE, Stereo, is_installed, separate};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(name: &str, secs: f64) -> Stereo {
    let a = liveplayer_engine::decode_file(&repo().join("test-audio/song").join(name), SAMPLE_RATE as f64).unwrap();
    let n = ((secs * SAMPLE_RATE as f64) as usize).min(a.left.len());
    Stereo { left: a.left[..n].to_vec(), right: a.right[..n].to_vec() }
}

fn energy(x: &Stereo) -> f64 {
    x.left.iter().chain(&x.right).map(|v| (*v as f64) * (*v as f64)).sum()
}

fn dot(a: &Stereo, b: &Stereo) -> f64 {
    a.left.iter().zip(&b.left).chain(a.right.iter().zip(&b.right)).map(|(x, y)| *x as f64 * *y as f64).sum()
}

#[test]
#[ignore]
fn drums_end_up_in_the_drum_stem_and_stems_add_up() {
    let models = repo().join("apps/desktop/src-tauri/resources/stems");
    assert!(is_installed(&models), "models not installed in {}", models.display());
    // 20 s: three segments, the last one partial (exercises the padding path).
    let secs = 20.0;
    let drums = load("Drums.wav", secs);
    let others: Vec<Stereo> = ["Bass.wav", "Keys.wav", "Lead.wav"].iter().map(|f| load(f, secs)).collect();
    let mut mix = drums.clone();
    for o in &others {
        for (m, v) in mix.left.iter_mut().zip(&o.left).chain(mix.right.iter_mut().zip(&o.right)) {
            *m += *v;
        }
    }
    let mut last = 0.0;
    let stems = separate(&models, &mix, 2, &AtomicBool::new(false), &mut |p, _| {
        assert!(p >= last, "progress goes forward");
        last = p;
    })
    .unwrap();
    assert_eq!(last, 1.0);

    // The six stems add up to the mix (nothing lost, nothing invented).
    let parts = [&stems.drums, &stems.bass, &stems.vocals, &stems.guitar, &stems.piano, &stems.other];
    let mut err = 0.0f64;
    for i in 0..mix.len() {
        let l: f32 = parts.iter().map(|p| p.left[i]).sum();
        let r: f32 = parts.iter().map(|p| p.right[i]).sum();
        err = err.max((l - mix.left[i]).abs() as f64).max((r - mix.right[i]).abs() as f64);
    }
    assert!(err < 1e-3, "stems do not add up to the mix: {err}");

    // Most of the true drum energy is in the drum stem, little in the rest.
    let d = energy(&drums);
    let captured = dot(&stems.drums, &drums) / d;
    let mut rest = Stereo::zeros(mix.len());
    for p in &parts[1..] {
        for (r, v) in rest.left.iter_mut().zip(&p.left).chain(rest.right.iter_mut().zip(&p.right)) {
            *r += *v;
        }
    }
    let leaked = dot(&rest, &drums) / d;
    println!("drum energy captured {captured:.3}, leaked into the other stems {leaked:.3}");
    assert!(captured > 0.8, "drum stem captured only {captured:.3}");
    assert!(leaked < 0.2, "too much drum in the other stems: {leaked:.3}");
}
