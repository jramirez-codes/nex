//! The [`App`] struct (everything one window holds) and how a window starts out.

use std::collections::HashMap;

use crate::config::Config;
use crate::file_explorer;
use crate::pane::PaneId;
use crate::terminal::Terminal;

use crate::app::actions::Action;
use crate::app::input::keymap::{Binding, keybindings};
use crate::app::poll::Timers;
use crate::app::workspace::panes::{PaneRequest, Panes};
use crate::app::{animation, chrome, connect, input, launch, reload, restore, ssh, workspace};

/// One window: its panes and tabs, and everything that acts on them.
pub struct App {
    pub(in crate::app) cfg: Config,
    /// Every pane (terminal, file explorer, Changes, Agents), in one id space and split tree
    /// (see `workspace/panes/store.rs`).
    pub(in crate::app) panes: Panes,
    /// What panes asked for while painting, applied with the pending actions.
    pub(in crate::app) pane_requests: Vec<(PaneId, PaneRequest)>,
    /// The terminal tabs, the home tab (Files or Agents, saved in the session as `explorer`)
    /// and which one is shown (see `workspace/tabs/tab_set.rs`).
    pub(in crate::app) tabs: workspace::tabs::tab_set::TabSet,
    pub(in crate::app) next_id: PaneId,
    /// Per-pane font size overrides (zoom is per pane); panes not listed use the config size.
    pub(in crate::app) pane_fonts: HashMap<PaneId, f32>,
    pub(in crate::app) pending: Vec<Action>,
    /// Pointer, touch, zoom and search state (see `input/`).
    pub(in crate::app) input: input::InputState,
    /// The tab strip, keyboard button, toasts and window title (see `chrome/`).
    pub(in crate::app) chrome: chrome::Chrome,
    /// What the command line and connect screen hand to the first panes (see `launch.rs`).
    pub(in crate::app) launch: launch::LaunchState,
    /// When the background polls are next due (see `poll.rs`).
    pub(in crate::app) timers: Timers,
    /// Where this frame put things and what it measured them with (see `workspace/draw/`).
    pub(in crate::app) frame: workspace::draw::FrameLayout,
    /// Motion across panes and tabs (see `animation/`).
    pub(in crate::app) anim: animation::Animations,
    /// Every running agent, and who hears about it (see `workspace/agents/tracking.rs`).
    pub(in crate::app) agents: workspace::agents::tracking::AgentsState,
    /// Whether the OS was last asked to blur behind the window (`platform::set_backdrop`);
    /// `None` before the first frame.
    pub(in crate::app) backdrop_asked: Option<bool>,
    pub(in crate::app) hostname: String,
    pub(in crate::app) bindings: Vec<Binding>,
    /// The tabs shown before this one, for Back (see `workspace/tabs/history.rs`).
    pub(in crate::app) history: workspace::tabs::history::TabHistory,
    /// The system Back key goes back a tab (`platform::SYSTEM_BACK`; tests turn it on).
    pub(in crate::app) system_back: bool,
    /// The sticky (pinned) panes and their places, outermost first: each follows the user from
    /// tab to tab, a leaf in every tab's split tree, in the same place and at the same size in
    /// all of them. See `workspace/panes/sticky.rs`.
    pub(in crate::app) sticky: workspace::panes::pins::Pins,
    /// Drag and drop with other windows, where the platform needs nex to do it (Wayland).
    pub(in crate::app) dnd: Option<crate::platform::Dnd>,
    /// Uploads, the shared mic, watched agents and their dialogs (see `ssh/`).
    pub(in crate::app) ssh: ssh::SshState,
    /// The local agents' folders' project notes, for the Agents pane (see
    /// `workspace/panes/notes.rs`).
    pub(in crate::app) project_notes: crate::project_notes::Library,
    /// Notes being moved to another folder, and the dialog that asks where.
    pub(in crate::app) note_move: workspace::panes::note_move::NoteMoves,
    /// Restoring the last session and keeping the session file (see `restore/`).
    pub(in crate::app) session: restore::SessionState,
    /// The host every pane works on, where this window is a thin client (Android,
    /// `--remote`), and the connect screen shown until a pane is open (see `connect/`).
    pub(in crate::app) connect: connect::Connect,
    /// The folder on the host the next pane opened there starts in, when it isn't the
    /// focused pane's (a Files pane's "Open Terminal Here").
    pub(in crate::app) next_remote_cwd: Option<String>,
}

impl App {
    /// A window that has drawn nothing yet: its first panes open on the first frame, once its
    /// size is known (`App::open_first_panes`).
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
        reread_changed_folders(ctx);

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
            timers: Timers::new(ctx),
            frame: Default::default(),
            anim: Default::default(),
            agents: workspace::agents::tracking::AgentsState::new(ctx.clone()),
            backdrop_asked: None,
            hostname,
            bindings: keybindings(),
            history: Default::default(),
            system_back: crate::platform::SYSTEM_BACK,
            sticky: Default::default(),
            dnd: crate::platform::Dnd::new(cc),
            ssh: ssh::SshState::default(),
            project_notes: crate::project_notes::Library::new(),
            note_move: Default::default(),
            session: restore::SessionState::new(session, save_session, session_lock),
            connect: connect::Connect::new(remote_window, remote_arg.as_deref()),
            next_remote_cwd: None,
        }
    }
}

/// A watched folder changed (a file moved away by another window, `mv` in a terminal): the
/// explorers showing it re-read their listing on the next frame (every explorer, when the
/// watcher can't tell which folder it was).
fn reread_changed_folders(ctx: &egui::Context) {
    let repaint = ctx.clone();
    crate::platform::on_dir_change(move |dirs| {
        match dirs {
            Some(dirs) => file_explorer::files_changed_in(dirs),
            None => file_explorer::files_changed(),
        }
        repaint.request_repaint();
    });
}
