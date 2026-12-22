//! The notice at the top of the Agents pane for a watched host that isn't working.

use crate::app::App;
use crate::remote::host::{HostError, Snapshot, State};
use crate::remote::{self, RemoteError, SshTarget};
use crate::ui::overlays::notice::{Notice, Tone};

impl App {
    /// A notice per watched host that isn't working, for the top of the Agents pane.
    pub(in crate::app) fn host_notes(&self) -> Vec<Notice> {
        let hosts = &self.ssh.remote_hosts;
        let mut needs_login = false;
        hosts.for_each_snapshot(|_, s| needs_login |= s.state == State::Failed(HostError::Remote(RemoteError::NeedsLogin)));
        // Read only when it matters: a host wants a password.
        let sharing = needs_login && remote::sharing_enabled();
        let mut notes = Vec::new();
        hosts.for_each_snapshot(|t, s| notes.extend(host_note(t, s, sharing)));
        notes
    }
}

/// The notice for one host, if it isn't working. `sharing`: connection sharing is on.
pub(super) fn host_note(t: &SshTarget, s: &Snapshot, sharing: bool) -> Option<Notice> {
    let host = t.host();
    let (title, detail, tone) = match &s.state {
        // Sharing is on, but the pane's login started before it was.
        State::Failed(HostError::Remote(RemoteError::NeedsLogin)) if sharing => {
            ("Password needed", format!("{host} \u{00b7} exit and ssh back in to share the login"), Tone::Warning)
        }
        State::Failed(HostError::Remote(RemoteError::NeedsLogin)) => {
            ("Password needed", format!("{host} \u{00b7} its agents can't be shown"), Tone::Warning)
        }
        State::Failed(HostError::Unsupported(system)) => ("Not supported", format!("{host} \u{00b7} no helper for {system}"), Tone::Warning),
        State::Failed(HostError::Remote(RemoteError::Other(e))) => {
            let detail = match reason(e, host) {
                "" => format!("{host} \u{00b7} trying again"),
                why => format!("{host} \u{00b7} trying again \u{00b7} {why}"),
            };
            ("Not connected", detail, Tone::Warning)
        }
        // An older nex-host still holds agents there; it hands over once they finish.
        State::Live if s.daemon_version.is_some() => ("Update waiting", format!("{host} \u{00b7} switches over when its agents finish"), Tone::Info),
        State::Connecting | State::Live => return None,
    };
    Some(Notice { key: host.to_string().into(), title: title.into(), detail, tone })
}

/// Why a host can't be reached, without repeating what the notice says already ("Not
/// connected to devbox: ").
pub(super) fn reason<'a>(e: &'a str, host: &str) -> &'a str {
    let e = e.trim();
    e.strip_prefix("Not connected to ").and_then(|rest| rest.strip_prefix(host)).and_then(|rest| rest.strip_prefix(':')).map_or(e, str::trim)
}
