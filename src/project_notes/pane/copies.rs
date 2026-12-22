//! Copies kept on this machine of text that couldn't be written where it belongs, or might not
//! be (a note on a host being closed, a note about to be deleted), in `unsaved-notes` in nex's
//! state folder.

use std::io;
use std::path::{Path, PathBuf};

use nex_host::notes::{self, UNTITLED};
use nex_host::util::now_ms;

/// How many names are tried for a copy before giving up.
const COPY_NAME_TRIES: u32 = 1000;
/// Where a note's text is kept on this machine when it can't be written where it belongs:
/// `<nex's state folder>/unsaved-notes`.
pub(super) fn copies_dir() -> Option<PathBuf> {
    #[cfg(not(test))]
    let state = crate::platform::state_dir();
    // Tests that drop a pane must not leave copies in the real state folder.
    #[cfg(test)]
    let state = Some(std::env::temp_dir().join(format!("nex-note-pane-state-{}", std::process::id())));
    state.map(|dir| dir.join("unsaved-notes"))
}

/// Keep `text` in folder `dir` as `<slug of its title>-<unix ms>.md`; the file's path.
pub(super) fn write_copy(dir: &Path, text: &str) -> io::Result<PathBuf> {
    use std::io::Write as _;
    std::fs::create_dir_all(dir)?;
    let stem = format!("{}-{}-{}", notes::slug(&new_title(text)), now_ms(), std::process::id());
    // Never over another copy (two panes of one title closing in the same ms): each its own file.
    for n in 0..COPY_NAME_TRIES {
        let name = if n == 0 { format!("{stem}.md") } else { format!("{stem}-{n}.md") };
        let path = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "too many copies of one name"))
}

/// The copies left in nex's `unsaved-notes` folder (by an earlier run, or one this run
/// couldn't write where they belonged), as a line to show once at start: `None` when there
/// are none.
pub fn leftover_copies() -> Option<String> {
    let dir = copies_dir()?;
    let count = std::fs::read_dir(&dir).ok()?.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "md")).count();
    match count {
        0 => None,
        1 => Some(format!("A note's text couldn't be saved where it belonged: the copy is in {}", dir.display())),
        n => Some(format!("{n} notes' text couldn't be saved where it belonged: the copies are in {}", dir.display())),
    }
}

/// The title a note made from `text` gets: its `# ` heading, else `Untitled`.
pub(super) fn new_title(text: &str) -> String {
    notes::title_of(text).unwrap_or_else(|| UNTITLED.to_string())
}
