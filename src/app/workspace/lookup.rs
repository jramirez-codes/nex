//! Finding the shown tab, the focused pane, and where panes are: which tab holds a pane, the
//! folder (and host) it works in, and the label it goes by.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use crate::app::App;
use crate::app::workspace::Location;
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tabs::tab::Tab;
use crate::pane::PaneId;
use crate::remote::exec::Transport;
use crate::remote::machine::Machine;

impl App {
    pub(in crate::app) fn focused_pane(&self) -> Option<PaneId> {
        self.cur_tab().map(|t| t.focused)
    }

    /// The tab being shown: the Files tab or the active terminal tab.
    pub(in crate::app) fn cur_tab(&self) -> Option<&Tab> {
        self.tabs.current()
    }

    pub(in crate::app) fn cur_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.current_mut()
    }

    /// The tab (Files or terminal) containing `pane`: the shown one if it does (the sticky
    /// pane is in every tab).
    pub(in crate::app) fn tab_with(&mut self, pane: PaneId) -> Option<&mut Tab> {
        let shown = self.cur_tab().filter(|t| t.contains(pane)).map(|t| t.uid);
        let uid =
            self.tabs.home().into_iter().chain(self.tabs.iter()).find(|t| shown.map_or_else(|| t.contains(pane), |u| t.uid == u)).map(|t| t.uid)?;
        if self.tabs.home().is_some_and(|t| t.uid == uid) {
            self.tabs.home_mut()
        } else {
            let i = self.tabs.index_of_uid(uid)?;
            self.tabs.get_mut(i)
        }
    }

    /// Index of the terminal tab holding `pane` (not the Files tab).
    pub(super) fn tab_index_with(&self, pane: PaneId) -> Option<usize> {
        self.tabs.iter().position(|t| t.contains(pane))
    }

    pub(in crate::app) fn show_tab(&mut self, index: usize) {
        self.tabs.show(index);
    }

    /// Show the tab (terminal or Files) with `uid`, if it is still open.
    pub(in crate::app) fn show_tab_uid(&mut self, uid: u64) {
        self.tabs.show_uid(uid);
    }

    pub(in crate::app) fn focused_cwd(&self) -> Option<PathBuf> {
        self.focused_pane().and_then(|id| self.pane_cwd(id))
    }

    /// Working directory of a pane on this machine: the shell's cwd, or the folder a explorer
    /// is showing (`None` for one showing a folder on an ssh host).
    pub(in crate::app) fn pane_cwd(&self, id: PaneId) -> Option<PathBuf> {
        self.panes.get(id)?.cwd()
    }

    /// Where a pane works, ssh hosts included: a terminal in an `ssh` session (or on the
    /// host the window is connected to) is in its folder there. `fresh` asks the OS what
    /// the terminal runs now, rather than taking the last poll's answer (cheap enough for
    /// every frame).
    pub(in crate::app) fn pane_location(&mut self, id: PaneId, fresh: bool) -> Option<Location> {
        // Panes elsewhere need a Unix shell to run their scripts (see `remote::exec`).
        if crate::platform::REMOTE_PANES
            && let Some(t) = self.panes.terminal_mut(id)
            && let Some(transport) = match &t.remote {
                Some(r) => Some(Transport::Nex(r.host.clone())),
                None => if fresh { t.ssh_target() } else { t.last_ssh_target() }.map(Transport::Ssh),
            }
        {
            // Where the remote side didn't say, its home.
            let dir = self.pane_remote_cwd(id).unwrap_or_else(|| "~".into());
            return Some(Location { machine: Machine::Remote(Arc::new(transport)), dir: PathBuf::from(dir) });
        }
        self.panes.get(id)?.location()
    }

    /// The directory terminal `id` is in on the host it's on (its `ssh` session's, or the
    /// host the window is connected to): what the remote shell reported (see
    /// [`Terminal::remote_cwd`]), else, for a pane showing a `nex-host` agent (which reports
    /// neither), the directory the host says that agent runs in.
    ///
    /// [`Terminal::remote_cwd`]: crate::terminal::Terminal::remote_cwd
    pub(in crate::app) fn pane_remote_cwd(&self, id: PaneId) -> Option<String> {
        let t = self.panes.terminal(id)?;
        let showing = || match &t.remote {
            Some(r) => Some((crate::app::ssh::hosts::direct_target(&r.host), r.session.lock().unwrap_or_else(|e| e.into_inner()).clone()?)),
            None => Some((t.last_ssh_target()?.normalized(), t.remote_agent()?)),
        };
        self.ssh.remote_hosts.pane_dir(t.remote_cwd(), showing)
    }

    /// [`pane_location`](Self::pane_location), else this machine's home folder.
    pub(in crate::app) fn pane_location_or_home(&mut self, id: PaneId) -> Location {
        self.pane_location(id, true).unwrap_or_else(|| Location::local(crate::platform::home_dir().unwrap_or_else(|| PathBuf::from("/"))))
    }

    /// `(title, process)` for a pane's tab and header, read every frame (see
    /// [`Pane::label`]); empty for a pane that's gone.
    pub(in crate::app) fn pane_label(&self, id: PaneId) -> (Cow<'_, str>, &str) {
        self.panes.get(id).map(Pane::label).unwrap_or_default()
    }

    /// [`pane_label`](Self::pane_label) to keep: for the ghost of a pane or tab that is closing.
    pub(in crate::app) fn pane_label_owned(&self, id: PaneId) -> (String, String) {
        let (title, process) = self.pane_label(id);
        (title.into_owned(), process.to_string())
    }

    /// The pane whose label names `tab` in the tab strip (see [`Tab::header_pane`]).
    pub(in crate::app) fn tab_header_pane(&self, tab: &Tab) -> PaneId {
        tab.header_pane(|id| self.panes.is_terminal(id))
    }

    /// Note each tab's focused terminal (the Agents tab's too), so its header keeps that name
    /// while another kind of pane has focus, and its Agents pane knows which terminal is
    /// beside it. Likewise the pane last worked in, of any kind but that. Run once a frame, it catches focus however it moved.
    pub(in crate::app) fn remember_terminal_focus(&mut self) {
        let panes = &self.panes;
        for tab in self.tabs.all_mut() {
            if panes.is_terminal(tab.focused) {
                tab.last_terminal = Some(tab.focused);
            }
            if panes.kind(tab.focused).is_some_and(|k| k != crate::pane::PaneKind::Agents) {
                tab.last_worked = Some(tab.focused);
            }
        }
    }
}
