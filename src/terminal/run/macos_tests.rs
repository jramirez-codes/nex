//! The check for a program reading the terminal, on macOS: there the shell is usually the
//! child of `login`, which is the pty's.

use std::time::{Duration, Instant};

use crate::config::Config;
use crate::terminal::run::holder;
use crate::terminal::{GridSize, Terminal};

/// An `ssh` that waits without touching the network, in the group of the `sh` that runs it.
const SSH: &str = "ssh -o ProxyCommand='sleep 60' example-host.invalid; :";

struct Pane {
    t: Terminal,
    ctx: egui::Context,
    cfg: Config,
}

impl Pane {
    /// A terminal running `command`, or the user's shell through `login`.
    fn new(command: Option<Vec<String>>) -> Pane {
        let cfg = Config::default();
        let ctx = egui::Context::default();
        let size = GridSize { cols: 80, lines: 24 };
        let t = Terminal::spawn(1, &cfg, command, None, size, (8, 16), &ctx).expect("a terminal");
        Pane { t, ctx, cfg }
    }

    /// Handle events until `seen`.
    fn until(&mut self, what: &str, seen: impl Fn(&Terminal) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !seen(&self.t) {
            assert!(Instant::now() < deadline, "never: {what}");
            std::thread::sleep(Duration::from_millis(50));
            self.t.process_events(&self.ctx, &self.cfg);
        }
    }
}

#[test]
fn a_plain_prompt_behind_login_has_nothing_reading_beside_it() {
    let mut p = Pane::new(None);
    // Startup files run programs of their own on the way to the prompt.
    p.until("a plain prompt", |t| t.generation > 0 && !holder::held(t.pid));
    assert_ne!(holder::shell_of(p.t.pid), Some(p.t.pid), "started through login");
}

#[test]
fn a_child_reading_the_terminal_is_found_behind_login() {
    let mut p = Pane::new(None);
    p.until("a prompt", |t| t.generation > 0 && !holder::held(t.pid));
    // As a startup file's `ssh` is: in the group of the shell it was started by.
    p.t.write(format!("exec /bin/sh -c \"{SSH}\"\r").into_bytes());
    p.until("ssh reading", |t| holder::held(t.pid));
}

#[test]
fn a_child_reading_the_terminal_is_found_without_login() {
    let mut p = Pane::new(Some(vec!["/bin/sh".into(), "-c".into(), SSH.into()]));
    assert_eq!(holder::shell_of(p.t.pid), Some(p.t.pid));
    p.until("ssh reading", |t| holder::held(t.pid));
}
