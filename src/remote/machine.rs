//! Which machine a pane works on: this one, or the ssh host a [`Transport`] reaches. The
//! Files and Changes panes each keep a [`Machine`] (inside their backends), say where they
//! are as a [`Location`], and report a login the host refused once through a [`LoginLatch`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::remote::exec::Transport;

/// How often a pane on this machine re-reads what it shows (a folder, a `git status`).
const LOCAL_REFRESH: Duration = Duration::from_secs(2);
/// The same on an ssh host (each read is a trip there).
const REMOTE_REFRESH: Duration = Duration::from_secs(5);

/// Where a pane's files are: this machine, or the ssh host a transport reaches. Cheap to
/// clone, so background jobs take their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Machine {
    #[default]
    Local,
    Remote(Arc<Transport>),
}

/// Identifies a [`Machine`] without holding on to it: two panes with the same key are on the
/// same machine, and paths from one mean the same files in the other (see
/// [`Transport::key`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MachineKey(Option<String>);

impl MachineKey {
    /// It's an ssh host, not this machine.
    pub fn is_remote(&self) -> bool {
        self.0.is_some()
    }
}

impl Machine {
    /// [`Local`](Self::Local) for `None`.
    pub fn new(transport: Option<Arc<Transport>>) -> Self {
        transport.map_or(Self::Local, Self::Remote)
    }

    /// The host, if it isn't this machine.
    pub fn transport(&self) -> Option<&Arc<Transport>> {
        match self {
            Self::Local => None,
            Self::Remote(t) => Some(t),
        }
    }

    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote(_))
    }

    /// The host's name for titles and messages (`None`: this machine).
    pub fn label(&self) -> Option<String> {
        self.transport().map(|t| t.label())
    }

    /// What tells this machine apart from others.
    pub fn key(&self) -> MachineKey {
        MachineKey(self.transport().map(|t| t.key()))
    }

    /// How often a pane re-reads what it shows while it's on screen.
    pub fn refresh_interval(&self) -> Duration {
        if self.is_remote() { REMOTE_REFRESH } else { LOCAL_REFRESH }
    }
}

/// Where a pane works: a folder on a machine. On an ssh host the folder is absolute, or
/// starts with `~` (the home folder there).
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub machine: Machine,
    pub dir: PathBuf,
}

impl Location {
    /// `dir` on this machine.
    pub fn local(dir: PathBuf) -> Self {
        Self { machine: Machine::Local, dir }
    }
}

/// Tells the app once that a host wants a password nex's own connections can't type, and not
/// again until something there works.
#[derive(Debug, Default)]
pub struct LoginLatch {
    told: bool,
}

impl LoginLatch {
    /// The host on `machine` turned nex away: its name, to tell the app, the first time since
    /// the last [`succeeded`](Self::succeeded) (`None` after that, and on this machine).
    pub fn refused(&mut self, machine: &Machine) -> Option<String> {
        let host = machine.label()?;
        (!std::mem::replace(&mut self.told, true)).then_some(host)
    }

    /// Something on the host worked: a later refusal is told again.
    pub fn succeeded(&mut self) {
        self.told = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::SshTarget;

    fn host(dest: &str) -> Machine {
        Machine::Remote(Arc::new(Transport::Ssh(SshTarget { opts: vec![], destination: dest.into() })))
    }

    #[test]
    fn local_and_remote() {
        let here = Machine::new(None);
        assert_eq!(here, Machine::Local);
        assert!(!here.is_remote() && here.transport().is_none() && here.label().is_none());
        assert_eq!(here.refresh_interval(), LOCAL_REFRESH);
        assert!(!here.key().is_remote());
        let there = host("me@box");
        assert!(there.is_remote());
        assert_eq!(there.label().as_deref(), Some("box"));
        assert_eq!(there.refresh_interval(), REMOTE_REFRESH);
        assert!(there.key().is_remote());
    }

    #[test]
    fn keys_compare_machines() {
        assert_eq!(Machine::Local.key(), MachineKey::default());
        assert_eq!(host("me@box").key(), host("me@box").key());
        assert_ne!(host("me@box").key(), host("me@other").key());
        assert_ne!(host("me@box").key(), Machine::Local.key());
    }

    #[test]
    fn latch_tells_once_until_success() {
        let mut latch = LoginLatch::default();
        let there = host("me@box");
        assert_eq!(latch.refused(&Machine::Local), None);
        assert_eq!(latch.refused(&there).as_deref(), Some("box"));
        assert_eq!(latch.refused(&there), None);
        latch.succeeded();
        assert_eq!(latch.refused(&there).as_deref(), Some("box"));
    }
}
