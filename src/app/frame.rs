//! The frame loop: what eframe calls, and the order one frame runs in. The steps it calls
//! live in the file for their concern.

use std::time::Instant;

use egui::{Pos2, Rect};

use crate::pane::PaneId;
use crate::ui::surfaces::backdrop::Backdrop;

use crate::app::connect;
use crate::app::workspace::tabs::tab_set::Shown;
use crate::app::{App, TITLEBAR_HEIGHT};

/// Widest font atlas egui may make. Its default is the GPU's limit, 16384 px.
const MAX_ATLAS_SIDE: usize = 4096;

/// What a frame started from, to tell what it changed.
struct FrameStart {
    /// There was input, or a request left from the last frame.
    asked: bool,
    layout: LayoutFingerprint,
    /// Every terminal's output so far (`App::output_generation`).
    output: u64,
}

/// See [`App::layout_fingerprint`].
type LayoutFingerprint = (usize, bool, PaneId, usize, Option<Shown>);

impl eframe::App for App {
    // The one sanctioned OS check outside platform/: eframe's `on_exit` has a different signature per renderer.
    /// Stop sharing the microphone, so hosts get their own `~/.asoundrc` back. Save the
    /// session, then close the note panes and wait for their last writes.
    #[cfg(not(target_os = "ios"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_mics();
        self.quit_notes(Self::save_session_on_exit);
    }

    /// The same on iOS, where eframe draws with wgpu (no glow context to pass).
    #[cfg(target_os = "ios")]
    fn on_exit(&mut self) {
        self.stop_mics();
        self.quit_notes(Self::save_session_on_exit);
    }

    /// Files dragged in from another window, reported as winit does on X11, and the system
    /// Back key (see `workspace/tabs/history.rs`).
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.system_back(ctx, raw_input);
        // egui makes its font atlas as wide as the GPU allows (16384 px), most of it empty,
        // in memory and again on the GPU. A narrower atlas grows taller only as glyphs need it.
        raw_input.max_texture_side = raw_input.max_texture_side.map(|side| side.min(MAX_ATLAS_SIDE));
        if let Some(mut dnd) = self.dnd.take() {
            dnd.feed(ctx, raw_input, || self.paste_uploads_files());
            self.dnd = Some(dnd);
        }
        // Android: the window covers the whole screen; keep nex out from under the status bar
        // and navigation bar.
        if let (Some([l, t, r, b]), Some(screen)) = (crate::platform::content_rect_px(), raw_input.screen_rect) {
            let ppp = ctx.pixels_per_point();
            let free = Rect::from_min_max(Pos2::new(l / ppp, t / ppp), Pos2::new(r / ppp, b / ppp)).intersect(screen);
            if free.is_positive() {
                raw_input.screen_rect = Some(free);
            }
        }
        // The connect screen's text fields take what the on-screen keyboard typed; terminals
        // take it in `handle_keyboard`.
        // So does the field of the dialog that moves a note.
        if self.connect.active && self.tabs.is_empty() || self.note_move.asking() {
            connect::take_typed(&mut raw_input.events);
        } else if self.note_move.dropping() {
            drop(crate::platform::typed_text());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Clear where the window is see-through; black under what is flattened onto it.
        let translucent = Backdrop::new(&self.cfg, &crate::platform::WINDOW, false).translucent;
        if translucent { [0.0, 0.0, 0.0, 0.0] } else { [0.0, 0.0, 0.0, 1.0] }
    }

    /// One frame: read PTY output, handle keys, draw, handle the mouse, then apply whatever
    /// the user asked for along the way.
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        trace_first_frame();
        self.update_backdrop(ctx, frame);
        if std::mem::take(&mut self.timers.config_warnings_due) {
            self.show_config_warnings(ctx);
        }
        self.update_metrics(ctx);
        self.update_content_area(ctx);
        if !self.launch.started && !self.connect.active {
            self.open_first_panes(ctx);
        }
        self.session_frame(ctx);

        // `nex://` links, before the connect screen: one may name the host to connect to.
        self.handle_links(ctx);

        // A thin client (Android, `--remote`) with nothing open: connect, then open the panes.
        if self.connect.active && self.tabs.is_empty() {
            self.connect_screen(ctx);
            // Just connected: the workspace draws in this same frame, under the handoff, so no
            // empty frame comes between the connect screen's last and the workspace's first.
            if self.tabs.is_empty() {
                return;
            }
        }

        let start = self.frame_start(ctx);
        self.take_results(ctx);
        if self.close_if_empty(ctx) {
            return;
        }
        self.timers.frame_active = start.asked || self.output_generation() != start.output;
        self.run_background(ctx);

        release_widget_focus(ctx);
        self.handle_keyboard(ctx);
        self.drain_pending(ctx);
        self.follow_focus();
        if self.close_if_empty(ctx) {
            return;
        }
        self.remember_terminal_focus();
        if start.asked || self.layout_fingerprint() != start.layout {
            self.mark_session_dirty();
        }

        self.draw_frame(ctx);
        self.handle_pointer(ctx);
        crate::platform::mirror_copies(ctx);
        crate::platform::sync_soft_keyboard(ctx);
        if !self.pending.is_empty() {
            self.drain_pending(ctx);
            ctx.request_repaint();
        }
        self.note_place();
        if self.layout_fingerprint() != start.layout {
            self.mark_session_dirty();
        }
        self.update_os_titlebar(ctx, frame);
    }
}

/// The steps of a frame, in the order `update` runs them.
impl App {
    /// The first shell is spawned on the first frame, once the window size is known: the last
    /// session's panes, or one new shell.
    fn open_first_panes(&mut self, ctx: &egui::Context) {
        self.launch.started = true;
        let restored = self.session.restore_at_start.take().is_some_and(|s| self.restore_session(ctx, s));
        crate::startup_trace::mark("session restored");
        if !restored {
            let cwd = std::env::current_dir().ok();
            self.new_tab(ctx, cwd, None);
        }
        if self.launch.open_explorer {
            // Opened as a file manager: the Files tab, at the first shell's folder.
            self.toggle_explorer(ctx);
            if let Some(item) = self.launch.select_at_start.take() {
                self.select_in_explorer(&item);
            }
        }
    }

    /// Notes where this frame starts from, and that the user is at the window if they are.
    fn frame_start(&mut self, ctx: &egui::Context) -> FrameStart {
        let had_input = ctx.input(|i| !i.events.is_empty());
        let had_requests = !self.pending.is_empty() || !self.pane_requests.is_empty();
        let start = FrameStart { asked: had_input || had_requests, layout: self.layout_fingerprint(), output: self.output_generation() };
        if ctx.input(|i| i.events.iter().any(is_user_input)) {
            self.session.last_user_input = Some(Instant::now());
            self.session.session_suspended = false;
        }
        start
    }

    /// Take in what came back since the last frame: terminal output, uploads, the shared
    /// microphone, jobs on ssh hosts.
    fn take_results(&mut self, ctx: &egui::Context) {
        self.poll_ptys(ctx);
        self.poll_uploads(ctx);
        self.poll_mics(ctx);
        self.ssh.remote_hosts.set_ctx(ctx);
        self.poll_agent_jobs(ctx);
        if let Some(n) = self.chrome.notice.take() {
            self.toast(ctx, n);
        }
    }

    /// What a pane or tab coming or going, or another tab showing, changes: the session is
    /// marked dirty when it differs. Cheap to build every frame.
    fn layout_fingerprint(&self) -> LayoutFingerprint {
        let panes = self.tabs.all().map(|t| t.root.len()).sum();
        (self.tabs.len(), self.tabs.home().is_some(), self.next_id, panes, self.tabs.shown())
    }

    /// Draw the workspace, and the handoff from the connect screen over it.
    fn draw_frame(&mut self, ctx: &egui::Context) {
        // Whatever this frame showed is complete before it is drawn.
        self.open_shown_pending_panes(ctx);
        self.clear_seen_attention(ctx);
        self.frame.glyphs.begin_frame(ctx);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.draw_window(ui));
        crate::startup_trace::mark_first("first frame laid out");
        self.frame.glyphs.end_frame(ctx);
        self.paint_handoff(ctx);
    }

    /// The mouse and fingers, once this frame's panes are where they are drawn.
    fn handle_pointer(&mut self, ctx: &egui::Context) {
        self.handle_pinch(ctx);
        self.keyboard_button(ctx);
        self.handle_tab_swipe(ctx);
        self.handle_mouse(ctx);
        if self.chrome.soft_keyboard {
            self.ask_for_keyboard(ctx);
        }
    }

    /// The OS's own title bar: its title, and its buttons where it draws them over nex's.
    fn update_os_titlebar(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let buttons_height =
            (self.cfg.window_decorations && crate::platform::WINDOW.overlays_titlebar()).then(|| TITLEBAR_HEIGHT * ctx.zoom_factor());
        self.sync_window_title(ctx, frame, buttons_height);
        if let Some(height) = buttons_height {
            crate::platform::align_window_buttons(frame, height);
        }
    }
}

/// Marks the first frames in the startup trace. eframe paints between one update and the next:
/// the second one starting means the first frame is on screen.
fn trace_first_frame() {
    if crate::startup_trace::seen("first frame laid out") {
        crate::startup_trace::mark_first("first frame painted");
    }
    crate::startup_trace::mark_first("first update");
}

/// We draw everything ourselves; never let egui give keyboard focus to a widget (otherwise
/// Tab/Space could "click" pane buttons).
fn release_widget_focus(ctx: &egui::Context) {
    ctx.memory_mut(|mem| {
        if let Some(id) = mem.focused() {
            mem.surrender_focus(id);
        }
    });
}

/// A key press, click, touch or typed text: the user is at the window.
fn is_user_input(e: &egui::Event) -> bool {
    use egui::Event;
    matches!(
        e,
        Event::Key { pressed: true, .. }
            | Event::PointerButton { pressed: true, .. }
            | Event::Touch { phase: egui::TouchPhase::Start, .. }
            | Event::Text(_)
            | Event::Paste(_)
    )
}
