//! nex's own ssh client, for a host nex connects to itself instead of through a pane's
//! `ssh`: the Android app (where there is no `ssh` to run) and `nex --remote`.
//!
//! ```text
//! ssh/
//!   mod.rs       this file: the client, which logs in and runs commands on the host
//!   connect.rs   resolving the host, opening the TCP connection, checking the host's key
//!   channel.rs   a running command's input and output, moved to and from its channel
//!   wake.rs      the ssh runtime, the live connections, and checking them after a wake
//!   device.rs    this device's key, put in the host's authorized_keys after one password login
//!   host.rs      one host and its connection, reconnected when it drops
//! ```
//!
//! A phone that sleeps loses its connections without being told: [`woke`] (called when the
//! app comes back) checks each one and ends those that don't answer, so their panes
//! reconnect at once instead of waiting a minute for keepalives to give up.
//!
//! `russh` does the protocol, on a small tokio runtime of its own. Everything here blocks, so
//! it runs on background threads, never in a frame. A command's input and output are plain
//! `Read` / `Write` ([`Exec`]): tasks on the runtime move them to and from the channel.
//!
//! A command is run by the user's login shell on the host, which needn't be a POSIX one (fish,
//! csh). Anything written in `sh` goes through [`Client::run_sh`] / [`Client::exec_sh`], which
//! hand it to `sh` as one quoted word; [`Client::exec`] is for a plain
//! program and its arguments.
//!
//! Host keys are trusted on first use, but only with the user's say: a host nex hasn't
//! seen fails with [`ConnectError::UnknownHost`] and its fingerprint. The user is shown that
//! fingerprint, and trusting it saves it to `known_hosts` in nex's config folder. A host
//! whose key changed is refused.

mod channel;
mod connect;
pub mod device;
pub mod host;
#[cfg(all(test, target_os = "linux"))]
mod sshd_tests;
mod wake;

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nex_host::util::Locked;
use russh::client;
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey};

pub use channel::{Exec, ExecCloser};
// Named only by remote panes, which open on unix only.
#[cfg_attr(not(unix), allow(unused_imports))]
pub use channel::ExecWriter;
// Nothing names it: it's reached as `Exec`'s `reader` field.
#[allow(unused_imports)]
pub use channel::ExecReader;
use connect::{Checker, KeyCheck, open_tcp};
pub use wake::woke;
use wake::{Live, live, runtime};
// Remote panes (their only users) open on unix only.
#[cfg_attr(not(unix), allow(unused_imports))]
pub use wake::{wait_for_wake, wake_count, woke_within};

/// Give up on a command the host doesn't start within this long ([`Client::exec`]).
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(20);
/// Give up on a host that doesn't answer (or finish logging in) within this long.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
/// Ping a quiet connection this often, and drop it after this many pings go unanswered:
/// a phone that changed networks finds out within half a minute.
const KEEPALIVE: Duration = Duration::from_secs(10);
const KEEPALIVE_MAX: usize = 2;

/// The host to connect to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub user: String,
}

impl std::fmt::Display for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.port == 22 { write!(f, "{}@{}", self.user, self.host) } else { write!(f, "{}@{}:{}", self.user, self.host, self.port) }
    }
}

/// How to log in.
pub enum Login<'a> {
    Key(&'a PrivateKey),
    Password(&'a str),
}

/// Why a connection didn't come up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// The host couldn't be reached, or the connection broke while setting up.
    Unreachable(String),
    /// nex hasn't seen this host before: its key's fingerprint (`SHA256:…`), for the user to
    /// check before trusting it.
    UnknownHost { fingerprint: String },
    /// The host's key isn't the one nex saved for it: someone may be in between.
    HostKeyChanged { fingerprint: String },
    /// The host turned the login down (wrong password, or the key isn't, or no longer is,
    /// in its authorized_keys).
    Denied,
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Unreachable(e) => write!(f, "couldn't reach it: {e}"),
            ConnectError::UnknownHost { fingerprint } => write!(f, "first connection (its key is {fingerprint})"),
            ConnectError::HostKeyChanged { fingerprint } => {
                write!(f, "its key changed (now {fingerprint}): if that's expected, remove it from nex's known_hosts")
            }
            ConnectError::Denied => write!(f, "the login was refused"),
        }
    }
}

/// `known_hosts` in nex's config folder (kept apart from `~/.ssh`, which on a desktop
/// belongs to the system's `ssh`).
pub fn known_hosts_path() -> Option<PathBuf> {
    Some(crate::platform::config_dir()?.join("known_hosts"))
}

/// `SHA256:…`, as `ssh` shows a key.
pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

/// The command that runs `script` under `sh`. A command sent to a host is run by the user's
/// login shell there, which may be fish or csh: they don't read `sh` (`a=b`, `$(…)`, `2>&1`),
/// but every shell runs a program with one quoted word the same way.
pub fn sh_command(script: &str) -> String {
    format!("sh -c {}", crate::remote::posix_quote(script))
}

/// A logged-in connection to a host. Commands on it run in channels of their own, any
/// number at once.
pub struct Client {
    live: Arc<Live>,
}

impl Client {
    /// Connect to `server` and log in. `trust` is the fingerprint the user agreed to, for a
    /// host nex hasn't seen. Blocks.
    pub fn connect(server: &Server, login: Login<'_>, trust: Option<&str>) -> Result<Client, ConnectError> {
        let found = Arc::new(Mutex::new(KeyCheck::NotYet));
        let checker = Checker { server: server.clone(), trust: trust.map(String::from), found: found.clone() };
        let config =
            Arc::new(client::Config { keepalive_interval: Some(KEEPALIVE), keepalive_max: KEEPALIVE_MAX, nodelay: true, ..Default::default() });
        let user = server.user.clone();
        let result = runtime().block_on(async move {
            let connecting = async {
                let socket = open_tcp(server).await.map_err(russh::Error::from)?;
                let mut handle = client::connect_stream(config, socket, checker).await?;
                let auth = match login {
                    Login::Key(key) => {
                        let hash = handle.best_supported_rsa_hash().await?.flatten();
                        handle.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key.clone()), hash)).await?
                    }
                    Login::Password(password) => handle.authenticate_password(user, password).await?,
                };
                Ok::<_, russh::Error>((handle, auth.success()))
            };
            tokio::time::timeout(CONNECT_TIMEOUT, connecting).await
        });
        let key_check = std::mem::take(&mut *found.locked());
        match (result, key_check) {
            (_, KeyCheck::Unknown(fingerprint)) => Err(ConnectError::UnknownHost { fingerprint }),
            (_, KeyCheck::Changed(fingerprint)) => Err(ConnectError::HostKeyChanged { fingerprint }),
            (_, KeyCheck::Failed(e)) => Err(ConnectError::Unreachable(e)),
            (Err(_), _) => Err(ConnectError::Unreachable("it didn't answer in time".into())),
            (Ok(Err(e)), _) => Err(ConnectError::Unreachable(e.to_string())),
            (Ok(Ok((_, false))), _) => Err(ConnectError::Denied),
            (Ok(Ok((handle, true))), _) => {
                let conn =
                    Arc::new(Live { handle, dead: AtomicBool::new(false), killed: tokio::sync::watch::Sender::new(false), backlog: Arc::default() });
                let mut all = live().locked();
                all.retain(|c| c.strong_count() > 0);
                all.push(Arc::downgrade(&conn));
                Ok(Client { live: conn })
            }
        }
    }

    /// The connection has ended (the host hung up, stopped answering keepalives, or didn't
    /// answer the check after a wake).
    pub fn is_closed(&self) -> bool {
        self.live.dead.load(Ordering::Relaxed) || self.live.handle.is_closed()
    }

    /// Run `command` (through the user's shell on the host), with its stdin and stdout as
    /// plain `Write` and `Read`. Blocks until the host has started it, at most
    /// [`OPEN_TIMEOUT`].
    pub fn exec(&self, command: &str) -> io::Result<Exec> {
        self.exec_with(command, OPEN_TIMEOUT)
    }

    /// [`Self::exec`], giving up on the host after `within` with an error of kind
    /// [`io::ErrorKind::TimedOut`]: opening a channel waits for russh to read the connection,
    /// which a channel whose reader is far behind stops (see `channel.rs`).
    pub fn exec_with(&self, command: &str, within: Duration) -> io::Result<Exec> {
        let command = command.to_string();
        let handle = &self.live.handle;
        let channel = runtime().block_on(async {
            let opening = async {
                let channel = handle.channel_open_session().await?;
                channel.exec(true, command).await?;
                Ok::<_, russh::Error>(channel)
            };
            tokio::time::timeout(within, opening).await
        });
        let channel = channel
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the host didn't start the command in time"))?
            .map_err(|e| io::Error::new(io::ErrorKind::ConnectionAborted, e.to_string()))?;
        Ok(Exec::start(channel, self.live.killed.subscribe(), self.live.backlog.clone()))
    }

    /// Run `script` under `sh`, whatever the user's shell on the host is (see [`sh_command`]):
    /// [`Self::exec`] for anything written in `sh`.
    pub fn exec_sh(&self, script: &str) -> io::Result<Exec> {
        self.exec(&sh_command(script))
    }

    /// Run `script` under `sh` (see [`sh_command`]), feeding it `stdin`, and wait for it to
    /// end: its exit status and what it printed to stdout.
    pub fn run_sh(&self, script: &str, stdin: &[u8]) -> io::Result<(u32, Vec<u8>)> {
        Self::finish(self.exec_sh(script)?, stdin)
    }

    /// Feed a started command `stdin` and wait for it to end.
    fn finish(mut exec: Exec, stdin: &[u8]) -> io::Result<(u32, Vec<u8>)> {
        exec.writer.write_all(stdin)?;
        drop(exec.writer);
        let mut out = Vec::new();
        exec.reader.read_to_end(&mut out)?;
        let status = exec.status.locked().unwrap_or(255);
        Ok((status, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_read_like_ssh_destinations() {
        let s = Server { host: "home.lan".into(), port: 22, user: "jr".into() };
        assert_eq!(s.to_string(), "jr@home.lan");
        let s = Server { port: 2222, ..s };
        assert_eq!(s.to_string(), "jr@home.lan:2222");
    }

    /// A script reaches `sh` as one quoted word, which fish and csh pass on as `sh` would
    /// (nothing of it is left outside the quotes for them to read their own way), and `sh`
    /// gets it as it was written.
    #[test]
    fn scripts_are_one_quoted_word_for_sh() {
        let script = "a='it''s'; t=$(printf '%s' \"$a\") && echo \"$t $HOME\" 2>&1";
        let command = sh_command(script);
        let word = command.strip_prefix("sh -c ").expect("sh runs it");
        // Outside the single quotes there is only `\'`, an escaped quote.
        let mut quoted = false;
        let mut chars = word.chars();
        while let Some(c) = chars.next() {
            match c {
                '\'' => quoted = !quoted,
                '\\' if !quoted => assert_eq!(chars.next(), Some('\'')),
                c => assert!(quoted, "{c:?} is outside the quotes in {word}"),
            }
        }
        assert!(!quoted);
        #[cfg(unix)]
        {
            let out = std::process::Command::new("sh").arg("-c").arg(&command).env("HOME", "/h").output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout), "its /h\n");
        }
    }
}
