//! Which machine an explorer's folder is on, and the one place that picks between doing the
//! work here (`ops.rs`) or on an ssh host (`remote.rs`). The rest of the explorer asks its
//! [`FsBackend`] instead of checking which machine it is on.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::file_explorer::fs::error::FsError;
use crate::file_explorer::fs::ops;
use crate::file_explorer::fs::remote::{self, Details, Listing};
use crate::file_explorer::fs::transfer::{Op, Progress};
use crate::remote::machine::Machine;

/// Does the explorer's file operations on its [`Machine`]. Cheap to clone, so background
/// jobs take their own.
#[derive(Clone)]
pub(in crate::file_explorer) struct FsBackend {
    machine: Machine,
}

impl FsBackend {
    pub(in crate::file_explorer) fn new(machine: Machine) -> Self {
        Self { machine }
    }

    /// The machine the files are on.
    pub(in crate::file_explorer) fn machine(&self) -> &Machine {
        &self.machine
    }

    /// Copies and moves report progress in bytes here; on a host (where they run out of
    /// sight) in items.
    pub(in crate::file_explorer) fn progress_in_bytes(&self) -> bool {
        !self.machine.is_remote()
    }

    /// Read `dir`. Here hidden entries are left out as it's read; a host's listing has them
    /// all (they're left out once it arrives).
    pub(in crate::file_explorer) fn list(&self, dir: &Path, show_hidden: bool) -> Result<Listing, FsError> {
        match &self.machine {
            Machine::Local => Ok(Listing { dir: dir.to_path_buf(), home: None, entries: ops::read_entries(dir, show_hidden)? }),
            Machine::Remote(t) => remote::list(t, dir),
        }
    }

    /// Copy or move `sources` into `dest`. Returns how many items were copied or moved.
    pub(in crate::file_explorer) fn run_op(&self, op: Op, sources: &[PathBuf], dest: &Path, progress: &Progress) -> Result<usize, FsError> {
        match &self.machine {
            Machine::Local => ops::run_op(op, sources, dest, progress),
            Machine::Remote(t) => remote::run_op(t, op, sources, dest, progress),
        }
    }

    /// Permanently delete `paths`. Returns how many were deleted.
    pub(in crate::file_explorer) fn delete_paths(&self, paths: &[PathBuf], progress: &Progress) -> Result<usize, FsError> {
        match &self.machine {
            Machine::Local => ops::delete_paths(paths, progress),
            Machine::Remote(t) => remote::delete_paths(t, paths, progress),
        }
    }

    /// Rename `path` to `new_name` in its folder. Never replaces an existing file.
    pub(in crate::file_explorer) fn rename_path(&self, path: &Path, new_name: &str) -> Result<PathBuf, FsError> {
        match &self.machine {
            Machine::Local => ops::rename_path(path, new_name),
            Machine::Remote(t) => remote::rename_path(t, path, new_name),
        }
    }

    /// Make an empty folder ("New Folder", …) or file ("Untitled", …) in `dest`.
    pub(in crate::file_explorer) fn create_new(&self, dest: &Path, folder: bool) -> Result<PathBuf, FsError> {
        match &self.machine {
            Machine::Local => ops::create_new(dest, folder),
            Machine::Remote(t) => remote::create_new(t, dest, folder),
        }
    }

    /// `path`'s details for the Properties dialog. Here the MIME type is left out (it takes
    /// a command; the dialog asks for it separately).
    pub(in crate::file_explorer) fn details(&self, path: &Path) -> Details {
        match &self.machine {
            Machine::Local => local_details(path),
            Machine::Remote(t) => remote::details(t, path).unwrap_or_default(),
        }
    }

    /// `(bytes, items)` inside the folder `path`, stopping once `stop` is set. Here
    /// `running` sees the totals so far every so often; a host only gives the end result.
    pub(in crate::file_explorer) fn tree_summary(&self, path: &Path, stop: &AtomicBool, running: &mut dyn FnMut(u64, usize)) -> Option<(u64, usize)> {
        match &self.machine {
            Machine::Local => Some(ops::tree_summary(path, &mut |bytes, items| {
                running(bytes, items);
                !stop.load(Ordering::Relaxed)
            })),
            Machine::Remote(t) => remote::tree_summary(t, path, stop),
        }
    }
}

/// [`FsBackend::details`] on this machine, from the file's metadata.
fn local_details(path: &Path) -> Details {
    let Ok(link) = std::fs::symlink_metadata(path) else { return Details::default() };
    let meta = std::fs::metadata(path).unwrap_or_else(|_| link.clone());
    let secs = |t: std::io::Result<SystemTime>| t.ok()?.duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_secs());
    Details {
        modified: secs(meta.modified()),
        accessed: secs(meta.accessed()),
        created: secs(meta.created()),
        mode: crate::platform::file_mode(&meta),
        owner: crate::platform::owner_names(&meta),
        link_target: link.file_type().is_symlink().then(|| std::fs::read_link(path).ok()).flatten(),
        mime: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_dispatch() {
        let dir = crate::file_explorer::tests::fixture("backend-local");
        let b = FsBackend::new(Machine::Local);
        assert!(b.machine() == &Machine::Local && b.progress_in_bytes());
        let made = b.create_new(&dir, true).unwrap();
        assert_eq!(made, dir.join("New Folder"));
        let renamed = b.rename_path(&made, "made").unwrap();
        assert!(renamed.is_dir());
        let listing = b.list(&dir, false).unwrap();
        assert_eq!(listing.home, None);
        assert!(listing.entries.iter().any(|e| e.name == "made" && e.is_dir));
        let details = b.details(&renamed);
        assert!(details.modified.is_some() && details.link_target.is_none() && details.mime.is_none());
        let stop = AtomicBool::new(false);
        assert_eq!(b.tree_summary(&renamed, &stop, &mut |_, _| {}), Some((0, 0)));
        assert_eq!(b.delete_paths(&[renamed.clone()], &Progress::default()).unwrap(), 1);
        assert!(!renamed.exists());
        assert_eq!(b.details(&renamed), Details::default());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
