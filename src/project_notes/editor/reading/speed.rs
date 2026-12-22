//! How fast the Reading aid goes, and the speed it remembers: a number in a small file of its
//! own in nex's state folder.

use std::path::{Path, PathBuf};

/// The speeds, in words per minute.
pub const RATES: [u32; 10] = [150, 200, 250, 300, 350, 400, 450, 500, 600, 700];
/// The speed until another is picked.
const FIRST: u32 = 250;

/// The speed after `wpm`, or `wpm` when it's the fastest.
pub fn faster(wpm: u32) -> u32 {
    RATES.into_iter().find(|r| *r > wpm).unwrap_or(wpm)
}

/// The speed before `wpm`, or `wpm` when it's the slowest.
pub fn slower(wpm: u32) -> u32 {
    RATES.into_iter().rev().find(|r| *r < wpm).unwrap_or(wpm)
}

/// The speed picked last.
pub fn remembered() -> u32 {
    file().map_or(FIRST, |f| load(&f))
}

/// Keep `wpm` for the next reading. Failing to is no reason to interrupt one.
pub fn remember(wpm: u32) {
    if let Some(f) = file() {
        let _ = save(&f, wpm);
    }
}

fn file() -> Option<PathBuf> {
    // Tests must not touch the user's.
    if cfg!(test) { None } else { crate::platform::state_dir().map(|d| d.join("reading-wpm")) }
}

fn load(file: &Path) -> u32 {
    let saved = std::fs::read_to_string(file).ok().and_then(|s| s.trim().parse().ok());
    saved.filter(|wpm| RATES.contains(wpm)).unwrap_or(FIRST)
}

fn save(file: &Path, wpm: u32) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, wpm.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_step_and_stop_at_the_ends() {
        assert_eq!((faster(250), slower(250)), (300, 200));
        assert_eq!((faster(700), slower(150)), (700, 150));
        assert_eq!((faster(500), slower(600)), (600, 500));
    }

    #[test]
    fn the_speed_is_remembered_and_a_bad_file_means_250() {
        let dir = std::env::temp_dir().join(format!("nex-reading-wpm-{}", std::process::id()));
        let file = dir.join("state/reading-wpm");
        assert_eq!(load(&file), 250);
        save(&file, 450).unwrap();
        assert_eq!(load(&file), 450);
        for bad in ["", "fast", "9000"] {
            std::fs::write(&file, bad).unwrap();
            assert_eq!(load(&file), 250, "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
