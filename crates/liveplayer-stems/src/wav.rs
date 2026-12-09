//! Minimal WAV writer for the separated stems.
//! 24-bit PCM when the signal fits in full scale; 32-bit float otherwise, so a
//! stem is never clipped.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::{StemError, Stereo};

fn io(e: std::io::Error, path: &Path) -> StemError {
    StemError::Io(format!("no se pudo escribir {}: {e}", path.display()))
}

/// Writes `audio` as a stereo WAV. Returns true if it was stored as float.
pub fn write(path: &Path, audio: &Stereo, sample_rate: u32) -> Result<bool, StemError> {
    let float = audio.peak() > 0.999_99;
    let (fmt, bits): (u16, u16) = if float { (3, 32) } else { (1, 24) };
    let bytes_per_sample = (bits / 8) as u32;
    let frames = audio.len() as u64;
    let data_len = frames * 2 * bytes_per_sample as u64;
    if data_len + 36 > u32::MAX as u64 {
        return Err(StemError::Io("la pista es demasiado larga para un archivo WAV".into()));
    }
    let file = File::create(path).map_err(|e| io(e, path))?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&fmt.to_le_bytes());
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&sample_rate.to_le_bytes());
    header.extend_from_slice(&(sample_rate * 2 * bytes_per_sample).to_le_bytes());
    header.extend_from_slice(&((2 * bytes_per_sample) as u16).to_le_bytes());
    header.extend_from_slice(&bits.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&(data_len as u32).to_le_bytes());
    w.write_all(&header).map_err(|e| io(e, path))?;
    for (l, r) in audio.left.iter().zip(&audio.right) {
        for v in [*l, *r] {
            if float {
                w.write_all(&v.to_le_bytes()).map_err(|e| io(e, path))?;
            } else {
                let q = (v as f64 * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                w.write_all(&q.to_le_bytes()[..3]).map_err(|e| io(e, path))?;
            }
        }
    }
    w.flush().map_err(|e| io(e, path))?;
    Ok(float)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_24_bit_and_float_when_needed() {
        let dir = tempfile::tempdir().unwrap();
        let quiet = Stereo { left: vec![0.5, -0.5, 0.0], right: vec![0.25, 0.0, -0.75] };
        let p = dir.path().join("a.wav");
        assert!(!write(&p, &quiet, 44_100).unwrap());
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(bytes.len(), 44 + 3 * 2 * 3);
        assert_eq!(&bytes[44..47], &[0x00, 0x00, 0x40]); // 0.5 in 24-bit
        let loud = Stereo { left: vec![1.5], right: vec![0.0] };
        let p = dir.path().join("b.wav");
        assert!(write(&p, &loud, 44_100).unwrap());
        assert_eq!(std::fs::read(&p).unwrap().len(), 44 + 8);
    }
}
