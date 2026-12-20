//! Saving and loading the high score in the OS's per-user data directory.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

const APP_DIR: &str = "space-invaders";
const FILE: &str = "highscore";

/// The game's per-user data folder, or None if the home/data directory can't be found.
pub fn app_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join(APP_DIR))
}

/// Where the high score lives, or None if the home/data directory can't be found.
pub fn path() -> Option<PathBuf> {
    app_dir().map(|d| d.join(FILE))
}

fn non_empty(var: &str) -> Option<PathBuf> {
    env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "linux")]
fn data_dir() -> Option<PathBuf> {
    non_empty("XDG_DATA_HOME").or_else(|| non_empty("HOME").map(|h| h.join(".local/share")))
}

#[cfg(target_os = "windows")]
fn data_dir() -> Option<PathBuf> {
    non_empty("APPDATA")
}

#[cfg(target_os = "macos")]
fn data_dir() -> Option<PathBuf> {
    non_empty("HOME").map(|h| h.join("Library/Application Support"))
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn data_dir() -> Option<PathBuf> {
    None
}

/// Reads the high score. A missing or unreadable file counts as 0.
pub fn load(path: &Path) -> u32 {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&n| n <= 9999)
        .unwrap_or(0)
}

/// Writes the high score, replacing the file atomically.
pub fn save(path: &Path, score: u32) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, format!("{score}\n"))?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = env::temp_dir().join(format!("si-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn round_trip() {
        let p = temp_dir("rt").join("sub").join(FILE);
        save(&p, 1234).unwrap();
        assert_eq!(load(&p), 1234);
        save(&p, 99).unwrap();
        assert_eq!(load(&p), 99);
        fs::remove_dir_all(p.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn missing_or_corrupt_is_zero() {
        let d = temp_dir("bad");
        assert_eq!(load(&d.join("nope")), 0);
        fs::create_dir_all(&d).unwrap();
        let p = d.join(FILE);
        fs::write(&p, "garbage").unwrap();
        assert_eq!(load(&p), 0);
        fs::write(&p, "123456").unwrap();
        assert_eq!(load(&p), 0);
        fs::remove_dir_all(&d).unwrap();
    }
}
