//! The application: window chrome (title bar + tabs), split panes, input handling.
//! Each concern lives in its own submodule; this file holds the state and the frame loop:
//! `input/` (keys, mouse, zoom), `chrome/` (title bar, sidebar, window), `workspace/` (tabs and
//! panes), `animation/` (motion and tab switches), `ssh/` (remote hosts). `actions` is what
//! the user can ask for, shared by input and chrome; `launch` is what the command line hands
//! the first panes. `App`'s state is grouped the same way (`InputState`, `Chrome`,
//! `LaunchState`, `Timers`, `FrameLayout`, `Animations`, `AgentsState`, `SshState`,
//! `SessionState`, `TabSet`).

mod actions;
mod animation;
mod chrome;
mod connect;
mod input;
mod launch;
mod links;
mod reload;
pub mod restore;
mod ssh;
#[cfg(test)]
mod tests;
pub(crate) mod workspace;

/// The press and hold timings, for the touch controls outside `app` (the file explorer, `ui::hold`).
pub(crate) use input::press;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, ViewportCommand};

use crate::agents;
use crate::config::{self, Config};
use crate::file_explorer;
use crate::git_diff;
use crate::jobs::Job;
use crate::pane::PaneId;
use crate::platform::ProcInfo;
use crate::terminal::Terminal;
use crate::ui::backdrop::Backdrop;
use crate::ui::theme::{Theme, white_alpha};
use crate::ui::toast;
use crate::ui::widgets::is_maximized;

use actions::Action;
use input::keymap::{Binding, keybindings};
use workspace::header::HeaderMetrics;
use workspace::panes::{Pane, PaneRequest, Panes};

const TITLEBAR_HEIGHT: f32 = 46.0;
const PANE_GAP: f32 = 8.0;
const WINDOW_RADIUS: u8 = 14;
const WINDOW_BORDER: Color32 = white_alpha(22);
/// How often process names, working directories and file listings are refreshed.
const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(750);
/// How often the terminals in tabs that aren't shown have their process info refreshed.
const HIDDEN_POLL_INTERVAL: Duration = Duration::from_secs(3);
/// Widest font atlas egui may make. Its default is the GPU's limit, 16384 px.
const MAX_ATLAS_SIDE: usize = 4096;
/// How long after startup or a font change freed memory is handed back to the OS.
const TRIM_HEAP_DELAY: Duration = Duration::from_millis(500);
/// A new shell opened in place of an ended last tab (`App::replace_ended_tab`) that ends
/// within this long isn't replaced again.
const REPLACE_WINDOW: Duration = Duration::from_secs(5);

pub struct App {
    cfg: Config,
    /// Every pane (terminal, file explorer, Changes, Agents), in one id space and split tree
    /// (see `workspace/panes.rs`).
    panes: Panes,
    /// What panes asked for while painting, applied with the pending actions.
    pane_requests: Vec<(PaneId, PaneRequest)>,
    /// The terminal tabs, the home tab (Files or Agents, saved in the session as `explorer`)
    /// and which one is shown (see `workspace/tab_set.rs`).
    tabs: workspace::tab_set::TabSet,
    next_id: PaneId,
    /// Per-pane font size overrides (zoom is per pane); panes not listed use the config size.
    pane_fonts: HashMap<PaneId, f32>,
    pending: Vec<Action>,
    /// Pointer, touch, zoom and search state (see `input/`).
    input: input::InputState,
    /// The tab strip, keyboard button, toasts and window title (see `chrome/`).
    chrome: chrome::Chrome,
    /// What the command line and connect screen hand to the first panes (see `launch.rs`).
    launch: launch::LaunchState,
    timers: Timers,
    /// Where this frame put things and what it measured them with (see `workspace/draw.rs`).
    frame: workspace::draw::FrameLayout,
    /// Motion across panes and tabs (see `animation/`).
    anim: animation::Animations,
    /// Every running agent, and who hears about it (see `workspace/agents/tracking.rs`).
    agents: workspace::agents::tracking::AgentsState,
    /// Whether the OS was last asked to blur behind the window (`platform::set_backdrop`);
    /// `None` before the first frame.
    backdrop_asked: Option<bool>,
    hostname: String,
    bindings: Vec<Binding>,
    /// The tabs shown before this one, for Back (see `workspace/history.rs`).
    history: workspace::history::TabHistory,
    /// The system Back key goes back a tab (`platform::SYSTEM_BACK`; tests turn it on).
    system_back: bool,
    /// The sticky (pinned) panes, in the order they were pinned: each follows the user from
    /// tab to tab, a leaf in every tab's split tree (each tab keeps its own place and size
    /// for it). See `workspace/sticky.rs`.
    sticky: Vec<PaneId>,
    /// Drag and drop with other windows, where the platform needs nex to do it (Wayland).
    dnd: Option<crate::platform::Dnd>,
    /// Uploads, the shared mic, watched agents and their dialogs (see `ssh/`).
    ssh: ssh::SshState,
    /// The local agents' folders' project notes, for the Agents pane (see
    /// `workspace/notes.rs`).
    project_notes: crate::project_notes::Library,
    /// Restoring the last session and keeping the session file (see `restore.rs`).
    session: restore::SessionState,
    /// The host every pane works on, where this window is a thin client (Android,
    /// `--remote`), and the connect screen shown until a pane is open (see `connect.rs`).
    connect: connect::Connect,
    /// The folder on the host the next pane opened there starts in, when it isn't the
    /// focused pane's (a Files pane's "Open Terminal Here").
    next_remote_cwd: Option<String>,
}

/// When the frame loop's periodic work is next due.
struct Timers {
    /// When process names, working directories and file listings were last refreshed.
    last_proc_poll: Instant,
    /// Whether the window keeps asking to repaint for the next poll. Activity arms it; a poll
    /// that found nothing to follow disarms it, and the window then sleeps until something
    /// happens (see [`stays_armed`]).
    poll_armed: bool,
    /// This frame saw input, PTY output or a request: it arms the poll if it falls between
    /// two (set by `update` before `poll_background`).
    frame_active: bool,
    /// Set by the `nex-config-watch` thread when the config file changed: the next frame
    /// polls at once, so the reload doesn't wait for input.
    config_changed: Arc<AtomicBool>,
    /// When the terminals in tabs that aren't shown were last refreshed.
    hidden_polled: Instant,
    /// The process poll's read of the terminals' shells (pane, shell pid, the terminal's
    /// process stamp when the read started, what it runs), on its own thread: `/proc` is
    /// never read on the UI thread. A result for a pid that is no longer the pane's, or
    /// older than a refresh applied since it started, is dropped.
    proc_reads: Job<Vec<(PaneId, u32, u64, ProcInfo)>>,
    /// When to hand memory freed during startup (font loading) back to the OS; `None` once done.
    trim_heap_at: Option<Instant>,
    /// Modification time of the config file when it was last read; a change triggers a reload.
    config_mtime: Option<SystemTime>,
    /// The config's warnings are still to be shown: on the first frame, so the toast's clock
    /// starts once the window is up, not during a slow start.
    config_warnings_due: bool,
}

/// Wake the window when the config file changes while nothing else is happening: an idle
/// window asks for no repaints, and the frame is what notices the new modification time and
/// reloads. A detached thread that does nothing else; it holds only the context.
/// `changed` is set before the wake, so the frame it brings runs the poll at once (see
/// `App::update`) rather than taking it for a frame with nothing to do.
fn watch_config(ctx: egui::Context, mut seen: Option<SystemTime>, changed: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new().name("nex-config-watch".into()).spawn(move || {
        loop {
            std::thread::sleep(PROCESS_POLL_INTERVAL);
            let now = config::modified();
            if now != seen {
                seen = now;
                changed.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        }
    });
}

/// What the frame loop does about the process poll, `since` the last one: how long until it
/// is due, or `None` when it is due now.
fn poll_wait(since: Duration) -> Option<Duration> {
    (since <= PROCESS_POLL_INTERVAL).then(|| PROCESS_POLL_INTERVAL.saturating_sub(since))
}

/// A shell for the process poll to read: its pane, pid, the terminal's process stamp, and what
/// the terminal last found (to tell whether the read changes anything).
type Shell = (PaneId, u32, u64, ProcInfo);

/// Read what each shell runs (`platform::proc_info`), on the thread of the process poll.
/// `changed` is set when a read differs from what its terminal shows, before the job wakes the
/// window ([`WakeIfChanged`]).
fn read_processes(shells: Vec<Shell>, changed: &AtomicBool) -> Vec<(PaneId, u32, u64, ProcInfo)> {
    #[cfg(test)]
    PROC_READS_HERE.with(|n| n.set(n.get() + 1));
    shells
        .into_iter()
        .map(|(id, pid, stamp, seen)| {
            let read = crate::platform::proc_info(pid);
            if crate::terminal::process_info_differs(&seen, &read) {
                changed.store(true, Ordering::Relaxed);
            }
            (id, pid, stamp, read)
        })
        .collect()
}

/// Wakes the window for a process read only when it found something new: a read that changes
/// nothing waits for the next frame, so a poll on an idle window costs no frame of its own.
struct WakeIfChanged {
    ctx: egui::Context,
    changed: Arc<AtomicBool>,
}

impl crate::jobs::Wake for WakeIfChanged {
    fn wake(&self) {
        if self.changed.load(Ordering::Relaxed) {
            self.ctx.request_repaint();
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread read process info: the UI thread must stay at 0.
    static PROC_READS_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether the window's clear color changes from `old` to `new` (see `clear_color`).
fn clear_color_changed(old: Backdrop, new: Backdrop) -> bool {
    old.translucent != new.translucent
}

/// Whether the window keeps polling after a poll: it found a change (a config reload, or a
/// process read applied in the same frame that changed something), a Files or Changes pane
/// is on screen (they refresh on their own intervals), a terminal runs an agent (agents change
/// state without nex's input) or terminals were skipped: hidden ones (they are polled within
/// [`HIDDEN_POLL_INTERVAL`]), or all of them while the last read was still out.
fn stays_armed(changed: bool, listing_shown: bool, agent_pane: bool, skipped: bool) -> bool {
    changed || listing_shown || agent_pane || skipped
}

/// For a frame between polls: whether the poll is armed after it (`active` frames, ones that
/// saw input, output or a change, arm it) and the repaint to ask for, `left` before the poll.
fn between_polls(armed: bool, active: bool, left: Duration) -> (bool, Option<Duration>) {
    let armed = armed || active;
    (armed, armed.then_some(left))
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: Config,
        args: crate::cli::Args,
        early_terminal: Option<Terminal>,
        session: Option<crate::session::Session>,
        session_lock: Option<crate::session::Lock>,
    ) -> Self {
        crate::startup_trace::mark("App::new start");
        let ctx = &cc.egui_ctx;
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.set_visuals(egui::Visuals::dark());
        // Liquid Glass needs eframe's GL context; iOS draws with wgpu, so it gets the fallback.
        egui_glass::install(ctx, crate::platform::gl_context(cc));
        crate::startup_trace::mark("glass installed");
        reload::apply_to_ctx(ctx, &cfg, None);
        crate::startup_trace::mark("fonts installed");
        // A watched folder changed (a file moved away by another window, `mv` in a terminal):
        // the explorers showing it re-read their listing on the next frame (every explorer,
        // when the watcher can't tell which folder it was).
        let repaint = ctx.clone();
        crate::platform::on_dir_change(move |dirs| {
            match dirs {
                Some(dirs) => file_explorer::files_changed_in(dirs),
                None => file_explorer::files_changed(),
            }
            repaint.request_repaint();
        });

        let config_changed = Arc::new(AtomicBool::new(false));
        watch_config(ctx.clone(), config::modified(), config_changed.clone());

        let hostname = crate::platform::hostname();

        // Read before the literal moves `args.command` out.
        let save_session = args.restores_session() && session_lock.is_some();
        let remote_window = !crate::platform::LOCAL_SHELLS || args.remote.is_some();
        let remote_arg = args.remote.clone();
        let launch = launch::LaunchState::new(args, early_terminal);
        Self {
            cfg,
            panes: Panes::default(),
            pane_requests: Vec::new(),
            tabs: Default::default(),
            next_id: 1,
            pane_fonts: HashMap::new(),
            pending: Vec::new(),
            input: input::InputState::default(),
            chrome: chrome::Chrome::default(),
            launch,
            timers: Timers {
                last_proc_poll: Instant::now(),
                poll_armed: true,
                frame_active: false,
                config_changed,
                hidden_polled: Instant::now(),
                proc_reads: Job::new(),
                trim_heap_at: Some(Instant::now() + TRIM_HEAP_DELAY),
                config_mtime: config::modified(),
                config_warnings_due: true,
            },
            frame: Default::default(),
            anim: Default::default(),
            agents: workspace::agents::tracking::AgentsState::new(ctx.clone()),
            backdrop_asked: None,
            hostname,
            bindings: keybindings(),
            history: Default::default(),
            system_back: crate::platform::SYSTEM_BACK,
            sticky: Vec::new(),
            dnd: crate::platform::Dnd::new(cc),
            ssh: ssh::SshState::default(),
            project_notes: crate::project_notes::Library::new(),
            session: restore::SessionState::new(session, save_session, session_lock),
            connect: connect::Connect::new(remote_window, remote_arg.as_deref()),
            next_remote_cwd: None,
        }
    }
}

impl eframe::App for App {
    // The one sanctioned OS check outside platform/: eframe's `on_exit` has a different signature per renderer.
    /// Stop sharing the microphone, so hosts get their own `~/.asoundrc` back. Save the
    /// session, then close the note panes and wait for their last writes.
    #[cfg(not(target_os = "ios"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_mics();
        self.save_session_on_exit();
        self.finish_notes_on_exit();
    }

    /// The same on iOS, where eframe draws with wgpu (no glow context to pass).
    #[cfg(target_os = "ios")]
    fn on_exit(&mut self) {
        self.stop_mics();
        self.save_session_on_exit();
        self.finish_notes_on_exit();
    }

    /// Files dragged in from another window, reported as winit does on X11, and the system
    /// Back key (see `workspace/history.rs`).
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
        if self.connect.active && self.tabs.is_empty() {
            connect::take_typed(&mut raw_input.events);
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
        // eframe paints between one update and the next: the second one starting means the
        // first frame is on screen.
        if crate::startup_trace::seen("first frame laid out") {
            crate::startup_trace::mark_first("first frame painted");
        }
        crate::startup_trace::mark_first("first update");
        self.update_backdrop(ctx, frame);
        if std::mem::take(&mut self.timers.config_warnings_due) {
            self.show_config_warnings(ctx);
        }
        self.update_metrics(ctx);
        self.update_content_area(ctx);
        if !self.launch.started && !self.connect.active {
            // The first shell is spawned on the first frame, once the window size is known.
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

        let had_input = ctx.input(|i| !i.events.is_empty());
        let had_requests = !self.pending.is_empty() || !self.pane_requests.is_empty();
        let layout_before = self.layout_fingerprint();
        let output_before = self.output_generation();
        if ctx.input(|i| i.events.iter().any(is_user_input)) {
            self.session.last_user_input = Some(Instant::now());
            self.session.session_suspended = false;
        }
        self.poll_ptys(ctx);
        self.poll_uploads(ctx);
        self.poll_mics(ctx);
        self.ssh.remote_hosts.set_ctx(ctx);
        self.poll_agent_jobs(ctx);
        if let Some(n) = self.chrome.notice.take() {
            self.toast(ctx, n);
        }
        if self.close_if_empty(ctx) {
            return;
        }
        let active = had_input || had_requests || self.output_generation() != output_before;
        self.timers.frame_active = active;
        if self.timers.config_changed.swap(false, Ordering::Relaxed) {
            // The config file changed: poll now, which notices it and reloads.
            self.timers.last_proc_poll = Instant::now().checked_sub(PROCESS_POLL_INTERVAL * 2).unwrap_or(self.timers.last_proc_poll);
        }
        if let Some(after) = self.poll_background(ctx) {
            ctx.request_repaint_after(after);
        }
        self.poll_project_notes(ctx);
        self.trim_heap_when_due();

        // We draw everything ourselves; never let egui give keyboard focus to a widget
        // (otherwise Tab/Space could "click" pane buttons).
        ctx.memory_mut(|mem| {
            if let Some(id) = mem.focused() {
                mem.surrender_focus(id);
            }
        });

        self.handle_keyboard(ctx);
        self.drain_pending(ctx);
        self.follow_focus();
        if self.close_if_empty(ctx) {
            return;
        }
        self.remember_terminal_focus();
        if had_input || had_requests || self.layout_fingerprint() != layout_before {
            self.mark_session_dirty();
        }

        // Whatever this frame showed is complete before it is drawn.
        self.open_shown_pending_panes(ctx);
        self.clear_seen_attention(ctx);
        self.frame.glyphs.begin_frame(ctx);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.draw_window(ui));
        crate::startup_trace::mark_first("first frame laid out");
        self.frame.glyphs.end_frame(ctx);
        self.paint_handoff(ctx);

        self.handle_pinch(ctx);
        self.keyboard_button(ctx);
        self.handle_tab_swipe(ctx);
        self.handle_mouse(ctx);
        if self.chrome.soft_keyboard {
            self.ask_for_keyboard(ctx);
        }
        crate::platform::mirror_copies(ctx);
        crate::platform::sync_soft_keyboard(ctx);
        if !self.pending.is_empty() {
            self.drain_pending(ctx);
            ctx.request_repaint();
        }
        self.note_place();
        if self.layout_fingerprint() != layout_before {
            self.mark_session_dirty();
        }
        let buttons_height =
            (self.cfg.window_decorations && crate::platform::WINDOW.overlays_titlebar()).then(|| TITLEBAR_HEIGHT * ctx.zoom_factor());
        self.sync_window_title(ctx, frame, buttons_height);
        if let Some(height) = buttons_height {
            crate::platform::align_window_buttons(frame, height);
        }
    }
}

impl App {
    /// Asks the OS to blur behind the window when the wallpaper starts or stops showing
    /// (first frame, `background-style` reloaded), and keeps this frame's [`Backdrop`] for
    /// whatever paints a background. Whether the OS blurs can change while nex runs (Android's
    /// battery saver), so it is read every frame, and a change repaints.
    fn update_backdrop(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let want = Backdrop::new(&self.cfg, &crate::platform::WINDOW, false).wallpaper;
        if self.backdrop_asked != Some(want) {
            crate::platform::set_backdrop(ctx, frame, want);
            self.backdrop_asked = Some(want);
        }
        let backdrop = Backdrop::new(&self.cfg, &crate::platform::WINDOW, crate::platform::backdrop_blurred(ctx));
        let old = Backdrop::get(ctx);
        if old != backdrop {
            ctx.request_repaint();
        }
        if clear_color_changed(old, backdrop) {
            // The clear color is behind every glass and egui's shapes don't show it, so
            // glass's cached backdrop would be stale.
            egui_glass::invalidate(ctx);
        }
        backdrop.set(ctx);
    }
}

impl App {
    /// Draw the connect screen; once connected, open a tab for each shell this device left on
    /// the host, or one new shell.
    fn connect_screen(&mut self, ctx: &egui::Context) {
        if let Some(shells) = self.connect.poll() {
            let tabs = shells.len().max(1);
            self.launch.adopt = shells;
            // Oldest first, as they were opened.
            self.launch.adopt.reverse();
            for _ in 0..tabs {
                self.new_tab(ctx, None, None);
            }
            if crate::ui::glide::animations(ctx)
                && let Some(drawn) = self.connect.last_card()
            {
                let start = ctx.input(|i| i.time);
                let drawn = drawn.clone();
                self.anim.handoff = Some(animation::handoff::Handoff { start, drawn, sidebar: self.cfg.sidebar(), painted: 0 });
            }
            if !self.tabs.is_empty() {
                self.show_tab(0);
                ctx.request_repaint();
                return;
            }
        }
        let theme = Theme::from_config(&self.cfg);
        self.connect.show(ctx, &theme, &self.cfg);
        // The workspace isn't drawn yet, so its toasts (the config's warnings at launch) show here.
        self.paint_toast(ctx, ctx.content_rect(), &theme);
        crate::platform::mirror_copies(ctx);
        crate::platform::sync_soft_keyboard(ctx);
    }

    /// Keep the on-screen keyboard up while a terminal (or an Agents pane, once the keyboard
    /// button brought it up there) has focus: egui shows it for as long as a frame says where
    /// text goes (here, the pane's last line).
    fn ask_for_keyboard(&self, ctx: &egui::Context) {
        let Some(target) = self.keyboard_target(ctx) else { return };
        // Put away with the keyboard button: it stays down until the button brings it back.
        if self.chrome.keyboard_button.down(target) {
            return;
        }
        let Some(id) = self.focused_pane() else { return };
        // A note pane isn't a terminal (the mouse reads `term_rects` as terminals): its card is
        // where its text goes.
        let note = self.pane_kind(id) == Some(crate::pane::PaneKind::Note);
        let rects = match target {
            chrome::keyboard_button::Target::Terminal if note => &self.frame.card_rects,
            chrome::keyboard_button::Target::Terminal => &self.frame.term_rects,
            chrome::keyboard_button::Target::Agents => &self.frame.card_rects,
            chrome::keyboard_button::Target::Reading => return,
        };
        let Some(&(_, rect)) = rects.iter().find(|(p, _)| *p == id) else { return };
        let cursor_rect = Rect::from_min_size(rect.left_bottom() - Vec2::new(0.0, 2.0), Vec2::new(1.0, 2.0));
        ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect, cursor_rect }));
    }

    /// The area below the title bar (or right of the sidebar) where panes go.
    fn update_content_area(&mut self, ctx: &egui::Context) {
        let full = ctx.content_rect();
        let min = if self.cfg.sidebar() {
            Pos2::new(full.left() + chrome::sidebar::SIDEBAR_WIDTH, full.top() + PANE_GAP)
        } else {
            Pos2::new(full.left() + PANE_GAP, full.top() + TITLEBAR_HEIGHT)
        };
        self.frame.content_area = Rect::from_min_max(min, Pos2::new(full.right() - PANE_GAP, full.bottom() - PANE_GAP));
    }

    /// Height of a pane's header (taller with the sidebar tab bar).
    fn header_height(&self) -> f32 {
        HeaderMetrics::for_config(&self.cfg).height
    }

    /// Read PTY events; panes whose shell exited are closed (like Ghostty).
    fn poll_ptys(&mut self, ctx: &egui::Context) {
        let mut exited = Vec::new();
        let mut alerted = false;
        for (id, t) in self.panes.terminals_mut() {
            let had = t.attention;
            t.process_events(ctx, &self.cfg);
            alerted |= t.attention && !had;
            if t.exited {
                exited.push(id);
            }
            if t.has_pending_command() {
                // Hidden panes may not repaint on output: keep checking until it's typed.
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // A program wants input while nex is in the background: flag it in the dock/taskbar.
        if alerted && !ctx.input(|i| i.focused) {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        for id in &exited {
            if self.exit_by_user(*id) {
                self.session.closed_by_user = true;
            } else {
                self.session.closed_by_user = false;
                self.session.session_suspended = true;
            }
        }
        for id in exited {
            self.close_pane(ctx, id);
        }
    }

    /// Looking at a pane (the shown tab's focused pane, window focused) answers its bell, and
    /// an agent on it that was done or needed you. Run after this frame's tab switches and
    /// before drawing, so the shown tab never flashes a dot.
    fn clear_seen_attention(&mut self, ctx: &egui::Context) {
        let window_focused = ctx.input(|i| i.focused);
        let seen = window_focused.then(|| self.cur_tab().map(|t| t.focused)).flatten();
        if let Some(t) = seen.and_then(|id| self.panes.terminal_mut(id)) {
            t.attention = false;
        }
        self.agents.tracker.mark_seen(seen, std::time::Instant::now());
        // An agent finished or wants input while nex is in the background: flag it in the
        // dock/taskbar, as a bell does.
        if self.agents.tracker.take_alerted() && !window_focused {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        self.send_agent_notifications(window_focused, seen);
    }

    /// With `system-notifications` on, a system notification for each agent that started
    /// needing you and each pipeline run that finished, unless it's on screen. Off, the
    /// notifier starts over, so turning it on doesn't send what was already so.
    fn send_agent_notifications(&mut self, focused: bool, pane: Option<PaneId>) {
        if !self.cfg.system_notifications {
            self.agents.notifier = agents::notify::Notifier::default();
            return;
        }
        // What's so the first time it sees the list isn't news: wait until the agents' files
        // have been read, or an agent already asking you something would read as idle first
        // and then seem to start asking.
        if !self.agents.notifier.started() && !self.agents.local_reads.caught_up() {
            return;
        }
        let looking = agents::notify::Looking { focused, agents_tab: self.tabs.home_shown() && !self.home_is_files(), pane };
        let list = self.agents.tracker.agents();
        for note in self.agents.notifier.update(list, list.generation(), looking) {
            crate::platform::notify(&note.title, &note.body);
        }
    }

    /// Close the window once no tabs are left. With only the Files tab left (or an Agents tab
    /// with a terminal or explorer split into it), show it. Returns `true` if the window is
    /// closing.
    fn close_if_empty(&mut self, ctx: &egui::Context) -> bool {
        if self.tabs.is_empty() {
            // A home tab still being restored keeps the window if its panes would.
            self.open_home_pending_panes(ctx);
        }
        if self.tabs.is_empty() && !self.home_keeps_window() {
            if self.replace_ended_tab(ctx) {
                return false;
            }
            if self.forgets_session_when_empty() {
                self.forget_session();
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return true;
        }
        self.session.had_tabs = true;
        false
    }

    /// A thin client (Android, `--remote`) whose last tab ended on the host without the user
    /// closing it: its agent was stopped from another connection while the phone slept, or
    /// its shell was killed. Rather than close the window (which an Android app can't open
    /// again without being restarted), open a new shell on the host in its place. Should that
    /// one end right away too, go back to the connect screen instead of trying again and
    /// again. Returns `true` if the window stays open.
    fn replace_ended_tab(&mut self, ctx: &egui::Context) -> bool {
        let Some(host) = self.connect.host.clone().filter(|_| self.connect.active && !self.session.closed_by_user) else { return false };
        let now = Instant::now();
        let again = self.connect.replaced_at.is_some_and(|at| now.duration_since(at) < REPLACE_WINDOW);
        self.connect.replaced_at = Some(now);
        if !again {
            self.new_tab(ctx, None, None);
        }
        if self.tabs.is_empty() {
            self.connect.say(format!("The shell on {} ended right away. Connect to try again.", host.server.host));
        }
        true
    }

    /// Once startup (or a font change) is over, give the memory it freed back to the OS: on a
    /// thread that waits until `trim_heap_at` (the trim is safe from any thread), so an idle
    /// window isn't woken for it.
    fn trim_heap_when_due(&mut self) {
        let Some(at) = self.timers.trim_heap_at.take() else { return };
        let trim = move || {
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            crate::platform::trim_heap();
        };
        if std::thread::Builder::new().name("nex-trim-heap".into()).spawn(trim).is_err() {
            crate::platform::trim_heap();
        }
    }

    /// What `mark_session_dirty` watches for a pane or tab coming or going, or another tab
    /// showing: cheap to build every frame.
    fn layout_fingerprint(&self) -> (usize, bool, PaneId, usize, Option<workspace::tab_set::Shown>) {
        let panes = self.tabs.all().map(|t| t.root.len()).sum();
        (self.tabs.len(), self.tabs.home().is_some(), self.next_id, panes, self.tabs.shown())
    }

    /// Total PTY wakeups seen by every terminal: changes when output arrived.
    fn output_generation(&self) -> u64 {
        self.panes.terminals().map(|(_, t)| t.generation).sum()
    }

    /// Every so often: refresh process names / cwds, re-read stale file listings, and reload
    /// the config if its file changed. Agents on ssh hosts are caught up with as soon as their
    /// watch hears something: that wakes the window, and waiting for the next poll would add
    /// up to a second; the same goes for the local agents' files once their job answers.
    ///
    /// The window repaints for the poll only while it is armed: activity (`active`: input,
    /// PTY output, a request) arms it, and a poll that changed nothing, with no Files or
    /// Changes pane shown and no agent pane, disarms it, so an idle window does no work (see
    /// [`stays_armed`]). Terminals in the shown tab are refreshed every poll, the others once
    /// per [`HIDDEN_POLL_INTERVAL`]. Whatever changed marks the session dirty for the autosave.
    ///
    /// Returns when the window should repaint for the next poll, `None` to sleep until
    /// something happens.
    fn poll_background(&mut self, ctx: &egui::Context) -> Option<Duration> {
        // A process read that came in and changed something: it keeps the poll armed, also
        // through a poll that comes due in this same frame.
        let mut read_changed = false;
        if let Some(read) = self.timers.proc_reads.poll() {
            let mut any = false;
            for (id, pid, stamp, info) in read {
                let Some(t) = self.panes.terminal_mut(id) else { continue };
                if t.pid() != Some(pid) || t.process_stamp() != stamp {
                    continue;
                }
                let state = |t: &Terminal| (t.title().to_string(), t.process.clone(), t.cwd.clone(), t.running_command(|_, _| None));
                let before = state(t);
                t.apply_process_info(info);
                any |= before != state(t);
            }
            if any {
                self.mark_session_dirty();
                self.timers.poll_armed = true;
                ctx.request_repaint();
            }
            read_changed = any;
        }
        let active = std::mem::take(&mut self.timers.frame_active);
        if let Some(left) = poll_wait(self.timers.last_proc_poll.elapsed()) {
            let answered = self.agents.local_reads.take_answer();
            if self.ssh.remote_hosts.take_heard() {
                self.track_agents();
            } else if answered {
                self.retrack_agents();
            }
            let (armed, repaint) = between_polls(self.timers.poll_armed, active, left);
            self.timers.poll_armed = armed;
            return repaint;
        }
        self.ssh.remote_hosts.take_heard();
        self.timers.last_proc_poll = Instant::now();
        let mut changed = read_changed;
        let mtime = config::modified();
        if mtime != self.timers.config_mtime {
            self.pending.push(Action::ReloadConfig);
            changed = true;
        }
        let shown = self.cur_tab().map(|t| t.root.panes()).unwrap_or_default();
        let hidden_due = self.timers.hidden_polled.elapsed() >= HIDDEN_POLL_INTERVAL;
        let mut hidden_skipped = false;
        let mut shells = Vec::new();
        for (id, t) in self.panes.terminals_mut() {
            if !hidden_due && !shown.contains(&id) {
                hidden_skipped = true;
                continue;
            }
            if let Some(pid) = t.pid() {
                shells.push((id, pid, t.process_stamp(), t.process_info()));
            }
        }
        // A read still running is not started again: the next poll will, so the poll stays
        // armed, and hidden tabs still count as due until a read of theirs starts.
        let read_waits = !shells.is_empty() && self.timers.proc_reads.running();
        if !shells.is_empty() && !read_waits {
            let changed = Arc::new(AtomicBool::new(false));
            let wake = WakeIfChanged { ctx: ctx.clone(), changed: changed.clone() };
            self.timers.proc_reads.start("nex-proc-poll", wake, move || read_processes(shells, &changed));
        }
        if hidden_due && !read_waits {
            self.timers.hidden_polled = Instant::now();
        }
        // Only Files and Changes panes on screen keep asking.
        let mut listing_shown = false;
        for id in shown {
            listing_shown |= self.panes.get_mut(id).is_some_and(Pane::refresh_if_stale);
        }
        self.track_agents();
        self.watch_project_notes(ctx);
        let ids: Vec<PaneId> = self.panes.terminals().map(|(id, _)| id).collect();
        let agent_pane = ids.into_iter().any(|id| self.is_agent_pane(id));
        // An agent's resume id can change (a new conversation) with nothing else changing:
        // while one runs, every poll's autosave looks (the reads happen on its thread).
        if changed || agent_pane {
            self.mark_session_dirty();
        }
        self.autosave_session();
        // A change the autosave couldn't take yet (one was still being written) waits for the
        // next poll.
        let unsaved = self.session.dirty && self.keeps_session();
        self.timers.poll_armed = stays_armed(changed || unsaved, listing_shown, agent_pane, hidden_skipped || read_waits);
        self.timers.poll_armed.then_some(PROCESS_POLL_INTERVAL)
    }

    fn drain_pending(&mut self, ctx: &egui::Context) {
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
                PaneRequest::Agents(agents::Request::Dismiss(target)) => self.dismiss_agent(target),
                PaneRequest::Agents(agents::Request::OpenNote { folder, file }) => self.open_note(ctx, pane, folder, file),
                PaneRequest::Agents(agents::Request::NewNote { folder }) => self.new_note(ctx, pane, folder),
                PaneRequest::Agents(agents::Request::DeleteNote { folder, file, title, identity }) => {
                    self.confirm_delete_note(folder, file, title, identity)
                }
            }
        }
    }

    /// Window background, title bar, panes, and anything dragged over them.
    fn draw_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let theme = Theme::from_config(&self.cfg);
        let full = ui.max_rect();
        // A phone's window is the screen: no rounded edge or border, which would draw a line
        // where nex's area meets the status and navigation bars.
        let edgeless = is_maximized(&ctx) || self.cfg.window_decorations || crate::platform::WINDOW.fills_screen();
        let radius = if edgeless { 0 } else { WINDOW_RADIUS };
        // Over the wallpaper, a fill that is invisible but keeps the window's clicks (see
        // `WALLPAPER_FILL`).
        ui.painter().rect_filled(full, radius, theme.window_fill(Backdrop::get(&ctx)));
        if radius > 0 {
            ui.painter().rect_stroke(full, radius, Stroke::new(1.0_f32, WINDOW_BORDER), StrokeKind::Inside);
        }

        if self.cfg.sidebar() {
            let sidebar = Rect::from_min_size(full.min, Vec2::new(chrome::sidebar::SIDEBAR_WIDTH, full.height()));
            self.sidebar(ui, sidebar, &theme);
        } else {
            let titlebar = Rect::from_min_size(full.min, Vec2::new(full.width(), TITLEBAR_HEIGHT));
            self.titlebar(ui, titlebar, &theme);
        }
        let area = self.frame.content_area;
        self.panes_area(ui, area, &theme);
        self.file_drops(&ctx, &theme);
        file_explorer::paint_drag_ghost(&ctx, &theme);
        self.window_resize_edges(&ctx, full);
        self.sharing_dialog(&ctx, &theme);
        self.agent_dialog(&ctx, &theme);
        self.paint_toast(&ctx, area, &theme);
    }

    /// The toast, if one is up, near the bottom of `area`; dropped once it has expired.
    fn paint_toast(&mut self, ctx: &egui::Context, area: Rect, theme: &Theme) {
        if self.chrome.toast.as_ref().is_some_and(|t| !t.paint(ctx, area, theme)) {
            self.chrome.toast = None;
        }
    }

    /// Confirm a terminal copy or paste with a toast (unless turned off in the config).
    fn clipboard_toast(&mut self, ctx: &egui::Context, verb: &str, text: &str) {
        if self.cfg.clipboard_toasts && !text.is_empty() {
            self.toast(ctx, toast::describe(verb, text));
        }
    }

    /// The window title follows the focused pane.
    /// `buttons_height` is where the OS's own window buttons sit, when it draws them over
    /// nex's title bar (see `platform::set_window_title`).
    fn sync_window_title(&mut self, ctx: &egui::Context, frame: &eframe::Frame, buttons_height: Option<f32>) {
        let Some(title) = self.focused_pane().map(|id| self.pane_label(id).0).filter(|t| !t.is_empty()) else { return };
        if title != self.chrome.window_title {
            crate::platform::set_window_title(ctx, frame, &format!("{title} — nex"), buttons_height);
            self.chrome.window_title = title.into_owned();
        }
    }
}

/// Height of a pane's header (taller with the sidebar tab bar), shared with the connect
/// screen's card.
pub(in crate::app) fn header_height(sidebar: bool) -> f32 {
    HeaderMetrics::new(sidebar).height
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

#[cfg(test)]
mod poll_tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// A read that finds what the terminal already shows wakes nothing (an idle window's poll
    /// costs no frame); one that finds something new wakes the window.
    #[test]
    fn a_process_read_wakes_the_window_only_for_a_change() {
        use crate::jobs::Wake;
        let me = std::process::id();
        let seen = crate::platform::proc_info(me);
        let changed = Arc::new(AtomicBool::new(false));
        read_processes(vec![(1, me, 0, seen)], &changed);
        assert!(!changed.load(Ordering::Relaxed), "the same answer counted as a change");
        read_processes(vec![(1, me, 0, ProcInfo::default())], &changed);
        assert!(changed.load(Ordering::Relaxed), "a new answer didn't count");

        let ctx = egui::Context::default();
        // A new context asks for a few passes of its own first.
        for _ in 0..5 {
            if !ctx.has_requested_repaint() && ctx.cumulative_pass_nr() > 0 {
                break;
            }
            let _ = ctx.run(egui::RawInput::default(), |_| {});
        }
        assert!(!ctx.has_requested_repaint(), "the context never settled");
        let quiet = Arc::new(AtomicBool::new(false));
        WakeIfChanged { ctx: ctx.clone(), changed: quiet }.wake();
        assert!(!ctx.has_requested_repaint(), "an unchanged read asked for a frame");
        WakeIfChanged { ctx: ctx.clone(), changed }.wake();
        assert!(ctx.has_requested_repaint());
    }

    #[test]
    fn the_poll_is_due_after_the_interval() {
        assert_eq!(poll_wait(MS(0)), Some(PROCESS_POLL_INTERVAL));
        assert_eq!(poll_wait(MS(250)), Some(MS(500)));
        assert_eq!(poll_wait(PROCESS_POLL_INTERVAL), Some(Duration::ZERO));
        assert_eq!(poll_wait(MS(751)), None);
    }

    #[test]
    fn the_poll_stays_armed_only_while_there_is_something_to_follow() {
        assert!(!stays_armed(false, false, false, false));
        assert!(stays_armed(true, false, false, false));
        assert!(stays_armed(false, true, false, false));
        assert!(stays_armed(false, false, true, false));
        assert!(stays_armed(false, false, false, true));
    }

    #[test]
    fn only_activity_arms_an_idle_window_between_polls() {
        assert_eq!(between_polls(false, false, MS(300)), (false, None));
        assert_eq!(between_polls(false, true, MS(300)), (true, Some(MS(300))));
        assert_eq!(between_polls(true, false, MS(300)), (true, Some(MS(300))));
    }
}
