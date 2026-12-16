//! What nex-host's tests share, in the library so that its unit tests, the program's and the
//! end-to-end tests in `tests/` can all use it. Not for anything but tests.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::proto::{Message, MessageKind, Payload};

/// Wait up to `timeout` for `done`, checking every 20 ms; fail the test naming `what` if it
/// never is.
pub fn wait_for(what: &str, timeout: Duration, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < timeout, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// An empty folder of this test process's own: `nex-<name>-<pid>` in the temp folder.
pub fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nex-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("making a test folder");
    d
}

/// A message `id` of `kind` from `from` to `to` (each named as its id), with an empty payload.
pub fn msg(id: &str, from: &str, to: &str, kind: MessageKind) -> Message {
    Message {
        id: id.into(),
        from: from.into(),
        from_name: from.into(),
        to: to.into(),
        to_name: to.into(),
        kind,
        payload: Payload::default(),
        re: None,
        more: None,
        more_lines: None,
        sent: 0,
    }
}
