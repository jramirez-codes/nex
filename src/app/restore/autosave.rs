//! Writing the session file: autosave on a thread while nex runs, and once more on exit.

use crate::app::App;
use crate::jobs::Wake;
use crate::session::{self, PaneNode, PaneState, Session};

/// A wake that does nothing: an autosave's answer waits for the next frame, it doesn't ask for one.
struct NoWake;

impl Wake for NoWake {
    fn wake(&self) {}
}

/// A resume read the UI thread leaves to the autosave thread: leaf `leaf` runs `argv` as job `pid`.
pub(super) struct ResumeRead {
    pub(super) leaf: usize,
    pub(super) argv: Vec<String>,
    pub(super) pid: u32,
}

/// Every leaf of `s`, in the order snapshots number them.
pub(super) fn leaves_mut(s: &mut Session) -> Vec<&mut PaneState> {
    fn walk<'a>(node: &'a mut PaneNode, out: &mut Vec<&'a mut PaneState>) {
        match node {
            PaneNode::Leaf(p) => out.push(p),
            PaneNode::Split { a, b, .. } => {
                walk(a, out);
                walk(b, out);
            }
        }
    }
    let mut out = Vec::new();
    for t in s.tabs.iter_mut().chain(s.explorer.as_mut()) {
        walk(&mut t.root, &mut out);
    }
    out
}

/// The autosave's work, run on its own thread: put each of `reads`' resume commands (from
/// `resume`) into the snapshot `s`, serialize it once, and `write` it unless it equals `last`.
/// Returns the JSON when it differed, also if the write failed (reported here), so a broken
/// disk isn't retried every poll.
pub(super) fn write_autosave(
    mut s: Session,
    reads: &[ResumeRead],
    resume: impl Fn(&[String], u32) -> Option<Vec<String>>,
    last: Option<&str>,
    write: impl FnOnce(&str) -> std::io::Result<bool>,
) -> Option<String> {
    let mut leaves = leaves_mut(&mut s);
    for r in reads {
        if let (Some(cmd), Some(leaf)) = (resume(&r.argv, r.pid), leaves.get_mut(r.leaf)) {
            leaf.command = Some(cmd);
        }
    }
    let json = s.to_json();
    if last == Some(json.as_str()) {
        return None;
    }
    if let Err(e) = write(&json) {
        eprintln!("nex: session: {e}");
    }
    Some(json)
}

impl App {
    /// Write the session if it changed since the last write (called every process poll). The
    /// UI thread takes the snapshot; reading the agents' resume ids, the JSON and the write
    /// happen on a thread, whose answer `session_frame` picks up.
    pub(in crate::app) fn autosave_session(&mut self) {
        self.autosave_with(session::save_json);
    }

    /// [`autosave_session`](Self::autosave_session) writing with `write` (given the ticket
    /// taken for this snapshot).
    pub(in crate::app) fn autosave_with(&mut self, write: impl FnOnce(u64, &str) -> std::io::Result<bool> + Send + 'static) {
        if !self.keeps_session() || !std::mem::take(&mut self.session.dirty) {
            return;
        }
        if self.session.autosave.running() {
            // One at a time: the one being written was compared with the last write, and a
            // second, started now, would compare with that same stale write. This change waits
            // for the next poll.
            self.session.dirty = true;
            return;
        }
        let mut reads = Vec::new();
        let Some(s) = self.snapshot_with(&mut |leaf, argv, pid| {
            reads.push(ResumeRead { leaf, argv: argv.to_vec(), pid });
            None
        }) else {
            return;
        };
        // Taken here, so the file ends with the newest snapshot whichever write is last to run.
        let ticket = session::write_ticket();
        let last = self.session.saved_session.clone();
        let work = move || write_autosave(s, &reads, crate::agents::local::resume_command, last.as_deref(), |json| write(ticket, json));
        if !self.session.autosave.start("nex-autosave", NoWake, work) {
            self.session.dirty = true;
        }
    }

    /// Quitting with tabs open: save them. (A window that emptied already decided in
    /// `close_if_empty` whether to forget the session.)
    pub(in crate::app) fn save_session_on_exit(&mut self) {
        if !self.keeps_session() {
            return;
        }
        // Whatever an autosave still has to say is older than this.
        self.session.autosave.cancel();
        // Catch a program started since the last poll.
        for (_, t) in self.panes.terminals_mut() {
            t.refresh_process_info();
        }
        if let Some(s) = self.snapshot_session()
            && let Err(e) = session::save(&s)
        {
            eprintln!("nex: session: {e}");
        }
    }
}
