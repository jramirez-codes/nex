//! Explorer tests. The shared folder fixture and helpers are here (start with `fixture`); the
//! tests are beside it:
//! - `browsing`: moving around and picking items
//! - `background_read`: reading folders off the UI thread
//! - `late_listing`: what a late listing keeps and selects
//! - `changes`: files changing under an explorer
//! - `ui`: a pane driven through egui

mod background_read;
mod browsing;
mod changes;
mod late_listing;
mod ui;

use super::*;
use std::time::Duration;

pub(super) fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nex-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("beta")).unwrap();
    std::fs::create_dir_all(dir.join("Alpha")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden_dir")).unwrap();
    std::fs::write(dir.join("zeta.txt"), "z").unwrap();
    std::fs::write(dir.join("Apple.md"), "apple").unwrap();
    std::fs::write(dir.join(".env"), "x").unwrap();
    dir
}

fn names(b: &FileExplorer) -> Vec<&str> {
    b.entries.iter().map(|e| e.name.as_str()).collect()
}

/// Wait for the listing being read in the background, as a paint would take it.
fn settle(b: &mut FileExplorer) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while b.listing.running() {
        assert!(Instant::now() < deadline, "the listing never arrived");
        std::thread::sleep(Duration::from_millis(1));
        b.poll_listing();
    }
}
