//! [`TempDir`]: a throwaway folder for a test's files, removed when the test ends.

use std::path::{Path, PathBuf};

/// A new, empty folder in the system's temp folder, removed (with all in it) when dropped.
pub(in crate::app) struct TempDir(PathBuf);

impl TempDir {
    /// `nex-<tag>-<process id>-<n>`, `n` counting up so tests running at once each get their own.
    pub(in crate::app) fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nex-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(in crate::app) fn path(&self) -> &Path {
        &self.0
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_temp_dir_is_new_and_empty_and_goes_when_dropped() {
    let a = TempDir::new("harness");
    let b = TempDir::new("harness");
    assert_ne!(a.path(), b.path());
    assert!(a.is_dir());
    assert_eq!(std::fs::read_dir(&*a).unwrap().count(), 0);
    std::fs::create_dir_all(a.join("inner")).unwrap();
    std::fs::write(a.join("inner/file"), "x").unwrap();
    let path = a.path().to_path_buf();
    drop(a);
    assert!(!path.exists());
}
