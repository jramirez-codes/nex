//! A stand-in `ssh` for tests, found through `PATH`.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Adds all it is sent to `log` and answers with `answer`.
pub const RECORD: &str = "cat >> \"$here/log\"\ncat \"$here/answer\"\n";

/// `PATH` is the whole process's, and `cargo test` runs the tests in one: one at a time.
static ALONE: Mutex<()> = Mutex::new(());

/// While it lives, `ssh` is the script it was made with. Its files are found from the script's own
/// place, so one still running as another test begins keeps to its own.
pub struct FakeSsh {
    pub log: PathBuf,
    pub answer: PathBuf,
    /// The folder with both, for what else the script reads.
    pub root: PathBuf,
    path: Option<std::ffi::OsString>,
    _alone: MutexGuard<'static, ()>,
}

impl FakeSsh {
    /// `script` is shell; `$here` in it is [`root`](Self::root).
    pub fn new(name: &str, script: &str) -> FakeSsh {
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("nex-fake-ssh-{name}-{}", std::process::id()));
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).expect("a folder for it");
        std::fs::write(bin.join("ssh"), format!("#!/bin/sh\nhere=$(dirname \"$(dirname \"$0\")\")\n{script}")).expect("the script written");
        std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).expect("the script made to run");
        let path = std::env::var_os("PATH");
        let mut folders = vec![bin];
        folders.extend(path.iter().flat_map(std::env::split_paths));
        // SAFETY: only tests change the environment, those with this lock one at a time.
        unsafe { std::env::set_var("PATH", std::env::join_paths(folders).expect("a PATH")) };
        FakeSsh { log: root.join("log"), answer: root.join("answer"), root, path, _alone: alone }
    }
}

impl Drop for FakeSsh {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            // SAFETY: as above.
            unsafe { std::env::set_var("PATH", path) };
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
