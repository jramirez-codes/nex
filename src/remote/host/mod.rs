//! `nex-host` on a pane's ssh host (see `nex-host/README.md`): installing it, watching the
//! agents it keeps running there, and ending one. (The command line that attaches a pane to
//! one is `SshTarget::attach_command`, in `target.rs`.)
//!
//! nex installs it in `~/.nex/bin` over its own batch connection (see the module above):
//! `uname` says which build the host needs, the version it prints says whether it's
//! already the right one, and the binary travels over ssh's stdin, gzipped when the host has
//! `gzip` (less than half the size). Then one long-lived `nex-host watch` per host streams its
//! agents as JSON lines, for the Agents pane. Starting the watch checks the version first, so
//! a host that's up to date takes one connection, not a check and then a watch. On the host
//! the window is connected to itself (Android, `--remote`), the same watch runs over nex's own
//! connection (see `transport.rs`), where login already put this nex's nex-host. This
//! machine's own `nex-host` is watched the same way, with `sh` here, and never installed.
//!
//! - `install.rs`: installing nex-host: the check/install scripts, the binary to send
//!   (bundled or local) and gzip.
//! - `mod.rs` itself: `kill`, and `ask`, which sends one request to the host's daemon (the
//!   notes use it).
//! - `start.rs`: starting an agent under another one (`Spawn sub-agent`).
//! - `watch.rs`: watching its agents: `Snapshot`, `Backoff`, `Watch` and the thread that reads
//!   `nex-host watch`.
//! - `tests.rs`: the tests for both.

use nex_host::proto;

use crate::remote::ssh::host::RemoteHost;
use crate::remote::transport::Transport;
use crate::remote::{RemoteError, SshTarget, posix_quote};

mod install;
mod start;
#[cfg(test)]
mod tests;
mod watch;

#[cfg(all(test, target_os = "linux"))]
#[allow(unused_imports)]
pub use install::ensure;
pub use install::ensure_with;
// Nothing outside this folder names these now; they stay reachable here as before.
#[allow(unused_imports)]
pub use install::{HostInfo, local_binary, target_triple};
pub use start::start_under;
pub use watch::{Snapshot, State, Watch};

/// Where the program goes on the host, for the remote shell (which expands `~`). This and
/// the scripts below spell out [`nex_host::paths::INSTALL_PATH`] so they read as plain shell;
/// `install_paths_agree` checks they all name it.
pub(super) const REMOTE_BIN: &str = "~/.nex/bin/nex-host";
/// The same, for `sh` scripts.
pub(super) const REMOTE_BIN_SH: &str = "\"$HOME/.nex/bin/nex-host\"";

/// Why a host can't be watched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    /// The connection failed, or the host wants a password nex's connections can't answer.
    Remote(RemoteError),
    /// nex has no `nex-host` built for it (`uname -sm` said this).
    Unsupported(String),
}

impl From<RemoteError> for HostError {
    fn from(e: RemoteError) -> Self {
        HostError::Remote(e)
    }
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::Remote(RemoteError::NeedsLogin) => write!(f, "needs a login"),
            HostError::Remote(RemoteError::Other(e)) => write!(f, "{e}"),
            HostError::Unsupported(system) => write!(f, "no nex-host for {system}"),
        }
    }
}

/// Run `script` on the host (feeding it `stdin`), and return what it printed.
fn run(transport: &Transport, script: &str, stdin: Option<&[u8]>) -> Result<String, HostError> {
    Ok(String::from_utf8_lossy(&transport.output(script, stdin)?).into_owned())
}

/// How nex reaches a host's `nex-host`: by running `ssh` (a pane's host), or over the
/// window's own connection (the host it is connected to itself: Android, `--remote`), or with
/// `sh` here (this machine's own `nex-host`).
#[derive(Clone, Copy)]
pub enum Reach<'a> {
    Ssh(&'a SshTarget),
    Direct(&'a RemoteHost),
    Local,
}

/// End session `id` (an agent or a shell) on the host, however nex reaches it. Blocks.
pub fn kill(reach: Reach<'_>, id: &str) -> Result<(), HostError> {
    let script = || format!("{REMOTE_BIN_SH} kill {}", posix_quote(id));
    match reach {
        Reach::Ssh(target) => run(&Transport::Ssh(target.clone()), &script(), None).map(drop),
        Reach::Local => run(&Transport::Local, &script(), None).map(drop),
        Reach::Direct(host) => {
            let (r, _) = host.ask(&proto::Request::Kill { id: id.into() }).map_err(|e| RemoteError::Other(e.to_string()))?;
            r.into_result().map(drop).map_err(|e| RemoteError::Other(e.to_string()).into())
        }
    }
}

/// Send `request` to the host's daemon, however nex reaches it, and read its one-line answer
/// (a failed answer comes back `Ok`, as the daemon gave it: see `Response::into_result`).
/// Over ssh and on this machine it runs `nex-host connect` with the request as its input. Blocks.
pub fn ask(reach: Reach<'_>, request: &proto::Request) -> Result<proto::Response, HostError> {
    let connect = |transport: Transport| -> Result<proto::Response, HostError> {
        let mut line = Vec::new();
        proto::write_request(&mut line, request).map_err(|e| RemoteError::Other(e.to_string()))?;
        let output = transport.output(&format!("{REMOTE_BIN_SH} connect"), Some(&line))?;
        Ok(answer_of(&output))
    };
    match reach {
        Reach::Direct(host) => host.ask(request).map(|(response, _)| response).map_err(|e| RemoteError::Other(e.to_string()).into()),
        Reach::Ssh(target) => connect(Transport::Ssh(target.clone())),
        Reach::Local => connect(Transport::Local),
    }
}

/// The daemon's answer in what `nex-host connect` printed: the first line that is a response
/// (a login banner or a shell's echo may come before it). When none is, it's an old
/// nex-host with no `connect` (it prints its usage): read as the `bad request` an old daemon
/// answers a request it doesn't know, quoting the first line, so callers treat the host as too
/// old, not as unreachable.
fn answer_of(output: &[u8]) -> proto::Response {
    let text = String::from_utf8_lossy(output);
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines().find_map(|l| serde_json::from_str(l).ok()).unwrap_or_else(|| {
        let said = lines().next().unwrap_or("it printed nothing");
        proto::Response::error(format!("{}: nex-host connect: {said}", proto::BAD_REQUEST))
    })
}

/// Put the shim in the host's shell config (see `nex-host/src/agent_setup/shim.rs`). Blocks.
pub fn install_shim(target: &SshTarget) -> Result<(), HostError> {
    run(&Transport::Ssh(target.clone()), &format!("{REMOTE_BIN_SH} shim install"), None).map(drop)
}
