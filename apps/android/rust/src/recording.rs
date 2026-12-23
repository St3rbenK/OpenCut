//! A voice-over being written to a file.

use std::path::PathBuf;

use editor::record::{WavWriter, new_recording};

pub struct Recording {
    path: PathBuf,
    /// `None` once writing failed; what fit is on the disk by then.
    wav: Option<WavWriter>,
    empty: bool,
}

impl Recording {
    pub fn start(rate: u32, channels: u16) -> Result<Self, String> {
        let path = new_recording()?;
        let wav = WavWriter::create(&path, rate, channels).map_err(|error| error.to_string())?;
        Ok(Self { path, wav: Some(wav), empty: true })
    }

    /// False when the disk is full.
    pub fn write(&mut self, samples: &[f32]) -> bool {
        let Some(wav) = &mut self.wav else { return false };
        if wav.write(samples).is_ok() {
            self.empty &= samples.is_empty();
            return true;
        }
        self.rescue();
        false
    }

    fn rescue(&mut self) {
        let kept = self.wav.take().and_then(|wav| wav.rescue().ok()).unwrap_or(0);
        self.empty = kept == 0;
    }

    /// Closes the file. `None` when nothing was kept.
    pub fn stop(mut self, keep: bool) -> Option<PathBuf> {
        let finished = match self.wav.take() {
            Some(wav) => wav.finish().is_ok(),
            // Rescued before.
            None => true,
        };
        if keep && finished && !self.empty {
            return Some(self.path);
        }
        let _ = std::fs::remove_file(&self.path);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_kept_or_thrown_away() {
        let folder = std::env::temp_dir().join(format!("android-recording-{}", std::process::id()));
        editor::paths::set_app_data_dir(folder.clone());
        let mut recording = Recording::start(48_000, 1).unwrap();
        assert!(recording.write(&vec![0.25; 48_000]));
        let path = recording.stop(true).unwrap();
        assert!((media::probe(&path).unwrap().duration - 1.0).abs() < 0.01);

        let mut unwanted = Recording::start(48_000, 1).unwrap();
        assert!(unwanted.write(&[0.25; 480]));
        let gone = unwanted.path.clone();
        assert_eq!(unwanted.stop(false), None);
        assert!(!gone.exists());
        // Nothing was said.
        assert_eq!(Recording::start(48_000, 1).unwrap().stop(true), None);
        let _ = std::fs::remove_dir_all(folder);
    }
}
