//! Logging in, without drawing it: where in connecting the screen is, the server made from
//! what's typed (or from `--remote`), the login on its thread and what its result changes.

use std::sync::Arc;

use crate::app::connect::Connect;
use crate::remote::ssh::Server;
use crate::remote::ssh::host::{self, LoginError, RemoteHost};

/// What shows a host's key fingerprint, run on the host.
pub(super) const FINGERPRINT_COMMAND: &str = "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub";

/// A login that worked: the host, and the shells it has that no pane shows.
pub(super) struct Connected {
    host: RemoteHost,
    shells: Vec<String>,
}

/// Where in connecting the screen is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Filling in the form.
    Form,
    /// Logging in, on a thread.
    Connecting,
    /// A new host: its fingerprint is shown, to trust or not.
    Trust(String),
}

impl Connect {
    /// The server typed in, or why it isn't one yet.
    pub(super) fn server(&self) -> Result<Server, &'static str> {
        let host = self.host_field.trim();
        let user = self.user.trim();
        if host.is_empty() {
            return Err("Enter the server's address.");
        }
        if user.is_empty() {
            return Err("Enter your user name on the server.");
        }
        let port = self.port.trim().parse::<u16>().ok().filter(|&p| p != 0).ok_or("The port is a number from 1 to 65535.")?;
        Ok(Server { host: host.into(), port, user: user.into() })
    }

    /// Start logging in, on a thread.
    pub(super) fn start(&mut self, ctx: &egui::Context, key_days: u32) {
        let server = match self.server() {
            Ok(s) => s,
            Err(why) => {
                self.message = Some((why.into(), true));
                return;
            }
        };
        if self.needs_password && self.password.is_empty() {
            self.message = Some(("Enter your password.".into(), true));
            return;
        }
        // Kept until the login is done with it: a new host asks to be trusted first.
        let password = (!self.password.is_empty()).then(|| self.password.clone());
        let trust = self.trusted.clone();
        let spawned = self.job.start("ssh login", ctx.clone(), move || {
            host::login(&server, password.as_deref(), trust.as_deref(), key_days).map(|host| {
                let shells = host.idle_shells();
                Connected { host, shells }
            })
        });
        if spawned {
            self.step = Step::Connecting;
            self.message = None;
        }
    }

    /// Pick up the login's result. Returns the shells to open tabs for when it just worked.
    pub(super) fn poll_login(&mut self) -> Option<Vec<String>> {
        let result = self.job.poll()?;
        self.step = Step::Form;
        match result {
            Ok(Connected { host, shells }) => {
                self.needs_password = false;
                self.password_asked = false;
                self.password.clear();
                self.message = None;
                self.host = Some(Arc::new(host));
                Some(shells)
            }
            Err(LoginError::UnknownHost { fingerprint }) => {
                self.password_asked = false;
                self.step = Step::Trust(fingerprint);
                None
            }
            Err(e) => {
                self.password_asked = asks_for_password(&e);
                if matches!(e, LoginError::NeedsPassword | LoginError::WrongPassword) {
                    self.needs_password = true;
                }
                if e == LoginError::WrongPassword {
                    self.password.clear();
                }
                // Being asked for the password isn't an error; everything else is.
                self.message = Some((e.to_string(), e != LoginError::NeedsPassword));
                None
            }
        }
    }
}

/// Whether a login that ended in `e` stopped for the password: none given yet, or a wrong one.
pub(super) fn asks_for_password(e: &LoginError) -> bool {
    matches!(e, LoginError::NeedsPassword | LoginError::WrongPassword)
}

/// `user@host`, `user@host:port`, or `user@[v6addr]:port`.
pub(in crate::app) fn parse_destination(dest: &str) -> Option<Server> {
    let (user, rest) = dest.trim().split_once('@')?;
    let (host, port) = match rest.strip_prefix('[') {
        Some(v6) => {
            let (host, after) = v6.split_once(']')?;
            (host, after.strip_prefix(':').map_or(Some(22), |p| p.parse().ok())?)
        }
        None => match rest.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().ok()?),
            None => (rest, 22),
        },
    };
    (!user.is_empty() && !host.is_empty() && port != 0).then(|| Server { host: host.into(), port, user: user.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connect(host: &str, port: &str, user: &str) -> Connect {
        let mut c = Connect::new(true, Some("x@y"));
        (c.host_field, c.port, c.user) = (host.into(), port.into(), user.into());
        c
    }

    #[test]
    fn reads_a_server() {
        let s = connect(" home.lan ", "2222", "jr").server().unwrap();
        assert_eq!(s, Server { host: "home.lan".into(), port: 2222, user: "jr".into() });
    }

    #[test]
    fn rejects_missing_or_bad_fields() {
        assert!(connect("", "22", "jr").server().is_err());
        assert!(connect("home", "22", " ").server().is_err());
        assert!(connect("home", "0", "jr").server().is_err());
        assert!(connect("home", "ssh", "jr").server().is_err());
    }

    #[test]
    fn only_the_password_errors_ask_for_it() {
        assert!(asks_for_password(&LoginError::NeedsPassword));
        assert!(asks_for_password(&LoginError::WrongPassword));
        assert!(!asks_for_password(&LoginError::Failed("no route".into())));
        assert!(!asks_for_password(&LoginError::UnknownHost { fingerprint: "x".into() }));
    }

    #[test]
    fn destinations() {
        let s = |h: &str, p, u: &str| Some(Server { host: h.into(), port: p, user: u.into() });
        assert_eq!(parse_destination("jr@home.lan"), s("home.lan", 22, "jr"));
        assert_eq!(parse_destination("jr@home.lan:2222"), s("home.lan", 2222, "jr"));
        assert_eq!(parse_destination("jr@[::1]:2222"), s("::1", 2222, "jr"));
        assert_eq!(parse_destination("jr@[::1]"), s("::1", 22, "jr"));
        assert_eq!(parse_destination("home.lan"), None);
        assert_eq!(parse_destination("jr@home:x"), None);
    }

    #[test]
    fn a_remote_argument_connects_at_once() {
        let c = Connect::new(true, Some("jr@home.lan:2222"));
        assert!(c.auto);
        assert_eq!((c.host_field.as_str(), c.port.as_str(), c.user.as_str()), ("home.lan", "2222", "jr"));
        assert!(!Connect::new(false, Some("jr@home")).auto, "only where the window works on a host");
    }
}
