//! Dev tool: separate a song from the command line.
//! cargo run --release -p liveplayer-stems --example separate -- <models dir> <song> <out dir> [threads]
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use liveplayer_stems::{SAMPLE_RATE, Stereo, click, separate, wav};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (models, song, out) = (PathBuf::from(&args[1]), PathBuf::from(&args[2]), PathBuf::from(&args[3]));
    let threads = args.get(4).and_then(|t| t.parse().ok()).unwrap_or(4);
    std::fs::create_dir_all(&out).unwrap();
    let t0 = Instant::now();
    let audio = liveplayer_engine::decode_file(&song, SAMPLE_RATE as f64).expect("decode");
    let mix = Stereo { left: audio.left, right: audio.right };
    println!("decoded {:.1} s of audio in {:.1} s", mix.len() as f64 / SAMPLE_RATE as f64, t0.elapsed().as_secs_f64());
    let t1 = Instant::now();
    let mut last = -1i64;
    let stems = separate(&models, &mix, threads, &AtomicBool::new(false), &mut |p, stage| {
        let pct = (p * 100.0) as i64;
        if pct / 10 != last / 10 {
            println!("  {pct:3}% {stage:?} ({:.0} s)", t1.elapsed().as_secs_f64());
            last = pct;
        }
    })
    .expect("separate");
    println!("separated in {:.1} s", t1.elapsed().as_secs_f64());
    for (name, s) in [("drums", &stems.drums), ("bass", &stems.bass), ("vocals", &stems.vocals), ("guitar", &stems.guitar), ("piano", &stems.piano), ("other", &stems.other)] {
        let float = wav::write(&out.join(format!("{name}.wav")), s, SAMPLE_RATE).unwrap();
        println!("  {name}: peak {:.3}{}", s.peak(), if float { " (float)" } else { "" });
    }
    // Tempo candidates for the click.
    let drums = stems.drums.mono();
    let both: Vec<f32> = drums.iter().zip(stems.bass.mono()).map(|(d, b)| d + b).collect();
    for (label, sig) in [("mix", mix.mono()), ("drums", drums.clone()), ("drums+bass", both)] {
        let t = liveplayer_engine::analyze_tempo(&sig, SAMPLE_RATE as f64, 4).unwrap();
        println!("tempo from {label}: {t:?}");
    }
    let rhythm: Vec<f32> = drums.iter().zip(stems.bass.mono()).map(|(d, b)| d + b).collect();
    let t = liveplayer_engine::analyze_tempo(&rhythm, SAMPLE_RATE as f64, 4).unwrap();
    let grid = click::Grid { bpm: t.bpm, beat_offset_sec: t.beat_offset_sec, downbeat_offset_sec: t.downbeat_offset_sec, beats_per_bar: 4 };
    wav::write(&out.join("click.wav"), &click::render(&grid, mix.len(), SAMPLE_RATE), SAMPLE_RATE).unwrap();
    println!("total {:.1} s", t0.elapsed().as_secs_f64());
}
