//! Agents stopped by a usage limit: asleep until it resets, then continued once.

use super::*;
use crate::daemon::broker::Filter;
use crate::daemon::mail::Reminders;
use crate::daemon::sleep::Continuer;

/// What a continued agent is told, and nothing else says.
const CONTINUE: &str = "Your usage limit has reset";
const ANSWER: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"done"}]}}"#;
const PROMPT: &str = r#"{"type":"user","message":{"role":"user","content":"a prompt"}}"#;
/// What Claude Code's own timer submits.
const OWN_TIMER: &str =
    r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"Your claude.ai usage limit has reset. Continue the task."}}"#;

fn now_secs() -> u64 {
    now_ms() / 1000
}

/// Unix ms as Claude Code writes a time.
fn iso(ms: u64) -> String {
    let at = format!("@{}.{:03}", ms / 1000, ms % 1000);
    let out = std::process::Command::new("date").args(["-u", "-d", &at, "+%Y-%m-%dT%H:%M:%S.%3NZ"]).output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// The line a limit hit at `at` (unix ms) leaves, `resets` its `resetsAt` as JSON.
fn limit_line(at: u64, resets: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{}","isApiErrorMessage":true,"error":"rate_limit","apiError":"usage_limit_reached","quotaLimits":{{"status":"rejected","resetsAt":{resets},"rateLimitType":"five_hour"}},"message":{{"role":"assistant","content":[]}}}}"#,
        iso(at)
    )
}

impl Fake {
    /// Add `lines` to its conversation's transcript, with the bookkeeping that follows a turn.
    fn log(&self, lines: &[&str]) {
        self.log_in(SESSION, lines);
    }

    /// [`Fake::log`], for conversation `id`.
    fn log_in(&self, id: &str, lines: &[&str]) {
        let dir = self.dir.join("home/projects/-");
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{id}.jsonl"))).unwrap();
        for line in lines {
            writeln!(f, "{line}\n{{\"type\":\"cost-state\"}}\n{{\"type\":\"last-prompt\"}}").unwrap();
        }
    }

    /// It's stopped by a limit hit just now that resets in `secs`.
    fn limit_for(&self, secs: u64) {
        self.log(&[PROMPT, &limit_line(now_ms(), &(now_secs() + secs).to_string())]);
    }

    /// From now on, what it's told is answered with `line`.
    fn answers(&self, line: &str) {
        std::fs::write(self.dir.join("answer"), format!("{line}\n")).unwrap();
    }

    fn continuations(&self) -> usize {
        self.typed().matches(CONTINUE).count()
    }

    /// Its session file says it's `status`.
    fn says(&self, a: &Agent, status: &str) {
        let path = self.dir.join(format!("home/sessions/{}.json", a.pid()));
        let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        v["status"] = status.into();
        std::fs::write(&path, v.to_string()).unwrap();
        let want = if status == "busy" { Status::Working } else { Status::Idle };
        wait_for("its new status", WAKE, || a.session(now_ms()).status == want);
    }
}

/// A [`Continuer`] with short times: right after the reset, `own_timer` for Claude Code's own.
fn continuer(own_timer: Duration) -> Continuer {
    let mut c = Continuer::default();
    c.after_reset = Duration::ZERO;
    c.own_timer = own_timer;
    c.apart = Duration::ZERO;
    c
}

/// What the daemon's threads do, `c` for `ms`, until `done`. Whether it was.
fn tick(state: &Arc<State>, c: &mut Continuer, ms: u64, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        c.check(state);
        check(state, AFTER);
        type_in_waiting(state);
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn it_sleeps_while_limited_and_is_continued_once_after_the_reset() {
    let state = state();
    let fake = Fake::new("limit");
    let a = fake.start(&state, "a1", None, &[]);
    fake.answers(ANSWER);
    fake.limit_for(4);
    let resets = now_ms() + 3_000; // `limit_for` counts whole seconds.
    sleep_it(&state, &a);
    assert_eq!(a.session(now_ms()).limited.len(), 1, "it says it's limited, asleep");
    assert!(a.session(now_ms()).limited[0].to.is_none());
    let mut c = continuer(Duration::ZERO);
    assert!(tick(&state, &mut c, 20_000, || fake.continuations() == 1), "it was never continued");
    assert!(now_ms() >= resets && a.launched() >= resets, "not before the reset");
    // And only once, through sleeping again (an ordinary idle sleep this time).
    assert!(!tick(&state, &mut c, 3_000, || fake.continuations() > 1));
    assert_eq!(fake.runs().len(), 2, "woken once");
    kill_all(&state);
}

#[test]
fn one_that_sleeps_before_claude_codes_timer_had_its_chance_is_continued() {
    // Sleeping ends the timer. (With a suspend in between, see `to_continue`'s test.)
    let state = state();
    let fake = Fake::new("limit-past");
    let a = fake.start(&state, "a1", None, &[]);
    fake.answers(ANSWER);
    fake.limit_for(1);
    std::thread::sleep(Duration::from_millis(1_200));
    sleep_it(&state, &a);
    let mut c = continuer(Duration::ZERO);
    assert!(tick(&state, &mut c, 20_000, || fake.continuations() == 1));
    kill_all(&state);
}

#[test]
fn a_limit_that_had_reset_before_it_was_started_is_not_acted_on() {
    // An old conversation, opened again to look at.
    let state = state();
    let fake = Fake::new("limit-old");
    fake.log(&[PROMPT, &limit_line(now_ms() - 3_600_000, &(now_secs() - 5).to_string())]);
    let a = fake.start(&state, "a1", None, &[]);
    sleep_it(&state, &a);
    assert_eq!(a.held(), None);
    assert!(!tick(&state, &mut continuer(Duration::ZERO), 2_000, || !a.resting()));
    assert_eq!(fake.runs().len(), 1);
    kill_all(&state);
}

#[test]
fn one_restored_while_limited_is_continued() {
    let state = state();
    let fake = Fake::new("limit-restored");
    fake.log(&[PROMPT, &limit_line(now_ms() - 3_600_000, &(now_secs() + 4).to_string())]);
    fake.answers(ANSWER);
    let a = fake.start(&state, "a1", None, &[]);
    sleep_it(&state, &a);
    assert!(a.held().is_some());
    assert!(tick(&state, &mut continuer(Duration::ZERO), 20_000, || fake.continuations() == 1));
    kill_all(&state);
}

#[test]
fn one_waiting_for_a_message_is_told_only_that_way() {
    let state = state();
    let fake = Fake::new("limit-recv");
    let a = fake.start(&state, "a1", None, &[]);
    fake.limit_for(1);
    sleep_it(&state, &a);
    let got = std::thread::scope(|s| {
        let recv = s.spawn(|| state.broker().take("a1", &Filter::default(), Duration::from_secs(20)));
        assert!(tick(&state, &mut continuer(Duration::ZERO), 20_000, || a.held().is_none()));
        recv.join().unwrap()
    });
    assert!(got.is_some_and(|m| nex_host::proto::render(&m).contains(CONTINUE)));
    assert!(!tick(&state, &mut continuer(Duration::ZERO), 1_000, || fake.continuations() > 0));
    kill_all(&state);
}

#[test]
fn one_carried_on_elsewhere_while_it_slept_is_not_woken() {
    let state = state();
    let fake = Fake::new("limit-elsewhere");
    let a = fake.start(&state, "a1", None, &[]);
    fake.limit_for(1);
    sleep_it(&state, &a);
    assert!(a.held().is_some());
    fake.log(&[PROMPT, ANSWER]);
    assert!(!tick(&state, &mut continuer(Duration::ZERO), 3_000, || !a.resting()));
    assert_eq!((a.held(), fake.runs().len()), (None, 1));
    kill_all(&state);
}

/// The folder's latest conversation, another agent's.
const OTHER: &str = "0b9c5d1e-9999-2222-3333-444455556666";

#[test]
fn sleeping_in_another_conversation_isnt_being_held_for_it() {
    let state = state();
    let fake = Fake::new("limit-other-sleep");
    let a = fake.start(&state, "a1", None, &[("FAKE_LATEST", OTHER)]);
    fake.limit_for(3600);
    fake.log_in(OTHER, &[PROMPT, &limit_line(now_ms(), &(now_secs() + 3600).to_string())]);
    sleep_it(&state, &a);
    assert!(a.held().is_some());
    // Woken early, its own can't be resumed. However often it sleeps there, it isn't its own.
    std::fs::write(fake.dir.join("refuse-resume"), "").unwrap();
    for _ in 0..2 {
        a.wake().unwrap();
        wait_for("the other conversation", WAKE, || a.session(now_ms()).claude.and_then(|c| c.session_id).as_deref() == Some(OTHER));
        sleep_it(&state, &a);
        assert_eq!(a.held(), None);
    }
    kill_all(&state);
}

#[test]
fn another_conversation_is_never_continued() {
    // Its own can't be resumed, so it wakes in the folder's latest, limited just the same.
    let state = state();
    let fake = Fake::new("limit-other");
    let a = fake.start(&state, "a1", None, &[("FAKE_LATEST", OTHER)]);
    fake.limit_for(1);
    fake.log_in(OTHER, &[PROMPT, &limit_line(now_ms(), &(now_secs() + 1).to_string())]);
    sleep_it(&state, &a);
    std::fs::write(fake.dir.join("refuse-resume"), "").unwrap();
    let mut c = continuer(Duration::ZERO);
    assert!(tick(&state, &mut c, 20_000, || fake.runs().len() == 3 && a.held().is_none()));
    assert_eq!(a.session(now_ms()).claude.and_then(|c| c.session_id).as_deref(), Some(OTHER));
    assert!(!tick(&state, &mut c, 1_000, || fake.typed().contains(CONTINUE)));
    kill_all(&state);
}

#[test]
fn an_ordinary_idle_sleeper_is_never_woken() {
    let state = state();
    let fake = Fake::new("limit-idle");
    let a = fake.start(&state, "a1", None, &[]);
    // It hit a limit once, and has carried on since.
    let now = now_secs();
    fake.log(&[&limit_line(now_ms(), &(now + 1).to_string()), PROMPT, ANSWER]);
    sleep_it(&state, &a);
    assert_eq!(a.held(), None);
    assert!(!tick(&state, &mut continuer(Duration::ZERO), 1_500, || !a.resting()));
    assert_eq!((fake.runs().len(), fake.typed()), (1, String::new()));
    kill_all(&state);
}

#[test]
fn without_a_usable_reset_time_it_is_left_asleep() {
    let state = state();
    for (i, resets) in ["null", "0", "-5", "\"soon\"", &now_ms().to_string()].iter().enumerate() {
        let fake = Fake::new(&format!("limit-odd-{i}"));
        let a = fake.start(&state, &format!("a{i}"), None, &[]);
        fake.log(&[PROMPT, &limit_line(now_ms(), resets)]);
        sleep_it(&state, &a);
        assert_eq!(a.held(), None, "{resets}");
        assert!(!tick(&state, &mut continuer(Duration::ZERO), 500, || !a.resting()), "{resets}");
        assert_eq!(fake.runs().len(), 1, "{resets}");
        a.kill();
    }
    kill_all(&state);
}

#[test]
fn one_woken_early_that_moved_on_is_not_continued() {
    let state = state();
    let fake = Fake::new("limit-moved");
    let a = fake.start(&state, "a1", None, &[]);
    fake.limit_for(3);
    sleep_it(&state, &a);
    a.wake().unwrap();
    fake.log(&[PROMPT, ANSWER]);
    let mut c = continuer(Duration::ZERO);
    assert!(!tick(&state, &mut c, 7_000, || fake.typed().contains(CONTINUE)));
    assert_eq!(a.held(), None);
    assert_eq!(fake.runs().len(), 2, "only the early wake");
    kill_all(&state);
}

#[test]
fn one_woken_early_is_left_to_claude_codes_own_timer_first() {
    let state = state();
    let fake = Fake::new("limit-own");
    let a = fake.start(&state, "a1", None, &[]);
    fake.answers(ANSWER);
    fake.limit_for(3);
    sleep_it(&state, &a);
    a.wake().unwrap();
    // Awake all along: only the continuer's half of the tick.
    // The reset is within 3 s, and Claude Code gets 12 s from then: 5 s in is well between.
    let run = |c: &mut Continuer, ms: u64, continued: usize| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) && fake.continuations() < continued {
            c.check(&state);
            type_in_waiting(&state);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    run(&mut continuer(Duration::from_secs(12)), 5_000, 1);
    assert!(a.held().is_some_and(|h| h.passed.is_some()), "the reset has passed");
    assert_eq!(fake.continuations(), 0, "it's Claude Code's turn");
    fake.log(&[OWN_TIMER, ANSWER]);
    let mut c = continuer(Duration::ZERO);
    run(&mut c, 1_000, 1);
    assert_eq!((fake.continuations(), a.held()), (0, None), "Claude Code did it");

    // Had it not, the daemon would have.
    fake.limit_for(1);
    sleep_it(&state, &a);
    a.wake().unwrap();
    run(&mut c, 20_000, 1);
    assert_eq!(fake.continuations(), 1);
    run(&mut c, 1_000, 2);
    assert_eq!(fake.continuations(), 1, "once");
    kill_all(&state);
}

#[test]
fn one_limited_again_is_continued_at_the_later_reset() {
    let state = state();
    let fake = Fake::new("limit-again");
    let a = fake.start(&state, "a1", None, &[]);
    fake.answers(ANSWER);
    fake.limit_for(3);
    sleep_it(&state, &a);
    // Woken by a message, it hits the limit again, which now resets later.
    a.wake().unwrap();
    fake.limit_for(9);
    let later = now_ms() + 8_000;
    let mut c = continuer(Duration::ZERO);
    assert!(tick(&state, &mut c, 25_000, || fake.continuations() == 1));
    assert!(now_ms() >= later, "not at the first reset");
    assert!(!tick(&state, &mut c, 1_500, || fake.continuations() > 1));
    kill_all(&state);
}

#[test]
fn a_continuation_that_hits_the_next_limit_is_followed_by_another() {
    let state = state();
    let fake = Fake::new("limit-next");
    let a = fake.start(&state, "a1", None, &[]);
    fake.limit_for(1);
    sleep_it(&state, &a);
    let now = now_secs();
    fake.answers(&limit_line((now + 1) * 1000, &(now + 9).to_string()));
    let mut c = continuer(Duration::ZERO);
    assert!(tick(&state, &mut c, 20_000, || fake.continuations() == 1));
    // All of it typed in and answered, and asleep on the new limit.
    assert!(tick(&state, &mut c, 10_000, || a.resting() && a.held().is_some_and(|h| h.woken.is_none())));
    fake.answers(ANSWER);
    assert!(tick(&state, &mut c, 30_000, || fake.continuations() == 2), "continued at its new reset");
    assert!(now_secs() >= now + 9);
    kill_all(&state);
}

#[test]
fn one_killed_asleep_is_left_alone() {
    let state = state();
    let fake = Fake::new("limit-killed");
    let a = fake.start(&state, "a1", None, &[]);
    fake.limit_for(1);
    sleep_it(&state, &a);
    a.kill();
    assert!(!tick(&state, &mut continuer(Duration::ZERO), 2_500, || fake.runs().len() > 1));
    assert!(a.exited());
    kill_all(&state);
}

#[test]
fn agents_that_share_a_reset_are_woken_apart() {
    let state = state();
    let fakes: Vec<Fake> = (0..3).map(|i| Fake::new(&format!("limit-apart-{i}"))).collect();
    let agents: Vec<_> = fakes.iter().enumerate().map(|(i, f)| f.start(&state, &format!("a{i}"), None, &[])).collect();
    // All limited before the first tick, which may put any of them to sleep.
    for f in &fakes {
        f.answers(ANSWER);
        f.limit_for(1);
    }
    for a in &agents {
        sleep_it(&state, a);
    }
    let mut c = continuer(Duration::ZERO);
    c.apart = Duration::from_millis(1_500);
    assert!(tick(&state, &mut c, 30_000, || fakes.iter().all(|f| f.runs().len() == 2)));
    let mut woke: Vec<u64> = agents.iter().map(|a| a.launched()).collect();
    woke.sort_unstable();
    assert!(woke.windows(2).all(|w| w[1] - w[0] >= 1_400), "{woke:?}");
    assert!(tick(&state, &mut c, 20_000, || fakes.iter().all(|f| f.continuations() == 1)));
    kill_all(&state);
}

#[test]
fn one_woken_early_is_reminded_once_it_has_moved_on() {
    let state = state();
    start(&state, "p1", "boss", &["sleep", "60"], None);
    let fake = Fake::new("limit-early-reminder");
    let a = fake.start(&state, "c1", Some("p1"), &[]);
    let task = Draft { from: Some("p1".into()), to: "c1".into(), kind: MessageKind::Task, payload: Payload::text("do it") };
    post(&state, task, true).unwrap();
    wait_for("its task", WAKE, || fake.typed().contains("do it"));
    let reminders = || fake.typed().matches("stopped without reporting").count();
    let mut r = Reminders::new(Duration::from_millis(400));
    let mut run = |ms: u64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            r.check(&state);
            type_in_waiting(&state);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    fake.limit_for(7 * 24 * 3600);
    sleep_it(&state, &a);
    a.wake().unwrap();
    wait_for("its session", WAKE, || a.session(now_ms()).claude.is_some_and(|c| c.session_id.is_some()));
    // Only looking like it's working isn't moving on.
    fake.says(&a, "busy");
    run(300);
    fake.says(&a, "idle");
    run(2_000);
    assert_eq!((reminders(), a.held().is_some()), (0, true), "still limited");

    // It can work again, days before the reset, and stops without reporting.
    fake.log(&[PROMPT, ANSWER]);
    fake.says(&a, "busy");
    run(300);
    fake.says(&a, "idle");
    run(4_000);
    assert_eq!((reminders(), a.held()), (1, None));
    kill_all(&state);
}

#[test]
fn a_limited_agent_isnt_reminded_until_it_has_continued() {
    let state = state();
    start(&state, "p1", "boss", &["sleep", "60"], None);
    let fake = Fake::new("limit-reminder");
    let a = fake.start(&state, "c1", Some("p1"), &[]);
    let task = Draft { from: Some("p1".into()), to: "c1".into(), kind: MessageKind::Task, payload: Payload::text("do it") };
    post(&state, task, true).unwrap();
    wait_for("its task", WAKE, || fake.typed().contains("do it"));
    let reminders = || fake.typed().matches("stopped without reporting").count();
    let mut r = Reminders::new(Duration::from_millis(400));
    let mut run = |ms: u64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            r.check(&state);
            type_in_waiting(&state);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    fake.says(&a, "busy");
    run(300);
    fake.limit_for(3600);
    fake.says(&a, "idle");
    run(3_000);
    assert_eq!(reminders(), 0, "it would only hit the limit again");
    assert!(matches!(a.session(now_ms()).limited[..], [LimitedSpan { to: None, .. }]), "noticed without sleeping");

    // Another, whose reset passed an hour ago, as after a suspend: Claude Code hasn't had its
    // chance to continue it yet.
    fake.says(&a, "busy");
    run(300);
    fake.log(&[&limit_line(now_ms() - 7_200_000, &(now_secs() - 3600).to_string())]);
    fake.says(&a, "idle");
    run(2_000);
    assert_eq!(reminders(), 0, "it's about to be continued");

    // It has continued, and stopped without reporting: now it's reminded, once.
    fake.log(&[OWN_TIMER, ANSWER]);
    fake.says(&a, "busy");
    run(300);
    fake.says(&a, "idle");
    run(4_000);
    assert_eq!(reminders(), 1);
    assert!(a.session(now_ms()).limited[0].to.is_some(), "the wait is over");
    kill_all(&state);
}
