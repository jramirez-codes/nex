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

pub(in crate::app) use crate::app::connect::model::parse_destination;
use crate::app::connect::model::{Connected, Step};
use crate::app::connect::view::Field;
use crate::config::Config;
use crate::jobs::Job;
use crate::remote::ssh::host::{LoginError, RemoteHost};
use crate::remote::ssh::{Server, device};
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
    /// The last login stopped for the password (none given yet, or a wrong one).
    password_asked: bool,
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

/// Whether the link host `host` names `s`, which the machine also goes by `aliases` (its
/// hostname and addresses, once connected): a bare name by its host as
/// [`crate::link::same_machine`] matches one (any name of the machine, a short one for a full
/// one, case aside); a destination by that, its user and port.
fn names_server(host: &str, s: &Server, aliases: &[String]) -> bool {
    let names = || std::iter::once(s.host.as_str()).chain(aliases.iter().map(String::as_str));
    if host.contains('@') {
        return parse_destination(host).is_some_and(|d| crate::link::same_machine(&d.host, names()) && d.user == s.user && d.port == s.port);
    }
    crate::link::same_machine(host, names())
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
            password_asked: false,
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

    /// Point the screen at `host` (a link's: `host`, `user@host` or `user@host:port`), filling
    /// the form in. Returns whether it did: not once connected, while a login is under way
    /// (connecting, or asking to trust the host: the link waits for it), nor for a `host` that
    /// isn't one. The login starts at once, with the same prompts as Connect, only when the
    /// form already named that host, user and port (the saved profile's); a link that changes
    /// any of them waits for the user to tap Connect, so a link can't start a login by itself.
    pub(in crate::app) fn connect_to(&mut self, host: &str) -> bool {
        if self.host.is_some() || !matches!(self.step, Step::Form) {
            return false;
        }
        let changed = if host.contains('@') {
            let Some(s) = parse_destination(host) else { return false };
            let changed =
                !crate::link::same_machine(&s.host, [self.host_field.trim()]) || s.user != self.user || s.port.to_string() != self.port.trim();
            if changed {
                (self.host_field, self.user, self.port) = (s.host, s.user, s.port.to_string());
            }
            changed
        } else if crate::link::same_machine(host, [self.host_field.trim()]) {
            // The form's host by another of its names (`devbox` for `devbox.lan`): the form, and
            // the device key saved for it, stay as they are.
            false
        } else {
            self.host_field = host.into();
            self.port = "22".into();
            true
        };
        if changed {
            self.password.clear();
            self.needs_password = false;
            self.trusted = None;
            self.message = None;
        }
        // Only a form that already named the host logs in by itself (a saved profile's form
        // came with `auto` on: another host's must not).
        self.auto = !changed;
        true
    }

    /// Whether a login is about to start (the form came filled in) or is under way (connecting,
    /// or asking to trust the host).
    pub(in crate::app) fn logging_in(&self) -> bool {
        self.auto || !matches!(self.step, Step::Form)
    }

    /// Whether a login is really under way (connecting, or asking to trust the host), not only
    /// about to start by itself from a filled-in form.
    pub(in crate::app) fn login_started(&self) -> bool {
        !matches!(self.step, Step::Form)
    }

    /// Whether the last login stopped for the password: none given yet, or a wrong one.
    pub(in crate::app) fn wants_password(&self) -> bool {
        self.password_asked
    }

    /// Whether the form names the link host `host` (see `is_connected_to` for what that is).
    pub(in crate::app) fn form_names(&self, host: &str) -> bool {
        self.server().is_ok_and(|s| names_server(host, &s, &[]))
    }

    /// Pretend a login is under way, for tests that drive the screen's state.
    #[cfg(test)]
    pub(in crate::app) fn fake_connecting(&mut self) {
        self.auto = false;
        self.step = Step::Connecting;
    }

    /// Pretend the login that was under way ended without connecting, leaving `message` on
    /// the form (and, with `password_asked`, having stopped for the password).
    #[cfg(test)]
    pub(in crate::app) fn fake_login_ended(&mut self, password_asked: bool, message: Option<(String, bool)>) {
        self.step = Step::Form;
        self.needs_password = password_asked;
        self.password_asked = password_asked;
        self.message = message;
    }

    /// Pretend the form came filled in from a saved profile for `user@host`: it logs in by
    /// itself on its first frame.
    #[cfg(test)]
    pub(in crate::app) fn fake_saved_profile(&mut self, host: &str, user: &str) {
        (self.host_field, self.user, self.port) = (host.into(), user.into(), "22".into());
        self.auto = true;
    }

    /// Pretend the form came filled in for `user@host` and waits for the tap.
    #[cfg(test)]
    pub(in crate::app) fn fake_form(&mut self, host: &str, user: &str) {
        (self.host_field, self.user, self.port) = (host.into(), user.into(), "22".into());
        self.auto = false;
    }

    /// The form's host, user and port, and whether it logs in by itself.
    #[cfg(test)]
    pub(in crate::app) fn form(&self) -> (&str, &str, &str, bool) {
        (&self.host_field, &self.user, &self.port, self.auto)
    }

    /// Whether the screen is under way with a login.
    #[cfg(test)]
    pub(in crate::app) fn is_connecting(&self) -> bool {
        matches!(self.step, Step::Connecting)
    }

    /// Whether the link host `host` (`host`, `user@host` or `user@host:port`) names the host
    /// this window is connected to, by any of its names: the one in the form, the hostname it
    /// gave and its addresses (`RemoteHost::names`), a short name for a full one, case aside
    /// (see `crate::link::same_machine`). A destination must also have the same user and
    /// port, as `parse_destination` reads it (so `jr@devbox:22` and `jr@[::1]:2222` match).
    /// False when not connected.
    pub(in crate::app) fn is_connected_to(&self, host: &str) -> bool {
        self.host.as_ref().is_some_and(|h| names_server(host, &h.server, &h.names))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A form filled in for `jr@home`.
    fn filled() -> Connect {
        let mut c = Connect::new(true, Some("jr@home"));
        c.auto = false;
        c.password = "secret".into();
        c
    }

    fn fields(c: &Connect) -> (&str, &str, &str) {
        (c.host_field.as_str(), c.user.as_str(), c.port.as_str())
    }

    #[test]
    fn the_host_already_in_the_form_logs_in_at_once() {
        let mut c = filled();
        assert!(c.connect_to("HOME"));
        assert_eq!(fields(&c), ("home", "jr", "22"));
        assert_eq!(c.password, "secret");
        assert!(c.auto);
    }

    #[test]
    fn another_host_fills_the_form_and_waits_for_the_tap() {
        let mut c = filled();
        c.needs_password = true;
        assert!(c.connect_to("ann@work:2222"));
        assert_eq!(fields(&c), ("work", "ann", "2222"));
        assert!(c.password.is_empty() && !c.needs_password && c.trusted.is_none());
        assert!(!c.auto);

        let mut c = filled();
        c.port = "2222".into();
        assert!(c.connect_to("other"));
        assert_eq!(fields(&c), ("other", "jr", "22"));
        assert!(c.password.is_empty());
        assert!(!c.auto);
    }

    #[test]
    fn a_login_under_way_is_left_alone() {
        for step in [Step::Connecting, Step::Trust("SHA256:x".into())] {
            let mut c = filled();
            c.step = step;
            assert!(!c.connect_to("ann@work:2222"));
            assert_eq!(fields(&c), ("home", "jr", "22"));
            assert!(!c.auto);
        }
    }

    #[test]
    fn a_bad_destination_changes_nothing() {
        let mut c = filled();
        assert!(!c.connect_to("bad@"));
        assert_eq!(fields(&c), ("home", "jr", "22"));
        assert_eq!(c.password, "secret");
        assert!(!c.auto);
    }

    #[test]
    fn a_login_is_about_to_start_or_under_way() {
        assert!(!filled().logging_in());
        let mut c = filled();
        c.auto = true;
        assert!(c.logging_in());
        for step in [Step::Connecting, Step::Trust("SHA256:x".into())] {
            let mut c = filled();
            c.step = step;
            assert!(c.logging_in());
        }
    }

    #[test]
    fn wants_the_password_only_after_it_was_asked_for() {
        let mut c = filled();
        assert!(!c.wants_password());
        c.fake_login_ended(true, Some(("Wrong password.".into(), true)));
        assert!(c.wants_password());
        c.fake_login_ended(false, Some(("no route".into(), true)));
        assert!(!c.wants_password());
    }

    #[test]
    fn the_form_names_a_link_host_by_its_fields() {
        let c = filled();
        assert!(c.form_names("home") && c.form_names("HOME") && c.form_names("jr@home"));
        assert!(!c.form_names("other") && !c.form_names("root@home") && !c.form_names("jr@home:2222"));
        let mut c = filled();
        c.port = "x".into();
        assert!(!c.form_names("home"), "a form that isn't a server names nothing");
    }

    #[test]
    fn no_host_is_connected_to() {
        assert!(!filled().is_connected_to("home"));
    }

    #[test]
    fn a_link_host_names_a_server_by_parsing() {
        let s = |host: &str, port, user: &str| Server { host: host.into(), port, user: user.into() };
        let home = s("home", 22, "jr");
        for named in ["home", "HOME", "jr@home", "jr@home:22", "home.lan", "jr@home.lan"] {
            assert!(names_server(named, &home, &[]), "{named}");
        }
        for other in ["jr@home:2222", "root@home", "other", "jr@other", "192.168.1.5"] {
            assert!(!names_server(other, &home, &[]), "{other}");
        }
        let v6 = s("::1", 2222, "jr");
        assert!(names_server("jr@[::1]:2222", &v6, &[]));
        assert!(!names_server("jr@[::1]", &v6, &[]));
        // The machine's other names, as it gave them once connected.
        let tailnet = s("devbox.example.ts.net", 22, "jr");
        let aliases = ["DevBox".to_string(), "100.64.0.7".to_string()];
        for named in ["devbox", "100.64.0.7", "jr@100.64.0.7", "DEVBOX"] {
            assert!(names_server(named, &tailnet, &aliases), "{named}");
        }
        assert!(!names_server("100.64.0.7", &tailnet, &[]), "an address needs the machine to have given it");
    }

    #[test]
    fn a_saved_profile_logs_in_only_for_its_own_host() {
        let mut c = Connect::new(true, Some("jr@home"));
        assert!(c.auto);
        assert!(c.connect_to("ann@work"));
        assert!(!c.auto);
        let mut c = Connect::new(true, Some("jr@home"));
        assert!(c.connect_to("home"));
        assert!(c.auto);
    }

    #[test]
    fn a_new_user_or_port_is_a_change() {
        for link in ["root@home", "jr@home:2222"] {
            let mut c = filled();
            c.auto = true;
            assert!(c.connect_to(link));
            assert!(c.password.is_empty() && !c.auto, "{link}");
        }
        let mut c = filled();
        assert!(c.connect_to("root@home"));
        assert_eq!(fields(&c), ("home", "root", "22"));
        let mut c = filled();
        assert!(c.connect_to("jr@home:2222"));
        assert_eq!(fields(&c), ("home", "jr", "2222"));
    }
}
