//! Reaching a host: resolving its name, opening the TCP connection, and checking the key it
//! offers against `known_hosts`.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use nex_host::util::Locked;
use russh::client;
use russh::keys::PublicKey;

use super::{Server, fingerprint, known_hosts_path};

/// Give up on a TCP connection that doesn't open within this long (a network that isn't
/// back yet after the phone woke), so the next try comes soon.
const TCP_TIMEOUT: Duration = Duration::from_secs(5);

/// The addresses each host last resolved to: on a phone just out of sleep, the DNS (a VPN's,
/// such as Tailscale's) can be the last thing to come back, while the host's address works.
type Addrs = Mutex<HashMap<(String, u16), Vec<SocketAddr>>>;

fn known_addrs() -> &'static Addrs {
    static ADDRS: OnceLock<Addrs> = OnceLock::new();
    ADDRS.get_or_init(Mutex::default)
}

/// Resolve `host`, falling back to the addresses it last had when the lookup fails.
async fn resolve(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    let key = (host.to_string(), port);
    match tokio::net::lookup_host((host, port)).await {
        Ok(addrs) => {
            let addrs: Vec<SocketAddr> = addrs.collect();
            if !addrs.is_empty() {
                known_addrs().locked().insert(key, addrs.clone());
            }
            Ok(addrs)
        }
        Err(e) => match known_addrs().locked().get(&key) {
            Some(addrs) => Ok(addrs.clone()),
            None => Err(e),
        },
    }
}

/// Open a TCP connection to `server`, giving up after [`TCP_TIMEOUT`].
pub(super) async fn open_tcp(server: &Server) -> io::Result<tokio::net::TcpStream> {
    let addrs = resolve(&server.host, server.port).await?;
    let opened = tokio::time::timeout(TCP_TIMEOUT, tokio::net::TcpStream::connect(&addrs[..])).await;
    let socket = opened.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the network didn't answer"))??;
    let _ = socket.set_nodelay(true);
    Ok(socket)
}

/// What the host's key check found, kept for the error the connection fails with.
#[derive(Clone, Debug, Default)]
pub(super) enum KeyCheck {
    #[default]
    NotYet,
    Known,
    Unknown(String),
    Changed(String),
    Failed(String),
}

/// russh's callbacks: checks the host's key against `known_hosts`.
pub(super) struct Checker {
    pub(super) server: Server,
    /// The fingerprint the user agreed to trust, for a host seen the first time.
    pub(super) trust: Option<String>,
    pub(super) found: Arc<Mutex<KeyCheck>>,
}

impl client::Handler for Checker {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &russh::keys::PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            *self.found.locked() = KeyCheck::Failed("it offered a certificate, which nex doesn't check yet".into());
            return Ok(false);
        };
        let verdict = check_key(&self.server, key, self.trust.as_deref());
        let ok = matches!(verdict, KeyCheck::Known);
        *self.found.locked() = verdict;
        Ok(ok)
    }
}

/// Is `key` the one saved for `server`? A new host's key is saved when `trust` is its
/// fingerprint.
fn check_key(server: &Server, key: &PublicKey, trust: Option<&str>) -> KeyCheck {
    let Some(path) = known_hosts_path() else {
        return KeyCheck::Failed("no folder to keep known hosts in".into());
    };
    let fp = fingerprint(key);
    match russh::keys::check_known_hosts_path(&server.host, server.port, key, &path) {
        Ok(true) => KeyCheck::Known,
        Ok(false) if trust == Some(fp.as_str()) => match russh::keys::known_hosts::learn_known_hosts_path(&server.host, server.port, key, &path) {
            Ok(()) => KeyCheck::Known,
            Err(e) => KeyCheck::Failed(format!("saving its key: {e}")),
        },
        Ok(false) => KeyCheck::Unknown(fp),
        Err(russh::keys::Error::KeyChanged { .. }) => KeyCheck::Changed(fp),
        Err(e) => KeyCheck::Failed(format!("reading known_hosts: {e}")),
    }
}
