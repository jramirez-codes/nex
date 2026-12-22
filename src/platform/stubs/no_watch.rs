//! Folder watching stub for OSes without a backend yet: explorers fall back to re-reading
//! their folder every couple of seconds.

use std::path::{Path, PathBuf};

pub fn on_dir_change(_f: impl Fn(Option<&[PathBuf]>) + Send + Sync + 'static) {}

pub struct DirWatch(());

impl DirWatch {
    pub fn new(_dir: &Path) -> Option<Self> {
        None
    }
}
