//! Changes panes following their tab's focus, and the cheap per-frame key that says when
//! anything they follow has moved.

use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use crate::app::App;
use crate::app::workspace::panes::Pane;
use crate::pane::{PaneId, PaneKind};
use crate::remote::exec::Transport;
use crate::terminal::Terminal;

/// Hashed after each tab's panes, so where one tab ends and the next starts is in the key.
const TAB_END: u64 = u64::MAX;

impl App {
    /// Changes panes follow their tab's focus: focusing a terminal (or a Files pane) shows
    /// its directory's repository. Run every frame; it only does the work when the focus, a
    /// pane's folder or a Changes pane moved (see `follow_key`), and only reloads when the
    /// folder changes.
    pub(in crate::app) fn follow_focus(&mut self) -> bool {
        if !self.panes.has(PaneKind::Diff) {
            self.panes.followed = None;
            return false;
        }
        let key = self.follow_key();
        if self.panes.followed == Some(key) {
            return false;
        }
        self.follow_tabs();
        // Recomputed: following can move a Changes pane's folder, which is in the key.
        self.panes.followed = Some(self.follow_key());
        true
    }

    /// Point each tab's Changes panes at the folder of the tab's focused pane: the work
    /// [`follow_focus`](Self::follow_focus) skips while nothing moved.
    pub(in crate::app) fn follow_tabs(&mut self) {
        let mut tabs: Vec<(Vec<PaneId>, PaneId)> =
            self.tabs.home().into_iter().chain(self.tabs.iter()).map(|t| (t.root.panes(), t.focused)).collect();
        // The shown tab goes last, so a pinned (sticky) Changes pane, which is in every tab,
        // follows the focus of the tab on screen.
        if let Some(shown) = self.cur_tab().map(|t| t.uid)
            && let Some(i) = self.tabs.home().into_iter().chain(self.tabs.iter()).position(|t| t.uid == shown)
        {
            let t = tabs.remove(i);
            tabs.push(t);
        }
        for (panes, focused) in tabs {
            if self.panes.diff(focused).is_some() {
                continue;
            }
            let Some(at) = self.pane_location(focused, false) else { continue };
            for id in panes {
                if let Some(d) = self.panes.diff_mut(id) {
                    d.follow(at.clone());
                    d.origin = Some(focused);
                }
            }
        }
    }

    /// A hash of everything [`follow_focus`](Self::follow_focus) reads: which tab is shown,
    /// each tab's panes and focus, where each Changes pane is, and the inputs to the focused
    /// panes' locations (a terminal's cwd, foreground job and, in an ssh session or on a
    /// connected host, its remote folder). Cheap: no allocation for local panes, no parsing.
    fn follow_key(&self) -> u64 {
        let ptr = |t: Option<&Arc<Transport>>| t.map(|t| Arc::as_ptr(t) as usize);
        let host = |t: &Terminal| t.remote.as_ref().map(|r| Arc::as_ptr(&r.host) as usize);
        // Folders are hashed as bytes, not as `Path`s (which hash component by component, a
        // few times slower): two spellings of one folder only cost one more run.
        let mut h = KeyHasher::default();
        self.cur_tab().map(|t| t.uid).hash(&mut h);
        let tabs = || self.tabs.home().into_iter().chain(self.tabs.iter());
        for t in tabs() {
            t.uid.hash(&mut h);
            t.focused.hash(&mut h);
            for id in t.root.iter() {
                id.hash(&mut h);
            }
            TAB_END.hash(&mut h);
        }
        // One pass over the store, rather than a lookup per pane of every tab.
        for (id, d) in self.panes.diffs() {
            id.hash(&mut h);
            d.dir.as_os_str().hash(&mut h);
            ptr(d.transport()).hash(&mut h);
        }
        for t in tabs() {
            let focused = t.focused;
            match self.panes.get(focused) {
                Some(Pane::Diff(_)) | Some(Pane::Agents(_)) | Some(Pane::Note(_)) => {}
                Some(Pane::Terminal(term)) => {
                    term.cwd.as_deref().map(Path::as_os_str).hash(&mut h);
                    term.process.hash(&mut h);
                    term.foreground_job().hash(&mut h);
                    host(term).hash(&mut h);
                    if term.remote.is_some() || term.process == "ssh" {
                        self.pane_remote_cwd(focused).hash(&mut h);
                    }
                }
                Some(Pane::Explorer(b)) => {
                    b.dir.as_os_str().hash(&mut h);
                    ptr(b.transport()).hash(&mut h);
                }
                None => 0u8.hash(&mut h),
            }
        }
        h.finish()
    }
}

/// FxHash's rotation before each word is mixed in.
const FX_ROTATE: u32 = 5;
/// FxHash's multiplier.
const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

/// The hasher [`App::follow_key`] runs every frame: FxHash's mix, one multiply per word.
/// SipHash (`DefaultHasher`) over its few dozen small values took longer than the work the key
/// saves. Nothing here is attacker-chosen, and a collision only skips one follow until the
/// next change.
#[derive(Default)]
struct KeyHasher(u64);

impl KeyHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(FX_ROTATE) ^ word).wrapping_mul(FX_SEED);
    }
}

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut words = bytes.chunks_exact(8);
        for w in &mut words {
            self.add(u64::from_le_bytes(w.try_into().unwrap_or_default()));
        }
        let mut tail = [0u8; 8];
        let rest = words.remainder();
        tail[..rest.len()].copy_from_slice(rest);
        self.add(u64::from_le_bytes(tail) ^ ((rest.len() as u64) << 56));
    }

    fn write_u8(&mut self, n: u8) {
        self.add(n.into());
    }

    fn write_u32(&mut self, n: u32) {
        self.add(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
}
