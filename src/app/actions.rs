//! Everything the user can ask for (keyboard shortcuts, buttons), and carrying it out.
//! Which keys ask for what is in `input/keymap.rs`.

use alacritty_terminal::grid::Scroll;
use egui::ViewportCommand;

use crate::agents;
use crate::app::workspace::layout;
use crate::file_explorer;
use crate::git_diff;
use crate::pane::{Axis, Direction, PaneId};
use crate::terminal::search::Search;

use crate::app::App;
use crate::app::input::zoom::EXPLORER_ZOOM_STEP;
use crate::app::ssh::follow::Place;
use crate::app::workspace::panes::{Pane, PaneRequest, Zoom};
use crate::app::workspace::tabs::tab_set::Shown;

/// How much of a split one resize shortcut moves its divider by.
const RESIZE_STEP: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    NewTab,
    NewWindow,
    /// Close a pane; `ClosePane(0)` means the focused one.
    ClosePane(PaneId),
    CloseTab(usize),
    Split(Axis),
    SplitPane(PaneId, Axis),
    Focus(Direction),
    FocusPane(PaneId),
    ResizeSplit(Direction),
    /// Swap the focused pane with its neighbor in this direction.
    Swap(Direction),
    /// Swap two panes of a tab (a header dropped on the middle of another pane).
    SwapPanes(PaneId, PaneId),
    /// Move a pane to this side of another (a header dropped on its edge), even across tabs.
    MovePane(PaneId, PaneId, Direction),
    /// Move a pane into the tab with this uid, beside its focused pane.
    PaneToTab(PaneId, u64),
    /// Move a pane out of its tab into a new one of its own.
    PaneToNewTab(PaneId),
    /// Drop a pane being dragged by its header back where it was.
    CancelPaneDrag,
    ToggleZoom,
    ToggleZoomPane(PaneId),
    Equalize,
    NextTab,
    PrevTab,
    /// A sideways swipe on a pane: the next tab (`true`) or the previous, without wrapping.
    SwipeTab(bool),
    GotoTab(usize),
    /// Back to the tab shown before this one (the phone's Back; see `workspace/tabs/history.rs`).
    GoBack,
    Copy,
    FontBigger,
    FontSmaller,
    FontReset,
    ReloadConfig,
    Quit,
    ScrollPageUp,
    ScrollPageDown,
    ScrollTop,
    ScrollBottom,
    ClearScreen,
    ToggleSearch,
    /// Open the Files tab, switch to it, or (from it) back to the previous tab.
    ToggleExplorer,
    /// Split a file explorer off the focused pane, showing its directory.
    ExploreHere,
    CloseExplorer,
    /// Open a Changes (git diff) pane beside the focused pane, or close the tab's one.
    ToggleGitDiff,
    /// Open an Agents pane beside the focused pane, or close the tab's one.
    ToggleAgents,
    /// Show the Agents tab (the title bar's Agents label; opening it the first time), or
    /// from it, go back to the terminal tab.
    ToggleAgentsTab,
    /// Share this machine's microphone with a pane's ssh host, or stop; `ToggleMic(0)` means
    /// the focused pane (see `ssh/mic.rs`).
    ToggleMic(PaneId),
    /// Make a pane the sticky one, which follows the user to every tab, or unpin it
    /// (Shift + the header's ×, or Ctrl+Shift+P); `ToggleSticky(0)` means the focused pane.
    ToggleSticky(PaneId),
}

impl App {
    /// Carry out `action`. In `ClosePane`, `ToggleMic` and `ToggleSticky`, pane 0 stands for the
    /// focused pane.
    pub(super) fn apply(&mut self, ctx: &egui::Context, action: Action) {
        let focused = self.focused_pane();
        let or_focused = |id: PaneId| if id == 0 { focused } else { Some(id) };
        match action {
            Action::NewTab => self.open_from(ctx, focused, Place::Tab),
            Action::NewWindow => self.new_window(),
            Action::ClosePane(id) => {
                if let Some(id) = or_focused(id) {
                    self.user_closing();
                    self.close_pane(ctx, id)
                }
            }
            Action::CloseTab(i) => {
                self.user_closing();
                self.close_tab(i)
            }
            Action::Split(axis) => {
                if let Some(id) = focused {
                    self.split(ctx, id, axis)
                }
            }
            Action::SplitPane(id, axis) => self.split(ctx, id, axis),
            Action::Focus(dir) => self.focus_direction(dir),
            Action::FocusPane(id) => {
                if let Some(tab) = self.tab_with(id) {
                    tab.focused = id;
                }
            }
            Action::ResizeSplit(dir) => {
                if let Some((path, ratio)) = focused.and_then(|id| self.cur_tab_mut()?.root.resized(id, dir, RESIZE_STEP)) {
                    self.set_split_ratio(&path, ratio);
                }
            }
            Action::Swap(dir) => self.swap_direction(ctx, dir),
            Action::SwapPanes(a, b) => self.swap_panes(ctx, a, b, None),
            Action::MovePane(pane, target, dir) => self.move_pane(ctx, pane, target, dir),
            Action::PaneToTab(pane, uid) => self.pane_to_tab(ctx, pane, uid),
            Action::PaneToNewTab(pane) => self.pane_to_new_tab(ctx, pane),
            Action::CancelPaneDrag => self.cancel_pane_drag(ctx),
            Action::ToggleZoom => self.toggle_zoom(ctx, None),
            Action::ToggleZoomPane(id) => self.toggle_zoom(ctx, Some(id)),
            Action::Equalize => self.equalize_splits(ctx),
            Action::NextTab => self.cycle_tab(true),
            Action::PrevTab => self.cycle_tab(false),
            Action::SwipeTab(forward) => self.swipe_tab(forward),
            Action::GotoTab(i) => self.goto_tab(i),
            Action::GoBack => self.go_back(),
            Action::Copy => self.copy_selection(ctx),
            Action::FontBigger | Action::FontSmaller | Action::FontReset => self.change_font(ctx, action),
            Action::ReloadConfig => self.reload_config(ctx),
            Action::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            Action::ScrollPageUp | Action::ScrollPageDown | Action::ScrollTop | Action::ScrollBottom => self.scroll_focused(action),
            Action::ToggleExplorer => self.toggle_explorer(ctx),
            Action::ToggleGitDiff => self.toggle_git_diff(ctx),
            Action::ToggleAgents => self.toggle_agents(ctx),
            Action::ToggleAgentsTab => self.toggle_agents_tab(),
            Action::ToggleMic(id) => {
                if let Some(id) = or_focused(id) {
                    self.toggle_mic(ctx, id)
                }
            }
            Action::ToggleSticky(id) => {
                if let Some(id) = or_focused(id) {
                    self.toggle_sticky(ctx, id)
                }
            }
            Action::ExploreHere => {
                if let Some(id) = focused {
                    self.split_explorer(ctx, id, Axis::Horizontal)
                }
            }
            Action::CloseExplorer => {
                self.user_closing();
                self.close_explorer()
            }
            Action::ToggleSearch => self.toggle_search(),
            Action::ClearScreen => self.clear_screen(),
        }
    }

    /// Swap the focused pane with its neighbor in direction `dir`.
    fn swap_direction(&mut self, ctx: &egui::Context, dir: Direction) {
        if let Some(id) = self.focused_pane()
            && let Some(next) = layout::neighbor(&self.frame.card_rects, id, dir)
        {
            // A pinned pane crosses to the other pane's side, whichever of the two has focus.
            let pin_to = if self.is_sticky(id) { dir } else { dir.opposite() };
            self.swap_panes(ctx, id, next, Some(pin_to));
        }
    }

    /// Give every pane of the tab an equal share of what the pinned ones leave.
    fn equalize_splits(&mut self, ctx: &egui::Context) {
        if let Some(tab) = self.tabs.current_mut() {
            self.sticky.equalize(&mut tab.root);
            tab.motion.kick_reflow(ctx);
        }
    }

    /// Copy what is selected in the focused terminal.
    fn copy_selection(&mut self, ctx: &egui::Context) {
        if let Some(text) = self.focused_terminal().and_then(|t| t.selection_text()) {
            self.clipboard_toast(ctx, "Copied", &text);
            ctx.copy_text(text);
        }
    }

    /// Ask the shell to redraw on a clean screen: clear + form feed (Ctrl+L).
    fn clear_screen(&mut self) {
        if let Some(t) = self.focused_terminal() {
            t.input(b"\x0c".to_vec());
        }
    }

    /// Start another nex process in the focused directory, with the same config and app id.
    fn new_window(&self) {
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.args(&self.launch.new_window_args);
            if let Some(cwd) = self.focused_cwd() {
                cmd.current_dir(cwd);
            }
            let _ = cmd.spawn();
        }
    }

    /// Move focus to the pane next to the focused one, by on-screen position.
    fn focus_direction(&mut self, dir: Direction) {
        let Some(id) = self.focused_pane() else { return };
        let Some(next) = layout::neighbor(&self.frame.card_rects, id, dir) else { return };
        if let Some(tab) = self.cur_tab_mut() {
            tab.focused = next;
        }
    }

    /// Zoom the focused pane (or `pane`, focusing it first) to fill the tab, or unzoom.
    /// The card and its text scale between the slot and the whole tab.
    fn toggle_zoom(&mut self, ctx: &egui::Context, pane: Option<PaneId>) {
        let Some(tab) = self.cur_tab_mut() else { return };
        if let Some(id) = pane {
            tab.focused = id;
        }
        let zoomed = !tab.zoomed && tab.root.len() > 1;
        if zoomed == tab.zoomed {
            return;
        }
        let focused = tab.focused;
        let ids = tab.root.panes();
        // Zooming in, the other panes fade out from their last frame.
        let others = if zoomed {
            ids.into_iter()
                .filter(|&id| id != focused)
                .map(|id| {
                    let (title, process) = self.pane_label_owned(id);
                    let shapes = self.panes.terminal(id).map(|t| t.shapes()).unwrap_or_default();
                    (id, title, process, shapes)
                })
                .collect()
        } else {
            Vec::new()
        };
        if let Some(tab) = self.cur_tab_mut() {
            tab.zoomed = zoomed;
            tab.motion.kick_zoom(ctx, focused, zoomed, others);
        }
    }

    /// Next/previous tab. The Files tab, when open, sits before the first terminal tab in
    /// the cycle.
    fn cycle_tab(&mut self, forward: bool) {
        let n = self.tabs.len();
        match self.tabs.shown() {
            Some(Shown::Home) => {
                if n > 0 {
                    self.show_tab(if forward { 0 } else { n - 1 });
                }
            }
            Some(Shown::Tab(i)) => {
                let at_edge = if forward { i + 1 == n } else { i == 0 };
                if at_edge && self.tabs.home().is_some() {
                    self.tabs.show_home();
                } else {
                    self.show_tab(if forward { (i + 1) % n } else { (i + n - 1) % n });
                }
            }
            None => {}
        }
    }

    /// Go to tab `i` (Alt+1..9, Cmd+1..9 on macOS); the 9th means "last tab".
    fn goto_tab(&mut self, i: usize) {
        if i == 8 && !self.tabs.is_empty() {
            self.show_tab(self.tabs.len() - 1);
        } else if i < self.tabs.len() {
            self.show_tab(i);
        }
    }

    /// Zoom the focused pane's font in, out, or back to the config size. A file explorer
    /// zooms its whole listing instead.
    fn change_font(&mut self, ctx: &egui::Context, action: Action) {
        let Some(id) = self.focused_pane() else { return };
        let pane = self.panes.get_mut(id);
        match pane.as_deref().map_or(Zoom::Font { smooth: false }, Pane::zoom) {
            Zoom::Own => {
                let Some(pane) = pane else { return };
                match action {
                    Action::FontBigger => pane.zoom_by(EXPLORER_ZOOM_STEP, None),
                    Action::FontSmaller => pane.zoom_by(1.0 / EXPLORER_ZOOM_STEP, None),
                    _ => pane.reset_zoom(),
                }
            }
            Zoom::Fixed => {}
            Zoom::Font { .. } => {
                let size = self.pane_font(id);
                let size = match action {
                    Action::FontBigger => Some(size + 1.0),
                    Action::FontSmaller => Some(size - 1.0),
                    _ => None,
                };
                self.set_pane_font(ctx, id, size);
            }
        }
    }

    fn scroll_focused(&mut self, action: Action) {
        let Some(t) = self.focused_terminal() else { return };
        t.scroll_to(match action {
            Action::ScrollPageUp => Scroll::PageUp,
            Action::ScrollPageDown => Scroll::PageDown,
            Action::ScrollTop => Scroll::Top,
            _ => Scroll::Bottom,
        });
    }

    /// Open search in the focused terminal. Pressing it again in the same pane closes search;
    /// in another pane, moves it there.
    fn toggle_search(&mut self) {
        // Nothing to search in a file explorer.
        let focused = self.focused_pane().filter(|&id| self.panes.is_terminal(id));
        self.input.search = match (self.input.search.take(), focused) {
            (Some(s), Some(id)) if s.pane != id => Some(Search::new(id)),
            (Some(_), _) => None,
            (None, Some(id)) => Some(Search::new(id)),
            (None, None) => None,
        };
    }

    /// Carry out what the user asked for this frame: the pending actions, then what panes asked
    /// for while painting.
    pub(in crate::app) fn drain_pending(&mut self, ctx: &egui::Context) {
        if !self.pending.is_empty() || !self.pane_requests.is_empty() {
            // Including ones pushed since the frame began (a config reload from the poll).
            self.mark_session_dirty();
        }
        for action in std::mem::take(&mut self.pending) {
            self.apply(ctx, action);
            // A tab of a restore still under way, just shown: open it before anything else
            // goes to it or it is drawn.
            self.open_shown_pending_panes(ctx);
        }
        for (pane, request) in std::mem::take(&mut self.pane_requests) {
            match request {
                PaneRequest::Explorer(file_explorer::Request::OpenTerminal(dir)) => self.open_terminal_in(ctx, pane, dir),
                PaneRequest::Diff(git_diff::Request::Reveal(path)) => self.reveal_from_diff(ctx, pane, &path),
                PaneRequest::Explorer(file_explorer::Request::NeedsLogin(host)) | PaneRequest::Diff(git_diff::Request::NeedsLogin(host)) => {
                    self.remote_pane_login_failed(ctx, &host)
                }
                PaneRequest::Agents(agents::Request::Focus(target)) => {
                    // A jump that moved nothing (no pane for it, nothing opened) is over.
                    let before = (self.focused_pane(), self.tabs.len());
                    self.focus_agent(ctx, target);
                    if (self.focused_pane(), self.tabs.len()) == before
                        && let Some(a) = self.panes.get_mut(pane).and_then(Pane::agents_mut)
                    {
                        a.jump_missed();
                    }
                }
                PaneRequest::RunCode(code) => self.run_code_block(ctx, pane, code),
                PaneRequest::Agents(agents::Request::Dismiss(target)) => self.dismiss_agent(target),
                PaneRequest::Agents(agents::Request::SpawnSub(parent)) => self.spawn_sub_agent(parent),
                PaneRequest::Agents(agents::Request::OpenNote { folder, file }) => self.open_note(ctx, pane, folder, file),
                PaneRequest::Agents(agents::Request::NewNote { folder }) => self.new_note(ctx, pane, folder),
                PaneRequest::Agents(agents::Request::DeleteNote { folder, file, title, identity }) => {
                    self.confirm_delete_note(folder, file, title, identity)
                }
                PaneRequest::Agents(agents::Request::MoveNote { folder, file, title, identity }) => self.ask_move_note(folder, file, title, identity),
            }
        }
    }
}
