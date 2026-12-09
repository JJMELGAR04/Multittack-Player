//! ONNX Runtime is loaded at run time from the separator's resource folder
//! (`onnxruntime.dll` + the Microsoft C++ runtime DLLs next to it), so the app
//! still starts and works normally if those files are missing.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ort::environment::Environment;

use crate::StemError;

static ENV: OnceLock<Environment> = OnceLock::new();
static INIT: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(windows)]
fn add_dll_directory(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn SetDllDirectoryW(path: *const u16) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: NUL-terminated UTF-16 path. Lets onnxruntime.dll find the C++
    // runtime DLLs shipped next to it (a fresh Windows may not have them).
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
}

#[cfg(not(windows))]
fn add_dll_directory(_dir: &Path) {}

pub fn library_file_name() -> &'static str {
    if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

/// Loads ONNX Runtime from `dir` once per process.
pub fn init(dir: &Path) -> Result<(), StemError> {
    let mut done = INIT.lock().map_err(|_| StemError::Runtime("estado interno bloqueado".into()))?;
    if done.is_some() {
        return Ok(());
    }
    let dir = &std::path::absolute(dir).map_err(|e| StemError::Runtime(e.to_string()))?;
    let lib = dir.join(library_file_name());
    if !lib.is_file() {
        return Err(StemError::Runtime(format!("falta {}", lib.display())));
    }
    add_dll_directory(dir);
    let env = ort::init_from(&lib)
        .map_err(|e| StemError::Runtime(e.to_string()))?
        .with_name("liveplayer-stems")
        .build()
        .map_err(|e| StemError::Runtime(e.to_string()))?;
    let _ = ENV.set(env);
    *done = Some(dir.to_path_buf());
    Ok(())
}

pub(crate) fn environment() -> Result<Environment, StemError> {
    ENV.get().cloned().ok_or_else(|| StemError::Runtime("ONNX Runtime no está cargado".into()))
}
