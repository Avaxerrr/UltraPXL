//! Optional, bounded, path-free positions for partially played media.
use std::{fs, io::Read, path::PathBuf};

const LIMIT: usize = 64;

fn path() -> Option<PathBuf> {
    Some(super::path()?.with_file_name("positions.ini"))
}

#[derive(Default)]
pub struct Positions {
    entries: Vec<(u64, f64)>,
    dirty: bool,
}

impl Positions {
    pub fn load() -> Self {
        Self::load_from(path())
    }
    fn load_from(file: Option<PathBuf>) -> Self {
        let mut text = String::new();
        if let Some(file) = file.and_then(|p| fs::File::open(p).ok())
            && file.take(4096).read_to_string(&mut text).is_ok()
        {
            Self::parse(&text)
        } else {
            Self::default()
        }
    }

    fn parse(text: &str) -> Self {
        let mut positions = Self::default();
        for line in text.lines().take(LIMIT) {
            if let Some((key, seconds)) = line.split_once('=')
                && let Ok(key) = u64::from_str_radix(key, 16)
                && let Ok(seconds) = seconds.parse::<f64>()
                && seconds.is_finite()
                && seconds >= 3.
            {
                positions.entries.push((key, seconds));
            }
        }
        positions
    }

    pub fn get(&self, key: u64) -> Option<f64> {
        self.entries
            .iter()
            .find(|(k, _)| *k == key)
            .map(|&(_, t)| t)
    }

    pub fn update(&mut self, key: u64, time: f64, duration: f64) {
        // Ignore brief visits, completed movies, and unseekable streams.
        let old_len = self.entries.len();
        self.entries.retain(|&(k, _)| k != key);
        self.dirty |= old_len != self.entries.len();
        if time >= 3. && time < duration - 3. {
            if self.entries.len() == LIMIT {
                self.entries.remove(0);
            }
            self.entries.push((key, time));
            self.dirty = true;
        }
    }

    fn serialize(&self) -> String {
        self.entries
            .iter()
            .map(|(id, seconds)| format!("{id:016x}={seconds:.3}\n"))
            .collect()
    }

    fn audio_file() -> Option<PathBuf> {
        Some(super::path()?.with_file_name("listening.ini"))
    }
    pub fn load_audio() -> Self {
        Self::load_from(Self::audio_file())
    }
    pub fn save_audio(&self) {
        self.save_to(Self::audio_file())
    }
    pub fn clear_audio() -> bool {
        Self::clear_file(Self::audio_file())
    }
    pub fn clear() -> bool {
        Self::clear_file(path())
    }
    fn clear_file(file: Option<PathBuf>) -> bool {
        if let Some(file) = file {
            return match fs::remove_file(file) {
                Ok(()) => true,
                Err(err) => err.kind() == std::io::ErrorKind::NotFound,
            };
        }
        false
    }

    pub fn save(&self) {
        self.save_to(path())
    }
    fn save_to(&self, file: Option<PathBuf>) {
        if self.dirty
            && let Some(file) = file
        {
            if self.entries.is_empty() {
                Self::clear_file(Some(file));
            } else {
                if let Some(parent) = file.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(file, self.serialize());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_bounded_and_completed_files_are_forgotten() {
        let mut positions = Positions::parse("bad\n1=NaN\n2=inf\n3=-1\n4=0");
        assert!(positions.entries.is_empty() && !positions.dirty);
        for i in 0..=LIMIT {
            positions.update(i as u64, 12.125, 20.);
        }
        let mut saved = Positions::parse(&positions.serialize());
        assert_eq!(saved.get(0), None);
        assert_eq!(saved.get(1), Some(12.125));
        for (key, t) in [(1, 19.), (2, 20.), (3, 2.), (4, f64::NAN)] {
            saved.update(key, t, 20.);
            assert_eq!(saved.get(key), None);
        }
        saved.update(5, 11., 20.);
        assert_eq!(saved.get(5), Some(11.));
    }
}
