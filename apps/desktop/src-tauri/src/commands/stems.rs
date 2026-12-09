//! "Separar canción": splits a finished song (MP3, WAV...) into drums, bass,
//! vocals, guitar, piano and other, plus a click track, entirely on this
//! computer. The work runs on a background thread (it takes minutes); the UI
//! polls `stems_status`. The result is an ordinary import draft, so the user
//! reviews and saves it with the same dialog as any other import.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use liveplayer_stems::{SAMPLE_RATE, Stage, Stereo, click, wav};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::database::DbState;
use crate::commands::import::{ImportDraft, ImportFile, title_and_bpm};
use crate::commands::studio::lock;
use crate::error::{CommandError, CommandResult};

#[derive(Default)]
struct Job {
    running: bool,
    stage: &'static str,
    progress: f64,
    started: Option<Instant>,
    /// When the slow part (the models) started, for the time estimate.
    model_started: Option<(Instant, f64)>,
    source_name: String,
    error: Option<String>,
    draft: Option<ImportDraft>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default, Clone)]
pub struct StemJob(Arc<Mutex<Job>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StemStatus {
    /// Models and ONNX Runtime are installed with the app.
    pub available: bool,
    pub running: bool,
    /// decode | drums | instruments | click | write | done | ""
    pub stage: String,
    pub progress: f64,
    pub elapsed_sec: f64,
    pub eta_sec: Option<f64>,
    pub source_name: String,
    pub error: Option<String>,
    pub draft: Option<ImportDraft>,
}

/// Folder with the models and ONNX Runtime (`LIVEPLAYER_STEMS_DIR` overrides it).
pub fn stems_dir(app: &AppHandle) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LIVEPLAYER_STEMS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    app.path().resource_dir().ok().map(|d| d.join("stems"))
}

fn available(app: &AppHandle) -> bool {
    stems_dir(app).is_some_and(|d| liveplayer_stems::is_installed(&d))
}

/// Half of the logical cores (about one per physical core): measured on a
/// 2-core / 4-thread laptop, 2 threads are only 7 % slower than 4, and the
/// other half stays free for the audio engine and the interface.
fn worker_threads() -> usize {
    (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2) / 2).clamp(1, 8)
}

const STEM_FILES: [(&str, &str, &str); 6] = [
    ("Batería", "drums", "drums"),
    ("Bajo", "bass", "bass"),
    ("Voz", "vocals", "lead_vocal"),
    ("Guitarra", "guitar", "electric_guitar"),
    ("Piano", "piano", "piano"),
    ("Otros", "other", "other"),
];

fn stem<'a>(stems: &'a liveplayer_stems::Stems, key: &str) -> &'a Stereo {
    match key {
        "drums" => &stems.drums,
        "bass" => &stems.bass,
        "vocals" => &stems.vocals,
        "guitar" => &stems.guitar,
        "piano" => &stems.piano,
        _ => &stems.other,
    }
}

fn new_folder(library: &Path, title: &str) -> CommandResult<PathBuf> {
    let base: String = format!("{title} (separada)")
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '(' || c == ')' { c } else { '_' })
        .take(90)
        .collect();
    let base = base.trim().to_string();
    let mut dir = library.join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = library.join(format!("{base} {n}"));
        n += 1;
    }
    std::fs::create_dir_all(&dir).map_err(|e| CommandError::state(format!("no se pudo crear la carpeta: {e}")))?;
    Ok(dir)
}

struct Work {
    source: PathBuf,
    models: PathBuf,
    library: PathBuf,
    time_signature: String,
}

fn run(job: &StemJob, work: Work) -> CommandResult<ImportDraft> {
    let cancel = lock(&job.0)?.cancel.clone();
    let set = |stage: &'static str, progress: f64| {
        if let Ok(mut j) = job.0.lock() {
            j.stage = stage;
            j.progress = progress;
        }
    };
    let cancelled = || cancel.load(Ordering::Relaxed);
    let stopped = || CommandError::invalid("separación cancelada");

    set("decode", 0.0);
    let audio = liveplayer_engine::decode_file(&work.source, SAMPLE_RATE as f64)?;
    let mix = Stereo { left: audio.left, right: audio.right };
    if cancelled() {
        return Err(stopped());
    }

    // Models: 0 .. 0.96 of the bar.
    if let Ok(mut j) = job.0.lock() {
        j.model_started = Some((Instant::now(), 0.0));
    }
    let stems = liveplayer_stems::separate(&work.models, &mix, worker_threads(), &cancel, &mut |p, stage| {
        set(if stage == Stage::Drums { "drums" } else { "instruments" }, 0.96 * p);
    })
    .map_err(|e| match e {
        liveplayer_stems::StemError::Cancelled => stopped(),
        other => CommandError::state(other.to_string()),
    })?;

    // Click from drums + bass: clean onsets for the beat, and the kick and bass
    // find the bar lines (drums alone missed the first beat of the bar by half
    // a bar on the reference song).
    set("click", 0.965);
    let bpb = liveplayer_db::beats_per_bar(&work.time_signature);
    let rhythm: Vec<f32> = stems.drums.mono().iter().zip(stems.bass.mono()).map(|(d, b)| d + b).collect();
    let mut tempo = liveplayer_engine::analyze_tempo(&rhythm, SAMPLE_RATE as f64, bpb)?;
    if !tempo.valid {
        // Songs without drums or bass: the whole mix still has a pulse.
        tempo = liveplayer_engine::analyze_tempo(&mix.mono(), SAMPLE_RATE as f64, bpb)?;
    }
    if !tempo.valid {
        crate::applog::write("WARN", "separador: no se encontró el tempo, la canción queda sin click");
    }
    if cancelled() {
        return Err(stopped());
    }

    set("write", 0.975);
    let (title, _) = title_and_bpm(&work.source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let dir = new_folder(&work.library, &title)?;
    let result = (|| -> CommandResult<Vec<ImportFile>> {
        let mut files = Vec::new();
        let mut add = |name: &str, role: &str, audio: &Stereo| -> CommandResult<()> {
            let path = dir.join(format!("{name}.wav"));
            wav::write(&path, audio, SAMPLE_RATE).map_err(|e| CommandError::state(e.to_string()))?;
            files.push(ImportFile {
                file_path: path.to_string_lossy().into_owned(),
                file_name: format!("{name}.wav"),
                suggested_name: name.to_string(),
                suggested_role: role.to_string(),
                recognized: true,
                size_bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            });
            Ok(())
        };
        if tempo.valid {
            let grid = click::Grid {
                bpm: tempo.bpm,
                beat_offset_sec: tempo.beat_offset_sec,
                downbeat_offset_sec: tempo.downbeat_offset_sec,
                beats_per_bar: liveplayer_db::beats_per_bar(&work.time_signature) as u32,
            };
            add("Click", "click", &click::render(&grid, mix.len(), SAMPLE_RATE))?;
        }
        for (i, (name, key, role)) in STEM_FILES.iter().enumerate() {
            if cancelled() {
                return Err(stopped());
            }
            add(name, role, stem(&stems, key))?;
            set("write", 0.975 + 0.025 * (i + 1) as f64 / STEM_FILES.len() as f64);
        }
        Ok(files)
    })();
    let files = match result {
        Ok(f) => f,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
    };
    Ok(ImportDraft {
        source_kind: "separated".into(),
        source_path: Some(work.source.to_string_lossy().into_owned()),
        extracted_dir: Some(dir.to_string_lossy().into_owned()),
        suggested_title: title,
        suggested_bpm: tempo.valid.then(|| (tempo.bpm * 100.0).round() / 100.0),
        suggested_time_signature: work.time_signature.clone(),
        files,
        existing_song_id: None,
    })
}

#[tauri::command]
pub fn stems_status(app: AppHandle, job: State<'_, StemJob>) -> CommandResult<StemStatus> {
    let j = lock(&job.0)?;
    let elapsed = j.started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    // Estimate from the model phase only (decoding is quick, the models are not).
    let eta = match (j.running, j.model_started) {
        (true, Some((t0, p0))) if j.progress > p0 + 0.03 && j.progress < 0.96 => {
            let rate = (j.progress - p0) / t0.elapsed().as_secs_f64().max(0.001);
            Some((0.96 - j.progress) / rate + 5.0)
        }
        _ => None,
    };
    Ok(StemStatus {
        available: available(&app),
        running: j.running,
        stage: j.stage.to_string(),
        progress: j.progress,
        elapsed_sec: elapsed,
        eta_sec: eta,
        source_name: j.source_name.clone(),
        error: j.error.clone(),
        draft: j.draft.clone(),
    })
}

/// Starts separating `path`. If that file was already separated and saved,
/// the existing song is returned in `draft.existingSongId` instead.
#[tauri::command]
pub fn stems_start(
    app: AppHandle,
    db: State<'_, DbState>,
    job: State<'_, StemJob>,
    path: String,
    time_signature: Option<String>,
) -> CommandResult<()> {
    let source = PathBuf::from(&path);
    if !source.is_file() {
        return Err(CommandError::invalid(format!("no se encuentra el archivo: {path}")));
    }
    let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !crate::commands::studio::AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(CommandError::invalid("elige un archivo de audio (MP3, WAV, FLAC, AIFF u OGG)"));
    }
    let models = stems_dir(&app).filter(|d| liveplayer_stems::is_installed(d)).ok_or_else(|| {
        CommandError::state("el separador no está instalado con esta copia de LIVEPLAYER (faltan los modelos)")
    })?;
    let library = crate::data_dir(&app).map_err(|e| CommandError::state(e.to_string()))?.join("library");
    std::fs::create_dir_all(&library).map_err(|e| CommandError::state(format!("no se pudo crear la biblioteca: {e}")))?;
    let time_signature = time_signature.filter(|t| liveplayer_db::TIME_SIGNATURES.contains(&t.as_str())).unwrap_or_else(|| "4/4".into());
    let source_name = source.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();

    // Already separated and saved: open that song (separating again takes minutes).
    {
        let db = lock(&db)?;
        if let Some(id) = db.find_song_by_archive(&path)?
            && db.get_song(id)?.is_some_and(|s| s.tracks.iter().all(|t| Path::new(&t.file_path).is_file()))
        {
            let mut j = lock(&job.0)?;
            if j.running {
                return Err(CommandError::state("ya se está separando una canción"));
            }
            *j = Job { source_name, stage: "done", progress: 1.0, ..Job::default() };
            j.draft = Some(ImportDraft {
                source_kind: "separated".into(),
                source_path: Some(path),
                extracted_dir: None,
                suggested_title: String::new(),
                suggested_bpm: None,
                suggested_time_signature: "4/4".into(),
                files: Vec::new(),
                existing_song_id: Some(id),
            });
            return Ok(());
        }
    }

    let mut j = lock(&job.0)?;
    if j.running {
        return Err(CommandError::state("ya se está separando una canción"));
    }
    *j = Job { running: true, started: Some(Instant::now()), source_name, stage: "decode", ..Job::default() };
    drop(j);

    let job = job.inner().clone();
    std::thread::Builder::new()
        .name("stem-separator".into())
        .spawn(move || {
            let outcome = run(&job, Work { source, models, library, time_signature });
            if let Ok(mut j) = job.0.lock() {
                j.running = false;
                match outcome {
                    Ok(draft) => {
                        j.stage = "done";
                        j.progress = 1.0;
                        j.draft = Some(draft);
                    }
                    Err(e) => {
                        let cancelled = j.cancel.load(Ordering::Relaxed);
                        j.stage = "";
                        if !cancelled {
                            crate::applog::write("ERROR", &format!("separador: {}", e.message));
                        }
                        j.error = (!cancelled).then_some(e.message);
                    }
                }
            }
        })
        .map_err(|e| CommandError::state(format!("no se pudo iniciar la separación: {e}")))?;
    Ok(())
}

#[tauri::command]
pub fn stems_cancel(job: State<'_, StemJob>) -> CommandResult<()> {
    lock(&job.0)?.cancel.store(true, Ordering::Relaxed);
    Ok(())
}

/// Forgets a finished result or error (the UI took it).
#[tauri::command]
pub fn stems_dismiss(job: State<'_, StemJob>) -> CommandResult<()> {
    let mut j = lock(&job.0)?;
    if !j.running {
        *j = Job::default();
    }
    Ok(())
}
