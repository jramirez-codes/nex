//! Connecting to the host every pane works on, where nex is a thin client: the Android app
//! (no local shells) and `nex --remote`. Until a host is connected, this screen fills the
//! window and asks where to connect. Then:
//!
//! 1. With a valid device key for that host, it logs in at once, so a returning user
//!    doesn't see the form at all (it is filled from `remote.json`).
//! 2. A host nex hasn't seen shows its key's fingerprint and waits for the user to trust it.
//! 3. Without a key (first time, or it expired) it asks for the password once, puts a new
//!    key on the host and logs in with that (see `remote/ssh/device.rs`).
//!
//! Logging in runs on a thread; the screen polls it each frame. Once connected, the window
//! opens a tab for each shell this device left open on the host, or a new shell.
//!
//! The screen is one card drawn as a focused terminal pane (the pane's card and header, from
//! `workspace/draw.rs`), with the desktop alert's buttons and recessed panels in it. It is the
//! same egui on every phone: it places the card in `content_rect` (the safe area) and asks
//! `crate::platform` only for the soft keyboard and the clipboard. The card's header shows
//! the nex dog, which wakes up when the screen first shows; once connected, the card and the
//! dog hand over to the panes (`animation/handoff.rs`).
//!
//! `model` is logging in, without drawing: where in connecting the screen is, what's typed
//! turned into a server, the thread and picking up its result. `view` draws the card and acts
//! on what was tapped. `keys` turns what the on-screen keyboard typed into events for the
//! fields. Here: the screen's state and what the app calls.

mod keys;
mod model;
mod view;

use std::sync::Arc;

use egui::Rect;
use egui::epaint::ClippedShape;

use crate::app::connect::model::{Connected, Step, parse_destination};
use crate::app::connect::view::Field;
use crate::config::Config;
use crate::jobs::Job;
use crate::remote::ssh::device;
use crate::remote::ssh::host::{LoginError, RemoteHost};
use crate::ui::theme::Theme;

pub(super) use keys::take_typed;

pub(in crate::app) struct Connect {
    /// This window works on a host rather than here (Android, `--remote`).
    pub active: bool,
    host_field: String,
    port: String,
    user: String,
    /// Only asked for when there is no usable key; cleared once the login is over.
    password: String,
    needs_password: bool,
    /// The fingerprint the user trusted for this host, kept for the rest of the login.
    trusted: Option<String>,
    step: Step,
    /// A line under the fields, and whether it's an error (else it's a hint).
    message: Option<(String, bool)>,
    /// The field whose Paste callout is open (see `field_row`).
    paste_menu: Option<Field>,
    job: Job<Result<Connected, LoginError>>,
    /// Connect on the first frame, without waiting for the button (the form came filled in).
    auto: bool,
    /// The host the panes are on, once connected.
    pub host: Option<Arc<RemoteHost>>,
    /// When the screen first showed: the header dog's intro plays from then.
    shown_at: Option<f64>,
    /// The card as drawn on the last frame (where the handoff starts).
    drawn: Option<DrawnCard>,
    /// When the window last opened a new shell in place of a last tab that ended on the host
    /// on its own (see `App::replace_ended_tab`).
    pub(in crate::app) replaced_at: Option<std::time::Instant>,
}

/// The connect card as a frame drew it: where the handoff to the workspace starts from.
#[derive(Clone)]
pub(in crate::app) struct DrawnCard {
    pub card: Rect,
    /// The header dog.
    pub dog: Rect,
    pub title: &'static str,
    /// What the body (below the header) painted: the handoff fades it out of the card.
    pub body: Vec<ClippedShape>,
}

impl Connect {
    /// `remote` is `--remote`'s `user@host[:port]`; without it the form is filled from the
    /// host this device last connected to, if any.
    pub(in crate::app) fn new(active: bool, remote: Option<&str>) -> Self {
        let server = remote.and_then(parse_destination).or_else(|| device::load_profile().map(|p| p.server));
        let mut c = Connect {
            active,
            host_field: String::new(),
            port: "22".into(),
            user: String::new(),
            password: String::new(),
            needs_password: false,
            trusted: None,
            step: Step::Form,
            message: None,
            paste_menu: None,
            job: Job::new(),
            auto: false,
            host: None,
            shown_at: None,
            drawn: None,
            replaced_at: None,
        };
        if active && let Some(s) = server {
            c.host_field = s.host;
            c.port = s.port.to_string();
            c.user = s.user;
            c.auto = true;
        }
        c
    }

    /// Show `line` under the fields, as an error: the screen is back after the panes went away.
    pub(in crate::app) fn say(&mut self, line: String) {
        self.message = Some((line, true));
    }

    /// The card as the last frame drew it.
    pub(in crate::app) fn last_card(&self) -> Option<&DrawnCard> {
        self.drawn.as_ref()
    }

    /// Pick up the login's result. Returns the shells to open tabs for when it just worked.
    pub(in crate::app) fn poll(&mut self) -> Option<Vec<String>> {
        self.poll_login()
    }

    /// Draw the screen over the whole window, and act on what was tapped. `sidebar` is mobile
    /// mode (the sidebar tab bar): the panes' taller headers and touch-sized buttons.
    pub(in crate::app) fn show(&mut self, ctx: &egui::Context, theme: &Theme, cfg: &Config) {
        self.draw(ctx, theme, cfg);
    }
}
