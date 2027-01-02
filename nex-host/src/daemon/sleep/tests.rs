//! Sleeping and waking, with a fake `claude`: a shell script that writes a session file as
//! Claude Code does (idle, with a conversation id), keeps a helper of its own running in its
//! process group (as Claude Code keeps MCP servers), can leave a background shell running in
//! a group of its own (as a `run_in_background` command does), and writes down the command
//! lines it was run with and the lines typed into it.

use super::*;

#[test]
fn how_long_before_sleeping_is_read_leniently() {
    assert_eq!(crate::util::parse_duration("0"), Some(Duration::ZERO));
    assert_eq!(crate::util::parse_duration("90"), Some(Duration::from_secs(90)));
    assert_eq!(crate::util::parse_duration("30s"), Some(Duration::from_secs(30)));
    assert_eq!(crate::util::parse_duration(" 10m "), Some(Duration::from_secs(600)));
    assert_eq!(crate::util::parse_duration("1h"), Some(Duration::from_secs(3600)));
    assert_eq!(crate::util::parse_duration("soon"), None);
    assert_eq!(crate::util::parse_duration(&format!("{}h", u64::MAX)), None, "too long to count");
    assert_eq!(crate::util::parse_duration(""), None);
}

#[cfg(target_os = "linux")]
mod with_a_fake_claude {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::time::Instant;

    use nex_host::proto::{LimitedSpan, MessageKind, Payload, Session};

    use super::*;
    use crate::daemon::agent::Spec;
    use crate::daemon::broker::Filter;
    use crate::daemon::lifecycle::launch;
    use crate::daemon::mail::{Draft, post, type_in_waiting};
    use crate::daemon::testing::{env, kill_all, start, start_kind, state, wait_for};

    mod limits;
    mod names;

    /// How long these agents are idle before they sleep.
    const AFTER: Duration = Duration::from_millis(300);
    /// Waking takes a few seconds: wait up to fifteen.
    const WAKE: Duration = Duration::from_secs(15);
    const SESSION: &str = "0b9c5d1e-1111-2222-3333-444455556666";

    const SCRIPT: &str = r#"#!/bin/sh
echo "$*" >> "$FAKE_DIR/argv"
# Resuming a conversation takes a while to load, with no session file meanwhile.
if [ -n "$FAKE_SLOW" ]; then case " $* " in *" --resume "*) sleep "$FAKE_SLOW";; esac; fi
# The folder's latest conversation may be another agent's.
if [ -n "$FAKE_LATEST" ]; then case " $* " in *" --continue "*) FAKE_SESSION=$FAKE_LATEST;; esac; fi
start=$(sed 's/.*) //' /proc/$$/stat | cut -d' ' -f20)
mkdir -p "$FAKE_DIR/home/sessions"
name=
if [ -e "$FAKE_DIR/name" ]; then name=",\"name\":\"$(cat "$FAKE_DIR/name")\""; fi
printf '{"pid":%s,"procStart":"%s","sessionId":"%s","status":"idle"%s}' "$$" "$start" "$FAKE_SESSION" "$name" > "$FAKE_DIR/home/sessions/$$.json"
# Its conversation's transcript (cwd `/` is project folder `-`), unless saving is off.
if [ -z "$FAKE_NO_SAVE" ]; then mkdir -p "$FAKE_DIR/home/projects/-" && : >> "$FAKE_DIR/home/projects/-/$FAKE_SESSION.jsonl"; fi
if [ -e "$FAKE_DIR/refuse-resume" ]; then
  case " $* " in *" --resume "*) exit 1;; esac
fi
if [ -e "$FAKE_DIR/refuse-wake" ]; then
  case " $* " in *" --resume "*|*" --continue "*) echo "no conversation found"; exit 1;; esac
fi
printf '\033]0;\342\234\263 idle\007'
sleep 600 &
if [ -n "$FAKE_BACKGROUND" ]; then setsid sleep "$FAKE_BACKGROUND" </dev/null >/dev/null 2>&1 & fi
if [ -n "$FAKE_ORPHAN" ] && [ ! -e "$FAKE_DIR/orphan" ]; then setsid sh -c 'sleep 60 & echo $! > "$FAKE_DIR/orphan"'; fi
echo ready
while read -r line; do
  echo "$line" >> "$FAKE_DIR/typed"
  # What it's told is a turn of its conversation, answered with what `answer` holds, if anything.
  if [ -e "$FAKE_DIR/answer" ]; then
    echo '{"type":"user","message":{"role":"user","content":"typed in"}}' >> "$FAKE_DIR/home/projects/-/$FAKE_SESSION.jsonl"
    cat "$FAKE_DIR/answer" >> "$FAKE_DIR/home/projects/-/$FAKE_SESSION.jsonl"
  fi
done
"#;

    /// A folder of its own for one test's fake, with the script in it as `claude`.
    struct Fake {
        dir: PathBuf,
    }

    impl Fake {
        fn new(test: &str) -> Fake {
            let dir = std::env::temp_dir().join(format!("nex-sleep-{}-{test}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let script = dir.join("claude");
            std::fs::write(&script, SCRIPT).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            Fake { dir }
        }

        /// Start it as agent `id`, its environment `extra` besides what it needs.
        fn start(&self, state: &Arc<State>, id: &str, parent: Option<&str>, extra: &[(&str, &str)]) -> Arc<Agent> {
            self.start_with(state, id, parent, extra, &[])
        }

        /// [`Fake::start`], spawned under `name` rather than its id.
        fn start_named(&self, state: &Arc<State>, id: &str, name: &str) -> Arc<Agent> {
            self.launch_as(state, id, name, None, &[], &[])
        }

        /// [`Fake::start`], with `flags` on its command line.
        fn start_with(&self, state: &Arc<State>, id: &str, parent: Option<&str>, extra: &[(&str, &str)], flags: &[&str]) -> Arc<Agent> {
            self.launch_as(state, id, id, parent, extra, flags)
        }

        fn launch_as(&self, state: &Arc<State>, id: &str, name: &str, parent: Option<&str>, extra: &[(&str, &str)], flags: &[&str]) -> Arc<Agent> {
            let mut env = env().unwrap();
            env.push(("FAKE_DIR".into(), self.dir.to_string_lossy().into_owned()));
            env.push(("FAKE_SESSION".into(), SESSION.into()));
            env.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
            let spec = Spec {
                argv: [
                    vec![self.dir.join("claude").to_string_lossy().into_owned()],
                    flags.iter().map(|f| f.to_string()).collect(),
                    vec!["do the thing".into()],
                ]
                .concat(),
                kind: Some("claude".into()),
                name: Some(name.into()),
                cwd: "/".into(),
                cols: 80,
                rows: 24,
                env: Some(env),
                parent: parent.map(str::to_string),
                role: None,
                cli_home: Some(self.dir.join("home")),
            };
            launch(state, id.into(), spec).expect("start the fake");
            let a = state.get(id).unwrap();
            wait_for("its session file", WAKE, || a.session(now_ms()).claude.is_some_and(|c| c.session_id.is_some()));
            a
        }

        /// The command lines it has been run with, the arguments after the program.
        fn runs(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("argv")).unwrap_or_default().lines().map(str::to_string).collect()
        }

        fn typed(&self) -> String {
            std::fs::read_to_string(self.dir.join("typed")).unwrap_or_default()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Whether `pid` is gone.
    fn gone(pid: u32) -> bool {
        !nex_host::sys::kill(pid as i32, 0)
    }

    /// Run the idle tick until `a` is asleep: its program ended, and it resting.
    fn sleep_it(state: &State, a: &Arc<Agent>) {
        let pid = a.pid();
        wait_for("it to sleep", WAKE, || {
            check(state, AFTER);
            a.resting() && gone(pid)
        });
    }

    /// Run the idle tick for a while, `a` staying awake.
    fn stays_awake(state: &State, a: &Agent, for_ms: u64) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(for_ms) {
            check(state, AFTER);
            assert!(!a.resting(), "it went to sleep");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn an_idle_agent_sleeps_only_once_detached() {
        let state = state();
        let fake = Fake::new("detached");
        let a = fake.start(&state, "a1", None, &[]);
        let (stream, _peer) = UnixStream::pair().unwrap();
        let tx = crate::daemon::pty::spawn_writer(stream);
        let token = state.next_token();
        a.attach(&tx, Vec::new(), token, 80, 24).expect("attached");
        stays_awake(&state, &a, 1000);
        a.detach(token);
        sleep_it(&state, &a);
        let s = a.session(now_ms());
        assert_eq!((s.status, s.exit), (Status::Sleeping, None));
        assert!(!a.exited());
        assert!(a.text(10).contains("ready"), "its last screen is kept");
        kill_all(&state);
    }

    #[test]
    fn attaching_wakes_it_resuming_its_conversation() {
        let state = state();
        let fake = Fake::new("attach");
        let a = fake.start(&state, "a1", None, &[]);
        sleep_it(&state, &a);
        let (mut client, server) = UnixStream::pair().unwrap();
        let serving = state.clone();
        std::thread::spawn(move || crate::daemon::serve::serve(&serving, server));
        client.write_all(b"{\"op\":\"attach\",\"id\":\"a1\",\"cols\":80,\"rows\":24}\n").unwrap();
        let mut reply = String::new();
        BufReader::new(client.try_clone().unwrap()).read_line(&mut reply).unwrap();
        assert!(reply.contains("\"ok\":true"), "{reply}");
        assert!(!a.resting());
        wait_for("it to run again", WAKE, || fake.runs().len() == 2);
        assert_eq!(fake.runs()[1], format!("--resume {SESSION}"), "the task isn't sent again");
        wait_for("it to be attached", WAKE, || a.session(now_ms()).attached);
        drop(client);
        kill_all(&state);
    }

    #[test]
    fn a_message_wakes_it_and_is_typed_in_once_it_is_ready() {
        let state = state();
        let fake = Fake::new("mail");
        let a = fake.start(&state, "a1", None, &[]);
        sleep_it(&state, &a);
        let draft = Draft { from: None, to: "a1".into(), kind: MessageKind::Note, payload: Payload::text("wake up") };
        let (_, notes) = post(&state, draft, false).unwrap();
        assert!(notes.iter().any(|n| n.contains("was asleep")), "{notes:?}");
        wait_for("it to be typed in", WAKE, || {
            type_in_waiting(&state);
            fake.typed().contains("wake up")
        });
        assert_eq!(fake.runs().len(), 2, "woken once");
        assert!(!a.resting() && !a.exited());
        kill_all(&state);
    }

    #[test]
    fn a_conversation_that_isnt_saved_never_sleeps() {
        // Claude Code started with saving off (CLAUDE_CODE_CHILD_SESSION) writes its session
        // file but no transcript: resuming would find nothing, so waking would end it.
        let state = state();
        let fake = Fake::new("nosave");
        let a = fake.start(&state, "a1", None, &[("FAKE_NO_SAVE", "1")]);
        stays_awake(&state, &a, 1500);
        assert_eq!(fake.runs().len(), 1);
        kill_all(&state);
    }

    #[test]
    fn a_resume_that_fails_continues_the_folders_latest() {
        let state = state();
        let fake = Fake::new("fallback");
        let a = fake.start(&state, "a1", None, &[]);
        sleep_it(&state, &a);
        std::fs::write(fake.dir.join("refuse-resume"), "").unwrap();
        a.wake().unwrap();
        wait_for("it to try again", WAKE, || fake.runs().len() == 3);
        assert_eq!(fake.runs()[1..], [format!("--resume {SESSION}"), "--continue".to_string()]);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!a.exited() && !a.resting(), "it runs, continued");
        kill_all(&state);
    }

    #[test]
    fn zero_never_sleeps() {
        let state = state();
        let fake = Fake::new("zero");
        let a = fake.start(&state, "a1", None, &[]);
        for _ in 0..10 {
            check(&state, Duration::ZERO);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!a.resting());
        assert_eq!(a.idle_since.load(Ordering::Relaxed), 0, "not even counted");
        kill_all(&state);
    }

    #[test]
    fn codex_and_shells_never_sleep() {
        let state = state();
        let codex = start_kind(&state, "c1", "codex", &["sleep", "30"], None, "codex");
        let shell = start_kind(&state, "s1", "sh", &["sleep", "30"], None, proto::SHELL_KIND);
        let plain = start(&state, "p1", "plain", &["sleep", "30"], None);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1000) {
            check(&state, AFTER);
            std::thread::sleep(Duration::from_millis(50));
        }
        for a in [codex, shell, plain] {
            assert!(!a.resting(), "{} slept", a.kind);
        }
        kill_all(&state);
    }

    #[test]
    fn a_command_line_resuming_would_cut_short_never_sleeps() {
        let state = state();
        let fake = Fake::new("flags");
        let kept = fake.start_with(&state, "a1", None, &[], &["--disallowedTools", "Bash(rm:*)", "--verbose"]);
        let unknown = fake.start_with(&state, "a2", None, &[], &["--brand-new-flag"]);
        let wrapper = start_kind(&state, "a3", "wrapped", &["sleep", "30"], None, "claude");
        let printing = Fake::new("flags-print");
        let print = printing.start_with(&state, "a4", None, &[], &["-p"]);
        assert!(!may_sleep(&print), "print mode: a one-off, never cut short");
        assert!(may_sleep(&kept), "a denylist carries over");
        assert!(!may_sleep(&unknown), "a flag it would drop");
        assert!(!may_sleep(&wrapper), "not Claude Code's command line");
        sleep_it(&state, &kept);
        kept.wake().unwrap();
        wait_for("it to run again", WAKE, || fake.runs().len() == 3);
        assert_eq!(fake.runs()[2], format!("--resume {SESSION} --disallowedTools Bash(rm:*) --verbose"));
        kill_all(&state);
    }

    #[test]
    fn a_terminal_held_open_from_outside_doesnt_keep_it_from_sleeping_or_waking() {
        let state = state();
        let fake = Fake::new("held");
        let a = fake.start(&state, "a1", None, &[("FAKE_ORPHAN", "1")]);
        wait_for("the orphan", WAKE, || fake.dir.join("orphan").exists());
        let orphan: libc::pid_t = std::fs::read_to_string(fake.dir.join("orphan")).unwrap().trim().parse().unwrap();
        assert!(!working(a.pid()), "it isn't the agent's any more");
        sleep_it(&state, &a);
        assert!(!gone(orphan as u32), "its terminal is still held open");
        a.wake().unwrap();
        wait_for("it to run again", WAKE, || fake.runs().len() == 2);
        // What the first program's reader sees from now on is nobody's business.
        nex_host::sys::kill(orphan, libc::SIGKILL);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!a.exited() && !a.resting(), "the woken one runs on");
        kill_all(&state);
    }

    #[test]
    fn killed_while_going_to_sleep_with_its_terminal_held_open_it_ends() {
        let state = state();
        let fake = Fake::new("killed-dozing");
        let a = fake.start(&state, "a1", None, &[("FAKE_ORPHAN", "1")]);
        wait_for("the orphan", WAKE, || fake.dir.join("orphan").exists());
        let orphan: libc::pid_t = std::fs::read_to_string(fake.dir.join("orphan")).unwrap().trim().parse().unwrap();
        assert!(a.doze(a.rest(now_ms()).unwrap()));
        a.kill();
        wait_for("it to end and be forgotten", WAKE, || a.exited() && state.get("a1").is_none());
        nex_host::sys::kill(orphan, libc::SIGKILL);
    }

    #[test]
    fn a_wake_that_fails_is_reported_with_the_screen_from_before() {
        let state = state();
        let fake = Fake::new("failed-wake");
        let a = fake.start(&state, "a1", None, &[]);
        sleep_it(&state, &a);
        std::fs::write(fake.dir.join("refuse-wake"), "").unwrap();
        a.wake().unwrap();
        wait_for("it to give up", WAKE, || a.exited());
        assert_eq!(fake.runs().len(), 3, "resumed, then continued");
        let words = a.last_words(15);
        assert!(words.contains("ready") && !words.contains("waking"), "{words}");
        kill_all(&state);
    }

    #[test]
    fn messages_wait_for_a_woken_agent_until_its_own_session_says_idle() {
        let state = state();
        let fake = Fake::new("settling");
        let a = fake.start(&state, "a1", None, &[("FAKE_SLOW", "2")]);
        wait_for("its idle-marked title", WAKE, || a.session(now_ms()).title.as_deref() == Some("\u{2733} idle"));
        sleep_it(&state, &a);
        a.wake().unwrap();
        // Loading: the last program's title is gone, and with no session file of its own yet
        // it isn't taken for idle.
        let s = a.session(now_ms());
        assert_eq!((s.title.as_deref(), s.claude.as_ref()), (None, None));
        assert!(a.settling(&s, now_ms()), "messages wait while it loads");
        let draft = Draft { from: None, to: "a1".into(), kind: MessageKind::Note, payload: Payload::text("hello") };
        let (_, notes) = post(&state, draft, false).unwrap();
        assert!(notes.iter().any(|n| n.contains("has just woken")), "{notes:?}");
        std::thread::sleep(Duration::from_millis(1000));
        type_in_waiting(&state);
        assert!(!fake.typed().contains("hello"), "not pasted into a resume still loading");
        wait_for("it to be typed in once it's loaded", WAKE, || {
            type_in_waiting(&state);
            fake.typed().contains("hello")
        });
        let s = a.session(now_ms());
        assert!(!a.settling(&s, now_ms()) && s.claude.is_some());
        // Once idle, a busy spell later doesn't hold messages; nor does it long after waking.
        let busy = Session { status: Status::Working, ..s.clone() };
        assert!(!a.settling(&busy, now_ms()));
        a.waking.store(true, Ordering::Relaxed);
        assert!(!a.settling(&busy, now_ms() + 61_000));
        kill_all(&state);
    }

    #[test]
    fn a_message_typed_in_starts_its_idle_time_over() {
        let state = state();
        let fake = Fake::new("typed");
        let a = fake.start(&state, "a1", None, &[]);
        a.idle_since.store(1, Ordering::Relaxed);
        a.type_in("hello".into(), false).unwrap();
        assert_eq!(a.idle_since.load(Ordering::Relaxed), 0);
        kill_all(&state);
    }

    #[test]
    fn work_running_in_the_background_keeps_it_awake_until_it_ends() {
        let state = state();
        let fake = Fake::new("background");
        let a = fake.start(&state, "a1", None, &[("FAKE_BACKGROUND", "2")]);
        assert!(working(a.pid()), "the background shell counts");
        stays_awake(&state, &a, 1200);
        wait_for("the background shell to end", WAKE, || !working(a.pid()));
        assert!(!a.resting());
        // Its idle time starts over once the work is done, and the helper in its own group
        // (an MCP server's place) doesn't count.
        sleep_it(&state, &a);
        kill_all(&state);
    }

    #[test]
    fn a_sleeping_agent_is_running_to_its_parent_pipelines_and_retiring() {
        let state = state();
        let fake = Fake::new("running");
        let parent = start(&state, "p1", "boss", &["sleep", "30"], None);
        let a = fake.start(&state, "c1", Some("p1"), &[]);
        let task = Draft { from: Some("p1".into()), to: "c1".into(), kind: MessageKind::Task, payload: Payload::text("do it") };
        post(&state, task, true).unwrap();
        sleep_it(&state, &a);
        // Pipelines and `ls` read the session: not exited, and idle to clients that don't
        // know sleeping.
        let s = a.session(now_ms());
        let line = serde_json::to_string(&s).unwrap();
        assert!(line.contains("\"status\":\"idle\"") && line.contains("\"sleeping\":true") && !line.contains("\"exit\""), "{line}");
        assert_eq!(serde_json::from_str::<Session>(&line).unwrap().status, Status::Sleeping);
        let filter = Filter { kind: Some(MessageKind::Done), ..Filter::default() };
        assert!(state.broker().take("p1", &filter, Duration::from_millis(300)).is_none(), "no report that it ended");
        assert!(state.peers().iter().any(|p| p.id == "c1" && !p.exited), "@children still finds it");
        assert!(!state.idle(), "a daemon with it asleep doesn't retire");
        // It still ends with its parent.
        parent.kill();
        wait_for("it to end with its parent", WAKE, || state.get("c1").is_none());
        assert!(a.exited());
        kill_all(&state);
    }
}
