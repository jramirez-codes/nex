//! Picks between running `git` here (`status.rs`, `diff.rs`) or on an ssh host
//! (`remote.rs`), in the one place that does; the machine comes from `remote::machine`.

use std::path::Path;
use std::sync::Mutex;

use crate::git_diff::git::diff::{self, FileDiff};
use crate::git_diff::git::remote;
use crate::git_diff::git::status::{self, FileChange, StatusCache, StatusLoad};
use crate::remote::machine::Machine;

/// Where the repository is, and how to read it there. Cheap to clone, so background loads
/// take their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitBackend {
    machine: Machine,
}

impl GitBackend {
    pub fn new(machine: Machine) -> Self {
        Self { machine }
    }

    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// The working tree's status for the repository holding `dir`.
    #[cfg(test)]
    pub fn load_status(&self, dir: &Path) -> status::Status {
        match &self.machine {
            Machine::Local => status::load_status(dir),
            Machine::Remote(t) => remote::load_status_remote(t, dir),
        }
    }

    /// Like [`load_status`](Self::load_status), but `Unchanged` when the repository still has the fingerprint
    /// `known` (folders on an ssh host have none, so they always load in full).
    pub fn load_status_cached(&self, dir: &Path, cache: &Mutex<StatusCache>, known: Option<u64>) -> StatusLoad {
        match &self.machine {
            Machine::Local => status::load_status_cached(dir, cache, known),
            Machine::Remote(t) => StatusLoad::Changed { status: remote::load_status_remote(t, dir), fingerprint: None },
        }
    }

    /// `file`'s diff in the repository at `root`.
    pub fn load_diff(&self, root: &Path, file: &FileChange) -> Result<FileDiff, String> {
        match &self.machine {
            Machine::Local => diff::load_diff(root, file),
            Machine::Remote(t) => remote::load_diff_remote(t, root, file),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::git_diff::git::status::Status;

    #[test]
    fn local_by_default() {
        let b = GitBackend::new(Machine::Local);
        assert_eq!(b, GitBackend::default());
        assert!(!b.machine().is_remote());
        assert_eq!(b.machine().refresh_interval(), Duration::from_secs(2));

        let dir = std::env::temp_dir().join(format!("nex-backend-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let status = b.load_status(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_ne!(status, Status::NeedsLogin);
    }
}
