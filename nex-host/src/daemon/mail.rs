//! Messages: writing one, putting it in its recipients' mailboxes and typing it in (now, or
//! once the recipient can take it), and reminding agents that went quiet on a task.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nex_host::paths;
use nex_host::proto::{self, Message, MessageKind, Payload, Status, USER};

use crate::daemon::agent::Agent;
use crate::daemon::broker::{self, Posted};
use crate::daemon::log;
use crate::daemon::sleep::rouse;
use crate::daemon::state::State;
use crate::util::{first_line, now_ms};

/// How often messages waiting to be typed in are looked at.
const DELIVER_TICK: Duration = Duration::from_millis(400);
/// A program this new may not be reading its input yet: messages wait until it's older.
const STARTUP_MS: u64 = 2500;
/// How long a message waits for a CLI that loses early keys, once its screen takes pastes, to
/// say it is up too (one that never does has its titles turned off).
const UP_WITHIN_MS: u64 = 60_000;
/// How long the screen of a CLI with start-up dialogs (Claude Code) must have been still
/// before a message is typed in.
const SETTLE_MS: u64 = 500;
/// How long an agent may sit idle after working on a task without reporting before it's
/// reminded to (once per task).
const NUDGE_AFTER: Duration = Duration::from_secs(45);
/// Who reminders come from.
pub(super) const NEX: &str = "nex";

/// A message about to be sent.
pub(super) struct Draft {
    pub(super) from: Option<String>,
    pub(super) to: String,
    pub(super) kind: MessageKind,
    pub(super) payload: Payload,
}

/// A message from `from` to `to`, its body cut short (and the whole of it saved) if long.
pub(super) fn letter(state: &State, from: &str, from_name: &str, to: &str, to_name: &str, kind: MessageKind, payload: Payload) -> Message {
    let id = state.broker().next_id();
    let body = payload.body.as_str();
    let (short, cut) = proto::clip(body);
    let more = cut.and_then(|_| {
        let dir = paths::mail_dir()?;
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{id}.md"));
        std::fs::write(&path, body).ok()?;
        Some(paths::tilde(&path))
    });
    let (body, more_lines) = if more.is_some() { (short, cut) } else { (body.to_string(), None) };
    let re = payload.reply_to.as_deref().and_then(|r| state.broker().find(r)).map(|m| first_line(&m.payload.body));
    Message {
        id,
        from: from.into(),
        from_name: from_name.into(),
        to: to.into(),
        to_name: to_name.into(),
        kind,
        payload: Payload { body, ..payload },
        re,
        more,
        more_lines,
        sent: now_ms(),
    }
}

/// `send`: put the message in each recipient's mailbox and type it in. Returns the
/// message ids, and anything the sender should know (it's waiting to be typed in).
pub(super) fn post(state: &Arc<State>, d: Draft, force: bool) -> Result<(Vec<String>, Vec<String>), String> {
    let sender = d.from.as_deref().and_then(|f| state.get(f));
    let (from, from_name) = match &sender {
        Some(a) => (a.id.clone(), a.name.clone()),
        None if d.from.as_deref() == Some(NEX) => (NEX.to_string(), NEX.to_string()),
        None => (USER.to_string(), USER.to_string()),
    };
    let me = sender.as_ref().map(|a| a.id.clone());
    let task = me.as_deref().and_then(|m| state.broker().task(m));
    let to = broker::resolve(&state.peers(), me.as_deref(), task.as_ref().map(|t| t.from.as_str()), &d.to)?;
    // A report answers the task it's about.
    let reply_to = d.payload.reply_to.clone().or_else(|| (d.kind == MessageKind::Done).then(|| task.map(|t| t.id)).flatten());
    let payload = Payload { reply_to, ..d.payload };
    let mut ids = Vec::new();
    let mut notes = Vec::new();
    for to in to {
        let recipient = state.get(&to);
        let to_name = recipient.as_ref().map_or_else(|| to.clone(), |a| a.name.clone());
        let m = letter(state, &from, &from_name, &to, &to_name, d.kind, payload.clone());
        ids.push(m.id.clone());
        let rendered = proto::render(&m);
        if state.broker().post(m) == Posted::Taken {
            continue;
        }
        let Some(agent) = recipient else { continue };
        if agent.kind == proto::PIPELINE_KIND {
            continue;
        }
        let typed = if force || can_take(&agent) { agent.type_in(rendered, force) } else { Err(rendered) };
        match typed {
            Ok(()) => {}
            // Asleep (or it went to sleep just now): it's woken, and gets it once it's ready.
            Err(rendered) if agent.resting() => {
                notes.push(format!("{to_name} was asleep: it's waking, and gets this once it's ready."));
                state.queue(&agent.id, rendered);
                rouse(&agent);
            }
            Err(rendered) if just_woke(&agent) => {
                notes.push(format!("{to_name} has just woken: it gets this once it's ready."));
                state.queue(&agent.id, rendered);
            }
            Err(rendered) => {
                let why = if agent.session(now_ms()).status == Status::NeedsYou {
                    "is waiting for the user to answer something: it gets this as soon as it's free"
                } else if agent.asking() {
                    "may be asking the user something (or another window in its folder is): it gets this once that is answered"
                } else {
                    "isn't ready for input yet: it gets this once it is"
                };
                notes.push(format!("{to_name} {why} (--force to type it in now)."));
                state.queue(&agent.id, rendered);
            }
        }
    }
    Ok((ids, notes))
}

/// Whether a message can be typed in now: it has started up and isn't asking the user
/// something (typing into a yes/no prompt would answer it). Just woken, it must have got
/// back to idle too.
pub(super) fn can_take(a: &Agent) -> bool {
    let now = now_ms();
    let s = a.session(now);
    // A CLI's first screen may be a dialog (Claude Code's, see `Agent::session`): wait until
    // it has drawn one and stopped, so a slow start can't have the message answer it unseen.
    // `agent_kind`: a shell someone typed `claude` into gets the same wait. One whose program
    // says what it's doing says so when it asks: no need to wait for its spinners to stop.
    let cli = nex_host::clis::by_kind(s.agent_kind());
    let says = cli.is_some_and(|c| a.said(c).is_some());
    let dialogs = !says && cli.is_some_and(|c| !c.dialog_marks().is_empty());
    let settled = !dialogs || (s.last_output != 0 && now.saturating_sub(s.last_output) >= SETTLE_MS);
    let age = now.saturating_sub(a.launched());
    // A paste typed at a program that hasn't asked for bracketed ones yet would be lost.
    let up = !cli.is_some_and(|c| c.drops_early_input()) || (a.takes_paste() && (a.up() || age >= UP_WITHIN_MS));
    age >= STARTUP_MS && up && settled && s.status != Status::NeedsYou && !a.asking() && !a.settling(&s, now)
}

/// Whether `a` holds messages back because it has just woken (see `Agent::settling`).
fn just_woke(a: &Agent) -> bool {
    let now = now_ms();
    a.settling(&a.session(now), now)
}

/// Type in the messages that were waiting whose recipients can take them now, waking the
/// ones asleep; the rest wait on. One that has exited never gets them typed in (they stay in
/// its mailbox).
pub(super) fn type_in_waiting(state: &State) {
    let waiting = state.take_pending();
    let mut still = Vec::new();
    for (id, text) in waiting {
        match state.get(&id) {
            Some(a) if a.exited() => log(&format!("{} ({id}) has exited: a message for it stays in its mailbox, not typed in", a.name)),
            Some(a) if a.resting() => {
                rouse(&a);
                still.push((id, text));
            }
            Some(a) if can_take(&a) => {
                if let Err(text) = a.type_in(text, false) {
                    still.push((id, text));
                }
            }
            Some(_) => still.push((id, text)),
            None => {}
        }
    }
    state.requeue(still);
}

/// Type a note from nex-host into `a` if it can take one at this very moment, and record it
/// as sent. Whether it got it: it's never left waiting to be typed in later. As in [`post`],
/// one that waits for messages (`nex-host recv`) gets it that way only.
pub(super) fn type_now(state: &State, a: &Agent, body: &str) -> bool {
    if !can_take(a) {
        return false;
    }
    let m = letter(state, NEX, NEX, &a.id, &a.name, MessageKind::Note, Payload::text(body));
    let rendered = proto::render(&m);
    state.broker().post(m) == Posted::Taken || a.type_in(rendered, false).is_ok()
}

/// Type in the messages that were waiting, once their recipients can take them; remind
/// agents that went quiet without reporting.
pub(super) fn deliver_loop(state: &Arc<State>) {
    let mut reminders = Reminders::new(NUDGE_AFTER);
    loop {
        std::thread::sleep(DELIVER_TICK);
        type_in_waiting(state);
        reminders.check(state);
    }
}

/// Where an agent with an unreported task is with it.
struct Quiet {
    task: String,
    worked: bool,
    idle_since: Option<Instant>,
    nudged: bool,
    /// Its transcript has been read for a usage limit in this idle spell.
    looked: bool,
}

impl Quiet {
    fn new(task: &str) -> Self {
        Quiet { task: task.into(), worked: false, idle_since: None, nudged: false, looked: false }
    }
}

/// Reminds agents that went quiet without reporting on their task (once per task).
pub(super) struct Reminders {
    after: Duration,
    quiet: HashMap<String, Quiet>,
}

impl Reminders {
    pub(super) fn new(after: Duration) -> Self {
        Reminders { after, quiet: HashMap::new() }
    }

    pub(super) fn check(&mut self, state: &Arc<State>) {
        let agents = state.agents_where(|a| nex_host::clis::by_kind(&a.kind).is_some() && !a.exited());
        self.quiet.retain(|id, _| agents.iter().any(|a| a.id == *id));
        for a in agents {
            let Some(task) = state.broker().task(&a.id).filter(|t| !t.reported) else {
                self.quiet.remove(&a.id);
                continue;
            };
            let q = self.quiet.entry(a.id.clone()).or_insert_with(|| Quiet::new(&task.id));
            if q.task != task.id {
                *q = Quiet::new(&task.id);
            }
            let now = now_ms();
            let s = a.session(now);
            match s.status {
                Status::Working => {
                    q.worked = true;
                    q.idle_since = None;
                    a.carried_on();
                }
                Status::Idle => {
                    if q.idle_since.is_none() {
                        q.looked = false;
                    }
                    if q.idle_since.get_or_insert_with(Instant::now).elapsed() < self.after {
                        continue;
                    }
                    // Once a spell, so a transcript isn't read every tick.
                    if !q.looked {
                        q.looked = true;
                        if let Some(id) = s.claude.and_then(|c| c.session_id) {
                            a.look_at_limit(&id);
                        }
                    }
                    // One stopped by a usage limit can't report until that resets, and a
                    // reminder would take the place of telling it to continue.
                    if q.worked && !q.nudged && !a.stopped_by_limit() && a.held().is_none() {
                        q.nudged = true;
                        let body = format!(
                            "You've stopped without reporting on task {}. If it's finished, run nex-host done \"<what you did>\". If you're waiting for the user, ignore this.",
                            task.id
                        );
                        let draft = Draft { from: Some(NEX.into()), to: a.id.clone(), kind: MessageKind::Note, payload: Payload::text(body) };
                        let _ = post(state, draft, false);
                    }
                }
                _ => q.idle_since = None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::daemon::broker::Filter;
    use crate::daemon::testing::{WAIT, kill_all, start, start_kind, state, wait_for};

    fn draft(from: Option<&str>, to: &str, kind: MessageKind, body: &str) -> Draft {
        Draft { from: from.map(str::to_string), to: to.into(), kind, payload: Payload::text(body) }
    }

    #[test]
    fn a_letter_quotes_the_first_line_of_what_it_answers() {
        let state = state();
        let first = letter(&state, USER, USER, "a1", "dev", MessageKind::Note, Payload::text("\n  the question\nmore"));
        let first_id = first.id.clone();
        state.broker().post(first);
        let reply =
            letter(&state, "a1", "dev", USER, USER, MessageKind::Note, Payload { reply_to: Some(first_id.clone()), ..Payload::text("an answer") });
        assert_ne!(reply.id, first_id);
        assert_eq!(reply.re.as_deref(), Some("the question"));
        assert_eq!((reply.more, reply.more_lines), (None, None), "a short body is sent whole");
        assert_eq!(letter(&state, USER, USER, "a1", "dev", MessageKind::Note, Payload::text("x")).re, None);
    }

    #[test]
    fn a_message_for_the_user_waits_in_their_mailbox() {
        let state = state();
        let (ids, notes) = post(&state, draft(None, USER, MessageKind::Note, "hello"), false).unwrap();
        assert_eq!(ids.len(), 1);
        assert!(notes.is_empty());
        let m = state.broker().take(USER, &Filter::default(), Duration::ZERO).expect("in the user's mailbox");
        assert_eq!((m.id, m.from.as_str(), m.payload.body.as_str()), (ids[0].clone(), USER, "hello"));
        assert!(state.take_pending().is_empty());
    }

    #[test]
    fn an_unknown_recipient_is_an_error() {
        let state = state();
        assert!(post(&state, draft(None, "nobody", MessageKind::Note, "hi"), false).is_err());
        assert!(post(&state, draft(None, "@me", MessageKind::Note, "hi"), false).is_err());
    }

    #[test]
    fn an_agent_just_started_gets_its_message_once_it_can_take_it() {
        let state = state();
        let a = start(&state, "a1", "dev", &["sleep", "30"], None);
        assert!(!can_take(&a), "it has only just started");
        let (_, notes) = post(&state, draft(None, "dev", MessageKind::Note, "later"), false).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].starts_with("dev isn't ready for input yet"), "{}", notes[0]);
        let pending = state.take_pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0, "a1");
        assert!(pending[0].1.contains("later"));
        kill_all(&state);
    }

    /// OpenCode loses keys typed before it is up, and one that asks something keeps a message
    /// off its prompt even when the message was already on its way in.
    #[test]
    fn a_message_never_answers_opencode() {
        let state = state();
        // Reads a paste (its marks and `abc`), asks before the Enter, then stops asking.
        let script = r"p() { printf '\033]7501;state=%s:app=opencode\033\\' $1; }
            sleep 3; printf '\033]0;OC | x\007'; p idle; sleep 1; printf '\033[?2004hup\n'
            stty -icanon -echo min 1 time 0; dd bs=1 count=15 2>/dev/null; p blocked:id=s:title=eA==; echo asking
            sleep 2; stty min 0 time 5; n=$(dd bs=100 count=1 2>/dev/null | wc -c | tr -d ' '); echo during=$n
            stty min 1 time 0; p working:id=s:title=eA==; dd bs=1 count=1 2>/dev/null | od -c; echo end; sleep 30";
        let a = start_kind(&state, "a1", "dev", &["sh", "-c", script], None, "opencode");
        std::thread::sleep(Duration::from_millis(STARTUP_MS + 100));
        assert!(!can_take(&a), "it hasn't shown it is up");
        wait_for("its first word", WAIT, || a.up());
        assert!(!can_take(&a), "it doesn't take pastes yet");
        wait_for("it to be up", WAIT, || can_take(&a));
        a.type_in("abc".into(), false).expect("it's awake");
        wait_for("it to ask", WAIT, || a.text(20).contains("asking"));
        assert!(!can_take(&a), "it's asking");
        wait_for("its end", WAIT, || a.text(20).contains("end"));
        let screen = a.text(20);
        assert!(screen.contains("during=0"), "nothing was typed while it asked: {screen}");
        assert!(screen.contains(r"\r") || screen.contains(r"\n"), "Enter came once it had stopped asking: {screen}");
        kill_all(&state);
    }

    /// Typed into a shell, killed while it asks something, and the shell used again.
    #[test]
    fn opencode_in_a_shell_asks_only_while_it_runs() {
        let state = state();
        let script = r#"set -m; printf '\033]0;u@host: ~\007'
            bash -c 'printf "\033]7501;state=idle:app=opencode\033\\\\\033]0;OpenCode\007"
                printf "\033]7501;state=blocked:id=ses_1:app=opencode:title=TmV3IHNlc3Npb24gLSB4\033\\\\"
                exec -a opencode sh -c "sleep 60; :" --session ses_1'
            echo ended; sleep 60"#;
        let a = start_kind(&state, "a1", "sh", &["bash", "-c", script], None, proto::SHELL_KIND);
        wait_for("it to ask", WAIT, || a.session(now_ms()).status == Status::NeedsYou);
        assert_eq!(a.session(now_ms()).claude.and_then(|c| c.session_id).as_deref(), Some("ses_1"));
        assert!(a.asking() && !can_take(&a));
        let (pid, _) = crate::daemon::pty::foreground(&a.pty(), a.pid()).expect("it's in the foreground");
        nex_host::sys::kill_group(pid as i32, libc::SIGKILL);
        wait_for("it to end", WAIT, || a.text(20).contains("ended"));
        wait_for("the shell", WAIT, || !a.asking());
        assert_ne!(a.session(now_ms() + 60_000).status, Status::NeedsYou);
        kill_all(&state);
    }

    /// The prompt opens after a message was found fit to type in: it waits, one sent with
    /// `--force` goes ahead of it.
    #[test]
    fn a_prompt_that_opens_just_before_typing_holds_the_message() {
        let state = state();
        let script = r"p() { printf '\033]7501;state=%s:app=opencode\033\\' $1; }
            stty -icanon -echo min 1 time 0; printf '\033]0;OC | x\007\033[?2004h'; p idle; p blocked:id=s:title=eA==; echo asking
            dd bs=1 count=16 2>/dev/null | od -c; echo first; p working:id=s:title=eA==
            dd bs=1 count=15 2>/dev/null | od -c; echo second; sleep 30";
        let a = start_kind(&state, "a1", "dev", &["sh", "-c", script], None, "opencode");
        wait_for("it to ask", WAIT, || a.asking());
        a.type_in("abc".into(), false).expect("it's awake");
        std::thread::sleep(Duration::from_millis(600));
        assert!(!a.text(20).contains("first"), "nothing was typed: {}", a.text(20));
        a.type_in("xyz".into(), true).expect("it's awake");
        wait_for("both messages", WAIT, || a.text(20).contains("second"));
        let screen = a.text(20);
        assert!(screen.find("x   y   z") < screen.find("a   b   c") && screen.contains("x   y   z"), "the forced one first: {screen}");
        kill_all(&state);
    }

    #[test]
    fn force_types_it_in_now() {
        let state = state();
        let a = start(&state, "a1", "dev", &["sleep", "30"], None);
        let (_, notes) = post(&state, draft(None, "a1", MessageKind::Note, "now"), true).unwrap();
        assert!(notes.is_empty());
        assert!(state.take_pending().is_empty());
        assert_ne!(a.last_message.load(std::sync::atomic::Ordering::Relaxed), 0, "typed in");
        kill_all(&state);
    }

    #[test]
    fn a_waiting_recv_takes_it_instead_of_the_terminal() {
        let state = state();
        let a = start(&state, "a1", "dev", &["sleep", "30"], None);
        let taker = state.clone();
        let recv = std::thread::spawn(move || taker.broker().take("a1", &Filter::default(), Duration::from_secs(5)));
        wait_for("the recv to wait", WAIT, || state.broker().waiting());
        let (_, notes) = post(&state, draft(None, "dev", MessageKind::Note, "for recv"), false).unwrap();
        assert!(notes.is_empty());
        assert!(state.take_pending().is_empty());
        assert_eq!(recv.join().unwrap().map(|m| m.payload.body), Some("for recv".into()));
        assert_eq!(a.last_message.load(std::sync::atomic::Ordering::Relaxed), 0, "not typed in");
        kill_all(&state);
    }

    #[test]
    fn nothing_is_typed_into_a_pipeline() {
        let state = state();
        start_kind(&state, "pl", "flow", &["sleep", "30"], None, proto::PIPELINE_KIND);
        let (ids, notes) = post(&state, draft(None, "pl", MessageKind::Note, "hi"), false).unwrap();
        assert_eq!(ids.len(), 1);
        assert!(notes.is_empty());
        assert!(state.take_pending().is_empty());
        kill_all(&state);
    }

    #[test]
    fn a_report_answers_the_task_it_is_about() {
        let state = state();
        start(&state, "p1", "boss", &["sleep", "30"], None);
        start(&state, "c1", "helper", &["sleep", "30"], Some("p1"));
        let (task, _) = post(&state, draft(Some("p1"), "helper", MessageKind::Task, "do it"), false).unwrap();
        let t = state.broker().task("c1").expect("its task");
        assert_eq!((t.id.as_str(), t.from.as_str(), t.reported), (task[0].as_str(), "p1", false));
        post(&state, draft(Some("c1"), "@task", MessageKind::Done, "did it"), false).unwrap();
        assert!(state.broker().task("c1").unwrap().reported);
        let filter = Filter { kind: Some(MessageKind::Done), ..Filter::default() };
        let m = state.broker().take("p1", &filter, Duration::ZERO).expect("the report");
        assert_eq!((m.from.as_str(), m.from_name.as_str()), ("c1", "helper"));
        assert_eq!(m.payload.reply_to.as_deref(), Some(task[0].as_str()));
        assert_eq!(m.re.as_deref(), Some("do it"));
        kill_all(&state);
    }

    #[test]
    fn what_cant_be_typed_now_is_not_left_waiting() {
        let state = state();
        let a = start_kind(&state, "c1", "helper", &["sleep", "30"], None, "claude");
        assert!(!type_now(&state, &a, "go on"), "it has only just started");
        assert!(state.take_pending().is_empty());
        assert!(state.broker().take("c1", &Filter::default(), Duration::ZERO).is_none(), "nor recorded as sent");
        kill_all(&state);
    }

    #[test]
    fn a_quiet_agent_with_an_unreported_task_is_reminded_once() {
        let state = state();
        start(&state, "p1", "boss", &["sleep", "30"], None);
        // It prints, so it reads as working, then goes quiet.
        let a = start_kind(&state, "c1", "helper", &["sh", "-c", "echo working; exec sleep 30"], Some("p1"), "claude");
        post(&state, draft(Some("p1"), "helper", MessageKind::Task, "do it"), false).unwrap();
        let mut reminders = Reminders::new(Duration::from_millis(100));
        wait_for("it to work", WAIT, || a.session(now_ms()).status == Status::Working);
        reminders.check(&state);
        let notes = Filter { kind: Some(MessageKind::Note), ..Filter::default() };
        let reminded = || state.broker().take("c1", &notes, Duration::ZERO);
        assert!(reminded().is_none(), "not while it works");
        let mut first = None;
        wait_for("the reminder", WAIT, || {
            reminders.check(&state);
            first = reminded();
            first.is_some()
        });
        let first = first.unwrap();
        assert_eq!(first.from, NEX);
        assert!(first.payload.body.starts_with("You've stopped without reporting"));
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(150));
            reminders.check(&state);
        }
        assert!(reminded().is_none(), "once per task");
        kill_all(&state);
    }

    #[test]
    fn reminders_come_from_nex() {
        let state = state();
        start(&state, "a1", "dev", &["sleep", "30"], None);
        post(&state, draft(Some(NEX), USER, MessageKind::Note, "psst"), false).unwrap();
        let m = state.broker().take(USER, &Filter::default(), Duration::ZERO).unwrap();
        assert_eq!((m.from.as_str(), m.from_name.as_str()), (NEX, NEX));
        kill_all(&state);
    }
}
