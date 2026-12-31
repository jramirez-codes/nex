//! An agent's session as `list` and `watch` report it: looked up from its CLI's files, its
//! foreground job and its screen, which is slow, so each agent keeps the last one for a short
//! while and every caller (`watch`, message delivery, the sleep tick) shares it.

use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use nex_host::clis::{self, Running};
use nex_host::proto::{self, Claude, Session, Status, SubAgent};

use crate::daemon::agent::{Agent, detect_kind};
use crate::daemon::pty;
use crate::util::{Locked, now_ms};

/// How long an agent's probe is reused.
const PROBE_TTL: Duration = Duration::from_millis(250);
/// How many lines at the bottom of the screen a start-up dialog fits in.
const DIALOG_LINES: usize = 40;

/// The slow part of an agent's session: what its CLI's files, its foreground job and its
/// screen say. Reused for [`PROBE_TTL`] while its program stays the same one, and, when its
/// screen was read for a dialog, until it next prints.
pub struct Probe {
    key: ProbeKey,
    at: Instant,
    /// When it was taken (unix ms), against its last output.
    at_ms: u64,
    /// Its screen was read for a dialog: anything it prints after may draw one.
    read_screen: bool,
    running: Option<String>,
    claude: Option<Claude>,
    subagents: Vec<SubAgent>,
    /// Its screen shows one of its CLI's dialog marks (see `AgentCli::dialog_marks`).
    dialog: bool,
}

/// What a probe is only good for: the same program, in the same phase.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ProbeKey {
    pid: u32,
    launched: u64,
    exit: Option<i32>,
    resting: bool,
}

/// An agent's last probe (see [`Probe`]).
pub type ProbeCache = Mutex<Option<Probe>>;

/// The name an agent's CLI last gave it, kept while the CLI can't say: asleep, its program
/// is gone, and waking, it hasn't said yet.
#[derive(Default)]
pub struct CliName {
    name: Option<String>,
    /// Which program gave it (see [`Agent::launched`]).
    launched: u64,
}

impl CliName {
    /// Take in what its CLI says now (`claude`), and give the name to list it under, if not
    /// the one it was spawned with.
    fn update(&mut self, key: ProbeKey, shell: bool, claude: Option<&Claude>) -> Option<String> {
        if let Some(name) = claude.and_then(|c| c.name.clone()) {
            *self = CliName { name: Some(name), launched: key.launched };
        } else if key.exit.is_some() || shell || (claude.is_some() && self.launched == key.launched) {
            // Ended, a shell whose agent may have quit, or the program that gave the name
            // no longer has one: back to the spawn name.
            self.name = None;
        }
        self.name.clone()
    }
}

impl Agent {
    /// The name its CLI gave it, as last listed (see [`CliName`]); reads nothing.
    pub fn shown_name(&self) -> Option<String> {
        self.cli_name.locked().name.clone()
    }

    /// The session as `list` and `watch` report it. What its CLI's files, foreground job and
    /// screen say may be up to [`PROBE_TTL`] old; the rest is as it is now.
    pub fn session(&self, now: u64) -> Session {
        // Held while probing, so callers at the same time wait for one probe. What the probe is
        // checked against is read under it, so a caller that waited sees what changed meanwhile.
        let mut cache = self.probe.locked();
        let (exit, resting) = self.exit_and_resting();
        let (title, bell) = self.title_and_bell();
        let key = ProbeKey { pid: self.pid(), launched: self.launched(), exit, resting };
        let last_output = self.last_output.load(Ordering::Relaxed);
        let probe = match cache.take() {
            // A dialog drawn since its screen was read must be seen at once: a message typed in
            // would answer it.
            Some(p) if p.key == key && p.at.elapsed() < PROBE_TTL && !(p.read_screen && last_output >= p.at_ms) => p,
            _ => self.take_probe(key),
        };
        let p = cache.insert(probe);
        let (running, claude, subagents, dialog) = (p.running.clone(), p.claude.clone(), p.subagents.clone(), p.dialog);
        // What its program says itself is as it is now, and beats looking at its screen.
        let said = clis::by_kind(running.as_deref().unwrap_or(&self.kind)).filter(|_| exit.is_none() && !resting).and_then(|c| self.said(c));
        let dialog = dialog && said.is_none();
        let claude = said.or(claude);
        // Still under the probe's lock: an older name can't be stored over a newer one.
        let name = self.cli_name.locked().update(key, self.kind == proto::SHELL_KIND, claude.as_ref()).unwrap_or_else(|| self.name.clone());
        drop(cache);
        let mut s = Session {
            id: self.id.clone(),
            kind: self.kind.clone(),
            name,
            cwd: self.cwd.clone(),
            argv: self.argv.clone(),
            pid: key.pid,
            started: self.started,
            title,
            bell,
            attached: self.attached.load(Ordering::Relaxed),
            last_output,
            last_input: self.last_input.load(Ordering::Relaxed),
            exit,
            claude,
            running,
            status: Status::Idle,
            parent: self.parent.clone(),
            role: self.role.clone(),
            last_message: self.last_message.load(Ordering::Relaxed),
            subagents,
            limited: self.limited(),
        };
        s.status = if resting && exit.is_none() { Status::Sleeping } else { s.compute_status(now) };
        // Without a session file to say so (before it reaches its prompt, and in versions that
        // don't write one), a CLI asking the user something may show it only on its screen
        // (Claude Code: trusting the folder, a new MCP server, a tool's permission). Typing a
        // message in would answer it (Enter takes the default: "No, exit" when trusting the
        // folder).
        if !matches!(s.status, Status::Exited | Status::Sleeping) && dialog {
            s.status = Status::NeedsYou;
        }
        s
    }

    /// Look up the slow part of its session (see [`Probe`]) for its program as `key` has it.
    fn take_probe(&self, key: ProbeKey) -> Probe {
        let ProbeKey { pid, exit, resting, .. } = key;
        // Timed from the start: what it reads is at least this old.
        let (at, at_ms) = (Instant::now(), now_ms());
        // A shell someone typed `claude` or `codex` into is that agent while it runs (the
        // shim skips shells nex-host already holds, so this is how those show up).
        let job = (self.kind == proto::SHELL_KIND && exit.is_none()).then(|| pty::foreground(&self.pty(), pid)).flatten();
        let running = job.as_ref().and_then(|(_, argv)| detect_kind(argv)).map(str::to_string);
        let agent_pid = match &job {
            Some((pid, _)) if running.is_some() => *pid,
            _ => pid,
        };
        // The same kind `Session::agent_kind` gives.
        let kind = running.as_deref().unwrap_or(&self.kind);
        // Asleep, its program is gone: nothing of it to look up.
        let cli = clis::by_kind(kind).filter(|_| exit.is_none() && !resting);
        let home = cli.and_then(|c| self.cli_home.clone().or_else(|| c.home()));
        let claude = cli.zip(home.as_deref()).and_then(|(c, h)| c.session(h, agent_pid, clis::proc_start(agent_pid).as_deref()));
        let me = Running { pid: agent_pid, cwd: &self.cwd, session: claude.as_ref() };
        let subagents = cli.zip(home.as_deref()).map(|(c, h)| c.subagents(h, &me, nex_host::subagents::now_ms())).unwrap_or_default();
        let marks = clis::by_kind(kind).map_or(&[][..], |c| c.dialog_marks());
        let says = cli.is_some_and(|c| self.said(c).is_some());
        let read_screen = exit.is_none() && !resting && claude.is_none() && !says && !marks.is_empty();
        let dialog = read_screen && shows_any(&self.text(DIALOG_LINES), marks);
        Probe { key, at, at_ms, read_screen, running, claude, subagents, dialog }
    }
}

/// Whether `screen` shows any of a CLI's [`dialog_marks`](nex_host::clis::AgentCli::dialog_marks).
fn shows_any(screen: &str, marks: &[&str]) -> bool {
    marks.iter().any(|m| screen.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::agent::Spec;
    use crate::daemon::lifecycle::launch;
    use crate::daemon::testing::{WAIT, env, kill_all, start, state, wait_for};

    #[test]
    fn sees_claude_start_up_dialogs() {
        let dialog = |screen: &str| shows_any(screen, clis::CLAUDE.dialog_marks());
        let trust = " Quick safety check: Is this a project you created or one you trust?\n\n ❯ No, exit\n   Yes, I trust this folder\n\n Enter to confirm · Esc to cancel";
        assert!(dialog(trust));
        assert!(dialog(" New MCP server found in .mcp.json: db\n ❯ Use this server\n Enter to confirm · Esc to cancel"));
        assert!(dialog(" Bash command\n Do you want to proceed?\n ❯ 1. Yes\n   3. No\n\n Esc to cancel · Tab to amend"));
        assert!(!dialog("✻ Reading files… (esc to interrupt)"));
        assert!(!dialog("╭──────╮\n│ > Try \"fix the tests\" │\n╰──────╯\n  ? for shortcuts"));
        assert!(!shows_any(trust, clis::CODEX.dialog_marks()), "Codex has none");
    }

    /// When `a`'s stored probe was taken.
    fn probed_at(a: &Agent) -> Instant {
        a.probe.locked().as_ref().expect("it has been probed").at
    }

    #[test]
    fn a_probe_is_reused_for_a_while() {
        let state = state();
        let a = start(&state, "a1", "x", &["sleep", "30"], None);
        // A stall longer than the TTL between the two calls would rightly probe again: retry.
        let reused = (0..5).any(|_| {
            a.session(now_ms());
            let first = probed_at(&a);
            a.session(now_ms());
            probed_at(&a) == first
        });
        assert!(reused);
        let old = Instant::now().checked_sub(PROBE_TTL * 2).expect("the clock has run that long");
        a.probe.locked().as_mut().expect("it has been probed").at = old;
        a.session(now_ms());
        assert!(probed_at(&a) > old);
        kill_all(&state);
    }

    #[test]
    fn cheap_fields_are_never_stale() {
        let state = state();
        let a = start(&state, "a1", "x", &["sleep", "30"], None);
        assert!(!a.session(now_ms()).attached);
        let (stream, _peer) = std::os::unix::net::UnixStream::pair().expect("a socket pair");
        let tx = pty::spawn_writer(stream);
        a.attach(&tx, Vec::new(), state.next_token(), 80, 24).expect("it can be attached");
        assert!(a.session(now_ms()).attached);
        kill_all(&state);
    }

    #[test]
    fn an_exit_is_seen_at_once() {
        let state = state();
        let a = start(&state, "a1", "x", &["sh", "-c", "sleep 0.2; exit 3"], None);
        a.session(now_ms());
        wait_for("it to exit", WAIT, || a.exited());
        let s = a.session(now_ms());
        assert_eq!(s.exit, Some(3));
        assert_eq!(s.status, Status::Exited);
        kill_all(&state);
    }

    #[test]
    fn exited_follows_a_kill() {
        let state = state();
        let a = start(&state, "a1", "x", &["sleep", "30"], None);
        assert!(!a.exited());
        a.kill();
        wait_for("it to be killed", WAIT, || a.exited());
        assert!(a.session(now_ms()).exit.is_some());
        kill_all(&state);
    }

    /// OpenCode 2 says what it's doing itself: that counts, not its screen or its output.
    #[test]
    fn what_a_program_says_of_itself_is_its_status() {
        let state = state();
        let mark = clis::OPENCODE.dialog_marks()[0];
        let script = format!(
            r"p() {{ printf '\033]7501;state=%s:app=opencode\033\\' $1; }}
            p idle; printf '\033]0;OC | x\007{mark}\n'; read a
            p working:id=ses_1:title=eA==; read a
            p blocked:id=ses_1:title=eA==; sleep 30"
        );
        let a = crate::daemon::testing::start_kind(&state, "a1", "x", &["sh", "-c", &script], None, "opencode");
        let is = |want| wait_for("its status", WAIT, || a.session(now_ms()).status == want);
        wait_for("its screen", WAIT, || a.text(DIALOG_LINES).contains(mark));
        is(Status::Idle);
        let next = || a.type_in("go".into(), false).expect("it's awake");
        next();
        is(Status::Working);
        assert_eq!(a.session(now_ms()).claude.and_then(|c| c.session_id).as_deref(), Some("ses_1"));
        next();
        is(Status::NeedsYou);
        kill_all(&state);
    }

    /// OpenCode 1 says nothing itself: each of its permission dialogs is seen on its screen.
    #[test]
    fn a_dialog_of_opencode_1_needs_you() {
        let state = state();
        let marks = ["△ Permission required", "△ Always allow", "△ Reject permission"];
        assert_eq!(clis::OPENCODE.dialog_marks(), marks);
        let asking = marks.map(|m| {
            let script = format!("printf '\\033]0;OC | x\\007  {m}\\n'; sleep 30");
            crate::daemon::testing::start_kind(&state, m, m, &["sh", "-c", &script], None, "opencode")
        });
        for a in &asking {
            wait_for("its dialog to be seen", WAIT, || a.session(now_ms()).status == Status::NeedsYou);
        }
        kill_all(&state);
    }

    #[test]
    fn a_dialog_on_screen_needs_you() {
        let home = std::env::temp_dir().join(format!("nex-host-{}-a_dialog_on_screen_needs_you", std::process::id()));
        std::fs::create_dir_all(&home).expect("make an empty CLI home");
        let state = state();
        let claude = |id: &str, says: &str| {
            let spec = Spec {
                argv: vec!["sh".into(), "-c".into(), format!("printf '{says}\\n'; sleep 30")],
                kind: Some("claude".into()),
                name: Some(id.into()),
                cwd: "/".into(),
                cols: 80,
                rows: 24,
                env: env(),
                parent: None,
                role: None,
                cli_home: Some(home.clone()),
            };
            launch(&state, id.into(), spec).expect("start a plain program");
            state.get(id).expect("it's on the list")
        };
        let asking = claude("a1", clis::CLAUDE.dialog_marks()[0]);
        wait_for("its dialog to be seen", WAIT, || asking.session(now_ms()).status == Status::NeedsYou);

        // Probed while it showed something else, the dialog it draws next is seen at once,
        // however fresh the probe.
        let late = claude("a3", &format!("ready\\n'; sleep 1.5; printf '{}", clis::CLAUDE.dialog_marks()[0]));
        wait_for("it to be ready", WAIT, || late.text(DIALOG_LINES).contains("ready"));
        assert_ne!(late.session(now_ms()).status, Status::NeedsYou);
        wait_for("its dialog", WAIT, || {
            late.probe.locked().as_mut().expect("it has been probed").at = Instant::now();
            late.text(DIALOG_LINES).contains(clis::CLAUDE.dialog_marks()[0])
        });
        late.probe.locked().as_mut().expect("it has been probed").at = Instant::now();
        assert_eq!(late.session(now_ms()).status, Status::NeedsYou);

        let started = Instant::now();
        let ready = claude("a2", "ready");
        wait_for("it to be ready", WAIT, || {
            assert_ne!(ready.session(now_ms()).status, Status::NeedsYou);
            ready.text(DIALOG_LINES).contains("ready") && started.elapsed() > Duration::from_millis(300)
        });
        assert_ne!(ready.session(now_ms()).status, Status::NeedsYou);

        kill_all(&state);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_clis_name_is_kept_while_it_cant_say() {
        let key = |launched, exit, resting| ProbeKey { pid: 1, launched, exit, resting };
        let says = |name: Option<&str>| Claude { name: name.map(Into::into), ..Claude::default() };
        let named = || {
            let mut n = CliName::default();
            assert_eq!(n.update(key(1, None, false), false, Some(&says(Some("one")))).as_deref(), Some("one"));
            n
        };
        assert_eq!(named().update(key(1, None, true), false, None).as_deref(), Some("one"), "asleep");
        assert_eq!(named().update(key(2, None, false), false, Some(&says(None))).as_deref(), Some("one"), "woken, not named yet");
        assert_eq!(named().update(key(2, None, false), false, Some(&says(Some("two")))).as_deref(), Some("two"));
        assert_eq!(named().update(key(1, None, false), false, Some(&says(None))), None, "its program dropped it");
        assert_eq!(named().update(key(1, None, false), true, None), None, "a shell");
        assert_eq!(named().update(key(1, Some(0), false), false, None), None, "ended");
    }
}
