//! Which machine a folder is on: this one, or an ssh host.

use std::path::PathBuf;
use std::sync::Arc;

use crate::remote::SshTarget;
use crate::remote::ssh::host::RemoteHost;

/// An ssh host whose notes nex reaches through its `nex-host`: the host's name as the Agents
/// pane has it ([`SshTarget`]), and the window's own connection when that host is the one the
/// window is connected to (Android, `--remote`), which is how nex reaches it there.
/// Two are the same host when their targets are: `direct` is only how to get there.
#[derive(Clone)]
pub struct Host {
    pub target: SshTarget,
    pub direct: Option<Arc<RemoteHost>>,
}

impl Host {
    /// The host `target`, reached by running `ssh`.
    pub fn ssh(target: SshTarget) -> Host {
        Host { target, direct: None }
    }

    /// How [`remote::host::ask`](crate::remote::host::ask) reaches it.
    pub fn reach(&self) -> crate::remote::host::Reach<'_> {
        match &self.direct {
            Some(h) => crate::remote::host::Reach::Direct(h),
            None => crate::remote::host::Reach::Ssh(&self.target),
        }
    }
}

impl PartialEq for Host {
    fn eq(&self, other: &Host) -> bool {
        self.target == other.target
    }
}

impl Eq for Host {}

impl std::hash::Hash for Host {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.target.hash(state);
    }
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").field("target", &self.target).field("direct", &self.direct.is_some()).finish()
    }
}

/// Which machine a folder is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// This one.
    Local,
    /// An ssh host.
    Host(Host),
}

/// A folder whose notes nex shows: where it is, and its path there. What the library keys
/// folders by, what a note pane edits in, and what the Agents pane's notes rows name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Folder {
    pub place: Place,
    /// Its path on that machine.
    pub dir: PathBuf,
}

impl Folder {
    /// Folder `dir` on this machine.
    pub fn local(dir: PathBuf) -> Folder {
        Folder { place: Place::Local, dir }
    }

    /// Folder `dir` on `host`.
    pub fn remote(host: Host, dir: PathBuf) -> Folder {
        Folder { place: Place::Host(host), dir }
    }

    /// The host it's on; `None` on this machine.
    pub fn host(&self) -> Option<&Host> {
        match &self.place {
            Place::Local => None,
            Place::Host(h) => Some(h),
        }
    }

    /// Whether it's on this machine.
    pub fn is_local(&self) -> bool {
        self.place == Place::Local
    }

    /// The folder, as the note pane's header shows it: `~/work/demo`, with `on <host>` after
    /// it when it's on an ssh host (`~/work/demo on devbox`).
    pub fn label(&self) -> String {
        let dir = crate::uri::tilde(&self.dir);
        match &self.place {
            Place::Local => dir,
            Place::Host(h) => format!("{dir} on {}", h.target.host()),
        }
    }
}
