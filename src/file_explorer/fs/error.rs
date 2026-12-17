//! Why a file operation (a listing, a copy, a rename, …) failed, here or on an ssh host. The
//! explorer shows it as text ([`Display`](std::fmt::Display)), and reacts to a host that
//! wants a password ([`FsError::NeedsLogin`]) by asking the app to offer a login.

use std::fmt;

use crate::remote::RemoteError;
use crate::remote::exec::ExecError;

/// Why a file operation failed.
#[derive(Debug)]
pub enum FsError {
    /// The file system here said no.
    Io(std::io::Error),
    /// The host wants a password nex's own connections can't type (the host's name).
    NeedsLogin(String),
    /// A script on the host didn't run to its end (no connection, a timeout, …).
    Exec(ExecError),
    /// The reason, as it's shown: a script's own, a name that can't be used, a name clash.
    Other(String),
    /// One of the above, said with what it happened to (`a.txt: …`, `Can't rename: …`).
    In(String, Box<FsError>),
}

impl FsError {
    /// This error, said as having happened to `what` (`"{what}: {self}"`).
    pub fn context(self, what: impl Into<String>) -> FsError {
        FsError::In(what.into(), Box::new(self))
    }

    /// The host wants a password: once wrapped in context too.
    pub fn needs_login(&self) -> bool {
        match self {
            FsError::NeedsLogin(_) => true,
            FsError::In(_, e) => e.needs_login(),
            _ => false,
        }
    }
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsError::Io(e) => write!(f, "{e}"),
            FsError::NeedsLogin(host) => write!(f, "nex can't log in to {host} without a password"),
            FsError::Exec(e) => write!(f, "{e}"),
            FsError::Other(s) => f.write_str(s),
            FsError::In(what, e) => write!(f, "{what}: {e}"),
        }
    }
}

impl std::error::Error for FsError {}

impl From<std::io::Error> for FsError {
    fn from(e: std::io::Error) -> Self {
        FsError::Io(e)
    }
}

impl From<ExecError> for FsError {
    fn from(e: ExecError) -> Self {
        FsError::Exec(e)
    }
}

impl From<RemoteError> for FsError {
    fn from(e: RemoteError) -> Self {
        FsError::Exec(e.into())
    }
}

impl From<String> for FsError {
    fn from(s: String) -> Self {
        FsError::Other(s)
    }
}

impl From<&str> for FsError {
    fn from(s: &str) -> Self {
        FsError::Other(s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_it_happened_to() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "gone");
        assert_eq!(FsError::from(io).context("a.txt").to_string(), "a.txt: gone");
        assert_eq!(FsError::from("“b” already exists").to_string(), "“b” already exists");
        assert_eq!(FsError::Exec(ExecError::Timeout).context("Can't rename").to_string(), "Can't rename: The host took too long to answer");
    }

    #[test]
    fn login_refusals() {
        let e = FsError::NeedsLogin("box".into());
        assert_eq!(e.to_string(), "nex can't log in to box without a password");
        assert!(e.needs_login() && e.context("x").needs_login());
        assert!(!FsError::from("no").needs_login());
    }
}
