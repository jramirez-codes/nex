//! What the window keeps up with in the background: terminal output, process names, the
//! config file, and handing freed memory back to the OS.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::config;
use crate::jobs::Job;
use crate::pane::PaneId;
use crate::platform::ProcInfo;
use crate::terminal::Terminal;

use crate::app::App;
use crate::app::actions::Action;
use crate::app::attention::flag_in_taskbar;
use crate::app::workspace::panes::Pane;

/// How often process names, working directories and file listings are refreshed.
pub(in crate::app) const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(750);
/// How often the terminals in tabs that aren't shown have their process info refreshed.
pub(in crate::app) const HIDDEN_POLL_INTERVAL: Duration = Duration::from_secs(3);
/// How soon to look again at a terminal whose command is still to be typed in.
const PENDING_COMMAND_INTERVAL: Duration = Duration::from_millis(100);
/// How long after startup or a font change freed memory is handed back to the OS.
pub(in crate::app) const TRIM_HEAP_DELAY: Duration = Duration::from_millis(500);

/// When the frame loop's periodic work is next due.
pub(in crate::app) struct Timers {
    /// When process names, working directories and file listings were last refreshed.
    pub(in crate::app) last_proc_poll: Instant,
    /// Whether the window keeps asking to repaint for the next poll. Activity arms it; a poll
    /// that found nothing to follow disarms it, and the window then sleeps until something
    /// happens (see [`stays_armed`]).
    pub(in crate::app) poll_armed: bool,
    /// This frame saw input, PTY output or a request: it arms the poll if it falls between
    /// two (set by `update` before `poll_background`).
    pub(in crate::app) frame_active: bool,
    /// Set by the `nex-config-watch` thread when the config file changed: the next frame
    /// polls at once, so the reload doesn't wait for input.
    pub(in crate::app) config_changed: Arc<AtomicBool>,
    /// When the terminals in tabs that aren't shown were last refreshed.
    pub(in crate::app) hidden_polled: Instant,
    /// The process poll's read of the terminals' shells (pane, shell pid, the terminal's
    /// process stamp when the read started, what it runs), on its own thread: `/proc` is
    /// never read on the UI thread. A result for a pid that is no longer the pane's, or
    /// older than a refresh applied since it started, is dropped.
    pub(in crate::app) proc_reads: Job<Vec<(PaneId, u32, u64, ProcInfo)>>,
    /// When to hand memory freed during startup (font loading) back to the OS; `None` once done.
    pub(in crate::app) trim_heap_at: Option<Instant>,
    /// Modification time of the config file when it was last read; a change triggers a reload.
    pub(in crate::app) config_mtime: Option<SystemTime>,
    /// The config's warnings are still to be shown: on the first frame, so the toast's clock
    /// starts once the window is up, not during a slow start.
    pub(in crate::app) config_warnings_due: bool,
}

impl Timers {
    /// The timers of a window starting now; the config file is watched from here on.
    pub(in crate::app) fn new(ctx: &egui::Context) -> Self {
        let config_changed = Arc::new(AtomicBool::new(false));
        let config_mtime = config::modified();
        watch_config(ctx.clone(), config_mtime, config_changed.clone());
        Self {
            last_proc_poll: Instant::now(),
            poll_armed: true,
            frame_active: false,
            config_changed,
            hidden_polled: Instant::now(),
            proc_reads: Job::new(),
            trim_heap_at: Some(Instant::now() + TRIM_HEAP_DELAY),
            config_mtime,
            config_warnings_due: true,
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread read process info: the UI thread must stay at 0.
    pub(in crate::app) static PROC_READS_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Wake the window when the config file changes while nothing else is happening: an idle
/// window asks for no repaints, and the frame is what notices the new modification time and
/// reloads. A detached thread that does nothing else; it holds only the context.
/// `changed` is set before the wake, so the frame it brings runs the poll at once (see
/// `App::run_background`) rather than taking it for a frame with nothing to do.
fn watch_config(ctx: egui::Context, mut seen: Option<SystemTime>, changed: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new().name("nex-config-watch".into()).spawn(move || {
        loop {
            std::thread::sleep(PROCESS_POLL_INTERVAL);
            let now = config::modified();
            if now != seen {
                seen = now;
                changed.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        }
    });
}

/// What the frame loop does about the process poll, `since` the last one: how long until it
/// is due, or `None` when it is due now.
fn poll_wait(since: Duration) -> Option<Duration> {
    (since <= PROCESS_POLL_INTERVAL).then(|| PROCESS_POLL_INTERVAL.saturating_sub(since))
}

/// A shell for the process poll to read: its pane, pid, the terminal's process stamp, and what
/// the terminal last found (to tell whether the read changes anything).
type Shell = (PaneId, u32, u64, ProcInfo);

/// Read what each shell runs (`platform::proc_info`), on the thread of the process poll.
/// `changed` is set when a read differs from what its terminal shows, before the job wakes the
/// window ([`WakeIfChanged`]).
fn read_processes(shells: Vec<Shell>, changed: &AtomicBool) -> Vec<(PaneId, u32, u64, ProcInfo)> {
    #[cfg(test)]
    PROC_READS_HERE.with(|n| n.set(n.get() + 1));
    shells
        .into_iter()
        .map(|(id, pid, stamp, seen)| {
            let read = crate::platform::proc_info(pid);
            if crate::terminal::process_info_differs(&seen, &read) {
                changed.store(true, Ordering::Relaxed);
            }
            (id, pid, stamp, read)
        })
        .collect()
}

/// Wakes the window for a process read only when it found something new: a read that changes
/// nothing waits for the next frame, so a poll on an idle window costs no frame of its own.
struct WakeIfChanged {
    ctx: egui::Context,
    changed: Arc<AtomicBool>,
}

impl crate::jobs::Wake for WakeIfChanged {
    fn wake(&self) {
        if self.changed.load(Ordering::Relaxed) {
            self.ctx.request_repaint();
        }
    }
}

/// Whether the window keeps polling after a poll: it found a change (a config reload, or a
/// process read applied in the same frame that changed something), a Files or Changes pane
/// is on screen (they refresh on their own intervals), a terminal runs an agent (agents change
/// state without nex's input) or terminals were skipped: hidden ones (they are polled within
/// [`HIDDEN_POLL_INTERVAL`]), or all of them while the last read was still out.
fn stays_armed(changed: bool, listing_shown: bool, agent_pane: bool, skipped: bool) -> bool {
    changed || listing_shown || agent_pane || skipped
}

/// For a frame between polls: whether the poll is armed after it (`active` frames, ones that
/// saw input, output or a change, arm it) and the repaint to ask for, `left` before the poll.
fn between_polls(armed: bool, active: bool, left: Duration) -> (bool, Option<Duration>) {
    let armed = armed || active;
    (armed, armed.then_some(left))
}

impl App {
    /// Read PTY events; panes whose shell exited are closed (like Ghostty).
    pub(in crate::app) fn poll_ptys(&mut self, ctx: &egui::Context) {
        let mut exited = Vec::new();
        let mut alerted = false;
        let mut unsent = false;
        for (id, t) in self.panes.terminals_mut() {
            let had = t.attention;
            t.process_events(ctx, &self.cfg);
            alerted |= t.attention && !had;
            unsent |= t.take_unsent();
            if t.exited {
                exited.push(id);
            }
            if t.has_pending_command() {
                // Hidden panes may not repaint on output: keep checking until it's typed.
                ctx.request_repaint_after(PENDING_COMMAND_INTERVAL);
            }
        }
        if unsent {
            self.toast_long(ctx, "Didn't run the code block: its terminal never got to a prompt.");
        }
        // A program wants input while nex is in the background: flag it in the dock/taskbar.
        if alerted && !ctx.input(|i| i.focused) {
            flag_in_taskbar(ctx);
        }
        for id in &exited {
            if self.exit_by_user(*id) {
                self.session.closed_by_user = true;
            } else {
                self.session.closed_by_user = false;
                self.session.session_suspended = true;
            }
        }
        for id in exited {
            self.close_pane(ctx, id);
        }
    }

    /// Once startup (or a font change) is over, give the memory it freed back to the OS: on a
    /// thread that waits until `trim_heap_at` (the trim is safe from any thread), so an idle
    /// window isn't woken for it.
    fn trim_heap_when_due(&mut self) {
        let Some(at) = self.timers.trim_heap_at.take() else { return };
        let trim = move || {
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            crate::platform::trim_heap();
        };
        if std::thread::Builder::new().name("nex-trim-heap".into()).spawn(trim).is_err() {
            crate::platform::trim_heap();
        }
    }

    /// Total PTY wakeups seen by every terminal: changes when output arrived.
    pub(in crate::app) fn output_generation(&self) -> u64 {
        self.panes.terminals().map(|(_, t)| t.generation).sum()
    }

    /// The background's turn in a frame: the poll when it is due, the project notes, and the
    /// heap trim.
    pub(in crate::app) fn run_background(&mut self, ctx: &egui::Context) {
        if self.timers.config_changed.swap(false, Ordering::Relaxed) {
            // The config file changed: poll now, which notices it and reloads.
            self.timers.last_proc_poll = Instant::now().checked_sub(PROCESS_POLL_INTERVAL * 2).unwrap_or(self.timers.last_proc_poll);
        }
        if let Some(after) = self.poll_background(ctx) {
            ctx.request_repaint_after(after);
        }
        self.poll_project_notes(ctx);
        self.trim_heap_when_due();
    }

    /// Every so often: refresh process names / cwds, re-read stale file listings, and reload
    /// the config if its file changed. Agents on ssh hosts are caught up with as soon as their
    /// watch hears something: that wakes the window, and waiting for the next poll would add
    /// up to a second; the same goes for the local agents' files once their job answers.
    ///
    /// The window repaints for the poll only while it is armed: activity (`active`: input,
    /// PTY output, a request) arms it, and a poll that changed nothing, with no Files or
    /// Changes pane shown and no agent pane, disarms it, so an idle window does no work (see
    /// [`stays_armed`]). Terminals in the shown tab are refreshed every poll, the others once
    /// per [`HIDDEN_POLL_INTERVAL`]. Whatever changed marks the session dirty for the autosave.
    ///
    /// Returns when the window should repaint for the next poll, `None` to sleep until
    /// something happens.
    pub(in crate::app) fn poll_background(&mut self, ctx: &egui::Context) -> Option<Duration> {
        // A process read that came in and changed something: it keeps the poll armed, also
        // through a poll that comes due in this same frame.
        let read_changed = self.apply_process_reads(ctx);
        let active = std::mem::take(&mut self.timers.frame_active);
        if let Some(left) = poll_wait(self.timers.last_proc_poll.elapsed()) {
            let answered = self.agents.local_reads.take_answer();
            if self.ssh.remote_hosts.take_heard() {
                self.track_agents();
            } else if answered {
                self.retrack_agents();
            }
            let (armed, repaint) = between_polls(self.timers.poll_armed, active, left);
            self.timers.poll_armed = armed;
            return repaint;
        }
        self.ssh.remote_hosts.take_heard();
        self.timers.last_proc_poll = Instant::now();
        let mut changed = read_changed;
        let mtime = config::modified();
        if mtime != self.timers.config_mtime {
            self.pending.push(Action::ReloadConfig);
            changed = true;
        }
        let shown = self.cur_tab().map(|t| t.root.panes()).unwrap_or_default();
        let shells_skipped = self.read_shells(ctx, &shown);
        // Only Files and Changes panes on screen keep asking.
        let mut listing_shown = false;
        for id in shown {
            listing_shown |= self.panes.get_mut(id).is_some_and(Pane::refresh_if_stale);
        }
        self.track_agents();
        self.watch_project_notes(ctx);
        let ids: Vec<PaneId> = self.panes.terminals().map(|(id, _)| id).collect();
        let agent_pane = ids.into_iter().any(|id| self.is_agent_pane(id));
        // An agent's resume id can change (a new conversation) with nothing else changing:
        // while one runs, every poll's autosave looks (the reads happen on its thread).
        if changed || agent_pane {
            self.mark_session_dirty();
        }
        self.autosave_session();
        // A change the autosave couldn't take yet (one was still being written) waits for the
        // next poll.
        let unsaved = self.session.dirty && self.keeps_session();
        self.timers.poll_armed = stays_armed(changed || unsaved, listing_shown, agent_pane, shells_skipped);
        self.timers.poll_armed.then_some(PROCESS_POLL_INTERVAL)
    }

    /// Hand a finished process read to its terminals. Returns whether any of them shows
    /// something new.
    fn apply_process_reads(&mut self, ctx: &egui::Context) -> bool {
        let Some(read) = self.timers.proc_reads.poll() else { return false };
        let mut any = false;
        for (id, pid, stamp, info) in read {
            let Some(t) = self.panes.terminal_mut(id) else { continue };
            if t.pid() != Some(pid) || t.process_stamp() != stamp {
                continue;
            }
            let state = |t: &Terminal| (t.title().to_string(), t.process.clone(), t.cwd.clone(), t.running_command(|_, _| None));
            let before = state(t);
            t.apply_process_info(info);
            any |= before != state(t);
        }
        if any {
            self.mark_session_dirty();
            self.timers.poll_armed = true;
            ctx.request_repaint();
        }
        any
    }

    /// Start reading what the `shown` terminals run, and the hidden ones when they are due.
    /// Returns whether any terminal was left for a later poll.
    fn read_shells(&mut self, ctx: &egui::Context, shown: &[PaneId]) -> bool {
        let hidden_due = self.timers.hidden_polled.elapsed() >= HIDDEN_POLL_INTERVAL;
        let mut hidden_skipped = false;
        let mut shells = Vec::new();
        for (id, t) in self.panes.terminals_mut() {
            if !hidden_due && !shown.contains(&id) {
                hidden_skipped = true;
                continue;
            }
            if let Some(pid) = t.pid() {
                shells.push((id, pid, t.process_stamp(), t.process_info()));
            }
        }
        // A read still running is not started again: the next poll will, so the poll stays
        // armed, and hidden tabs still count as due until a read of theirs starts.
        let read_waits = !shells.is_empty() && self.timers.proc_reads.running();
        if !shells.is_empty() && !read_waits {
            let changed = Arc::new(AtomicBool::new(false));
            let wake = WakeIfChanged { ctx: ctx.clone(), changed: changed.clone() };
            self.timers.proc_reads.start("nex-proc-poll", wake, move || read_processes(shells, &changed));
        }
        if hidden_due && !read_waits {
            self.timers.hidden_polled = Instant::now();
        }
        hidden_skipped || read_waits
    }
}

#[cfg(test)]
mod poll_tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// A read that finds what the terminal already shows wakes nothing (an idle window's poll
    /// costs no frame); one that finds something new wakes the window.
    #[test]
    fn a_process_read_wakes_the_window_only_for_a_change() {
        use crate::jobs::Wake;
        let me = std::process::id();
        let seen = crate::platform::proc_info(me);
        let changed = Arc::new(AtomicBool::new(false));
        read_processes(vec![(1, me, 0, seen)], &changed);
        assert!(!changed.load(Ordering::Relaxed), "the same answer counted as a change");
        read_processes(vec![(1, me, 0, ProcInfo::default())], &changed);
        assert!(changed.load(Ordering::Relaxed), "a new answer didn't count");

        let ctx = egui::Context::default();
        // A new context asks for a few passes of its own first.
        for _ in 0..5 {
            if !ctx.has_requested_repaint() && ctx.cumulative_pass_nr() > 0 {
                break;
            }
            let _ = ctx.run(egui::RawInput::default(), |_| {});
        }
        assert!(!ctx.has_requested_repaint(), "the context never settled");
        let quiet = Arc::new(AtomicBool::new(false));
        WakeIfChanged { ctx: ctx.clone(), changed: quiet }.wake();
        assert!(!ctx.has_requested_repaint(), "an unchanged read asked for a frame");
        WakeIfChanged { ctx: ctx.clone(), changed }.wake();
        assert!(ctx.has_requested_repaint());
    }

    #[test]
    fn the_poll_is_due_after_the_interval() {
        assert_eq!(poll_wait(MS(0)), Some(PROCESS_POLL_INTERVAL));
        assert_eq!(poll_wait(MS(250)), Some(MS(500)));
        assert_eq!(poll_wait(PROCESS_POLL_INTERVAL), Some(Duration::ZERO));
        assert_eq!(poll_wait(MS(751)), None);
    }

    #[test]
    fn the_poll_stays_armed_only_while_there_is_something_to_follow() {
        assert!(!stays_armed(false, false, false, false));
        assert!(stays_armed(true, false, false, false));
        assert!(stays_armed(false, true, false, false));
        assert!(stays_armed(false, false, true, false));
        assert!(stays_armed(false, false, false, true));
    }

    #[test]
    fn only_activity_arms_an_idle_window_between_polls() {
        assert_eq!(between_polls(false, false, MS(300)), (false, None));
        assert_eq!(between_polls(false, true, MS(300)), (true, Some(MS(300))));
        assert_eq!(between_polls(true, false, MS(300)), (true, Some(MS(300))));
    }
}
