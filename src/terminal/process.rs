//! What a terminal is running and where: the foreground process and its directory, the command
//! to run again on restore, and the ssh host and nex-host agent a pane shows.

use crate::platform;
use crate::terminal::Terminal;

impl Terminal {
    /// Update `process` and `cwd` from the shell's foreground process, so running `node`
    /// shows "node" rather than "bash".
    pub fn refresh_process_info(&mut self) {
        if self.remote.is_some() {
            // Nothing runs here to look at.
            return;
        }
        self.apply_process_info(platform::proc_info(self.pid));
    }

    /// The local shell's pid, for reading what it runs off the UI thread
    /// (`platform::proc_info`); `None` for a remote pane, where nothing runs here.
    pub fn pid(&self) -> Option<u32> {
        self.remote.is_none().then_some(self.pid)
    }

    /// How many process reads this terminal has applied: an off-thread read compares it with
    /// the value from when it started, to know whether something newer was applied since
    /// (a refresh on the UI thread), and drops its stale answer.
    pub fn process_stamp(&self) -> u64 {
        self.proc_stamp
    }

    /// What the last applied process read found, as [`platform::proc_info`] reports it: for an
    /// off-thread read to tell whether its answer changes anything ([`process_info_differs`]).
    pub fn process_info(&self) -> platform::ProcInfo {
        platform::ProcInfo { name: Some(self.process.clone()), cwd: self.cwd.clone(), argv: self.process_argv.clone(), job: self.job }
    }

    /// Take a process poll's result (`platform::proc_info` of [`pid`](Self::pid)): what
    /// [`refresh_process_info`](Self::refresh_process_info) does after reading it.
    pub fn apply_process_info(&mut self, info: platform::ProcInfo) {
        #[cfg(test)]
        {
            self.proc_polls += 1;
        }
        self.proc_stamp += 1;
        let mut changed = false;
        if let Some(name) = info.name {
            changed = name != self.process;
            self.process = name;
            self.process_argv = info.argv;
        }
        self.job = info.job;
        if let Some(cwd) = info.cwd
            && self.cwd.as_ref() != Some(&cwd)
        {
            self.cwd = Some(cwd);
            changed = true;
        }
        if changed {
            self.rebuild_title();
        }
    }

    /// [`refresh_process_info`](Self::refresh_process_info) for a title that just arrived,
    /// to know which process set it. A program redrawing its title (Claude Code's spinner,
    /// several times a second) is the one already seen, so the OS is asked for everything
    /// again only when the foreground job is another one, or for the first title, which can
    /// arrive before a poll has seen what the pty's child became.
    pub(super) fn refresh_process_info_for_title(&mut self) {
        if self.remote.is_some() {
            return;
        }
        if self.osc_title_owner.is_empty() || platform::foreground_job(self.pid) != self.job {
            self.refresh_process_info();
        }
    }

    /// The foreground job's pid and command line, as of the last process poll (`None` at the
    /// prompt).
    pub fn foreground_job(&self) -> Option<(u32, &[String])> {
        Some((self.job?, &self.process_argv))
    }

    /// What the shell is running, as of the last process poll, to run again when the session
    /// is restored: the foreground job's command line, or `None` at the prompt. An agent CLI
    /// that can (Claude Code) is rewritten to resume the same conversation, and an `ssh`
    /// showing an agent `nex-host` keeps (typed in the pane, or a tab the Agents pane opened,
    /// which runs `ssh` itself with no shell) to attach to it again, and likewise a pane
    /// showing one of this machine's `nex-host`.
    /// `resume` rewrites an agent CLI's command line (`argv`, the job's pid) to resume its
    /// conversation, `None` when it can't (the app passes
    /// `crate::agents::local::resume_command`).
    pub fn running_command(&self, resume: impl FnOnce(&[String], u32) -> Option<Vec<String>>) -> Option<Vec<String>> {
        if self.process == "ssh"
            && let Some(cmd) = reattach_command(&self.process_argv, self.agent_session())
        {
            return Some(cmd);
        }
        if let Some(session) = self.local_agent()
            && let Some(cmd) = local_reattach_command(&self.process_argv, session)
        {
            return Some(cmd);
        }
        let job = self.job?;
        let argv = &self.process_argv;
        if argv.first().is_none_or(String::is_empty) {
            return None;
        }
        let Some(cli) = nex_host::clis::detect(argv) else { return Some(argv.clone()) };
        // One that says which conversation it is in is resumed into that one, or started
        // afresh when it says it has had none.
        let resumed = match self.program_report(cli) {
            Some(said) => said.session_id.and_then(|id| cli.resume(argv, Some(&id))),
            None => resume(argv, job),
        };
        Some(resumed.unwrap_or_else(|| cli.relaunch(argv)))
    }

    /// What `cli`, in the foreground here, has said it's doing (see
    /// [`nex_host::program_status`]).
    pub fn program_report(&self, cli: nex_host::clis::Cli) -> Option<nex_host::proto::Claude> {
        self.program.lock().ok()?.report(cli, self.job, &self.process_argv)
    }

    /// The shell runs on a host nex connects to itself (see `remote.rs`), not on this machine.
    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// The host this pane's foreground `ssh` is connected to, if that is what it's running.
    /// Refreshes the process info first, so an `ssh` started a moment ago counts.
    pub fn ssh_target(&mut self) -> Option<crate::remote::SshTarget> {
        self.refresh_process_info();
        if self.process != "ssh" {
            return None;
        }
        crate::remote::SshTarget::from_argv(&self.process_argv)
    }

    /// Like [`ssh_target`](Self::ssh_target), but from the last process poll, without asking
    /// the OS again: cheap enough to call every frame.
    pub fn last_ssh_target(&self) -> Option<crate::remote::SshTarget> {
        if self.process != "ssh" {
            return None;
        }
        crate::remote::SshTarget::from_argv(&self.process_argv)
    }

    /// The directory this pane's `ssh` session is in on the remote host, as far as nex can
    /// tell: what the remote shell last reported with OSC 7, else the directory the last
    /// `user@host: dir` title from this session named (even if a program running there has
    /// set another title since). `None` when the remote side said neither.
    pub fn remote_cwd(&self) -> Option<String> {
        let report = self.osc7.lock().ok().and_then(|r| r.clone());
        // A pane whose shell is on a host nex connects to itself: every report is from there
        // (that host may well be this one).
        let remote = self.remote.is_some();
        if let Some(r) = report.filter(|r| remote || !is_local_host(&r.host)) {
            return Some(r.path);
        }
        // Only from this same session: not one that has ended, or an earlier `ssh`.
        let (pid, dir) = self.title_dir.as_ref()?;
        (self.in_remote_session() && *pid == self.foreground_pid()).then(|| dir.clone())
    }

    /// The shell in the foreground is on another host: this pane's own shell is there, or
    /// it's running `ssh` (as of the last process poll).
    pub(super) fn in_remote_session(&self) -> bool {
        self.remote.is_some() || self.process == "ssh"
    }

    /// The foreground process's pid (the shell's, at the prompt), as of the last poll.
    pub(super) fn foreground_pid(&self) -> u32 {
        self.job.unwrap_or(self.pid)
    }

    /// The `nex-host` session this pane shows (it's running `ssh` to a host where
    /// `nex-host attach` said so), from the last process poll.
    pub fn agent_session(&self) -> Option<String> {
        if self.process != "ssh" {
            return None;
        }
        self.agent_tag.lock().ok().and_then(|t| t.clone())
    }

    /// The session of this machine's `nex-host` this pane shows: it's running `nex-host`
    /// (`attach`, or `run`), from the last process poll.
    pub fn local_agent(&self) -> Option<String> {
        if self.process != "nex-host" {
            return None;
        }
        let tagged = self.agent_tag.lock().ok().and_then(|t| t.clone()).filter(|t| !t.is_empty());
        // Not `foreground_job`: a tab started straight on `nex-host attach` has none.
        tagged.or_else(|| crate::remote::SshTarget::local_attach_id(&self.process_argv))
    }

    /// The `nex-host` session this pane shows: the one `nex-host attach` reported (see
    /// [`agent_session`](Self::agent_session)), else the one its `ssh` command line attaches to.
    pub fn remote_agent(&self) -> Option<String> {
        self.agent_session().or_else(|| self.foreground_job().and_then(|(_, argv)| crate::remote::SshTarget::attach_id(argv)))
    }
}

/// Whether applying process read `read` ([`Terminal::apply_process_info`]) to a terminal that
/// last found `seen` ([`Terminal::process_info`]) changes anything: a read that answers no
/// name or cwd keeps the old ones, as applying it does.
pub fn process_info_differs(seen: &platform::ProcInfo, read: &platform::ProcInfo) -> bool {
    read.name.as_ref().is_some_and(|n| Some(n) != seen.name.as_ref() || read.argv != seen.argv)
        || read.job != seen.job
        || read.cwd.as_ref().is_some_and(|c| Some(c) != seen.cwd.as_ref())
}

/// Whether an OSC 7 host names this machine (an empty host means the shell left it out,
/// which only a local shell would do).
fn is_local_host(host: &str) -> bool {
    let short = |h: &str| h.split('.').next().unwrap_or_default().to_ascii_lowercase();
    host.is_empty() || host == "localhost" || short(host) == short(&platform::hostname())
}

/// The command line that attaches to the `nex-host` agent an `ssh` running `argv` shows
/// again: the one `nex-host attach` reported (`tagged`), else the one its command line names.
fn reattach_command(argv: &[String], tagged: Option<String>) -> Option<Vec<String>> {
    let target = crate::remote::SshTarget::from_argv(argv)?;
    let session = tagged.or_else(|| crate::remote::SshTarget::attach_id(argv))?;
    Some(target.normalized().attach_command(&session))
}

/// The command line that attaches to `session` again, for a `nex-host` running `argv` here
/// that showed it. A `pipe` is attached to as well: run again, it would give the pipeline its
/// task twice. A `run` is left as it was typed.
fn local_reattach_command(argv: &[String], session: String) -> Option<Vec<String>> {
    match argv {
        [bin, sub, ..] if sub == "attach" || sub == "pipe" => Some(vec![bin.clone(), "attach".into(), session]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{local_reattach_command, process_info_differs, reattach_command};
    use crate::platform::ProcInfo;

    #[test]
    fn a_local_attach_or_pipe_is_attached_to_again() {
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let again = |a: &[&str]| local_reattach_command(&argv(a), "3fa91c0e".into());
        let attach = argv(&["/home/me/.nex/bin/nex-host", "attach", "3fa91c0e"]);
        assert_eq!(again(&["/home/me/.nex/bin/nex-host", "attach", "3fa91c0e"]), Some(attach));
        assert_eq!(again(&["nex-host", "pipe", "feature", "add a thing"]), Some(argv(&["nex-host", "attach", "3fa91c0e"])));
        assert_eq!(again(&["nex-host", "run", "claude"]), None);
        assert_eq!(again(&["nex-host"]), None);
    }

    #[test]
    fn a_read_differs_only_where_applying_it_changes_something() {
        let seen = ProcInfo { name: Some("zsh".into()), cwd: Some("/w".into()), argv: vec!["zsh".into()], job: None };
        assert!(!process_info_differs(&seen, &seen.clone()));
        // A read that couldn't tell the name or the cwd keeps them: no change.
        assert!(!process_info_differs(&seen, &ProcInfo { name: None, cwd: None, argv: Vec::new(), job: None }));
        assert!(process_info_differs(&seen, &ProcInfo { name: Some("node".into()), ..seen.clone() }));
        assert!(process_info_differs(&seen, &ProcInfo { argv: vec!["zsh".into(), "-l".into()], ..seen.clone() }));
        assert!(process_info_differs(&seen, &ProcInfo { job: Some(42), ..seen.clone() }));
        assert!(process_info_differs(&seen, &ProcInfo { cwd: Some("/x".into()), ..seen.clone() }));
    }

    #[test]
    fn an_ssh_showing_an_agent_reattaches_to_it() {
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let attach = argv(&["ssh", "-t", "-o", "RemoteCommand=none", "--", "me@devbox", "~/.nex/bin/nex-host attach 3fa91c0e"]);
        // A tab the Agents pane opened: its own command line names the agent.
        assert_eq!(reattach_command(&attach, None), Some(attach.clone()));
        // `claude` typed in a plain ssh pane, started through the shim.
        let plain = argv(&["ssh", "-p", "2222", "me@devbox"]);
        let expect = argv(&["ssh", "-t", "-o", "RemoteCommand=none", "-p", "2222", "--", "me@devbox", "~/.nex/bin/nex-host attach 3fa91c0e"]);
        assert_eq!(reattach_command(&plain, Some("3fa91c0e".into())), Some(expect));
        // A plain ssh session with no agent is left to run as it is.
        assert_eq!(reattach_command(&plain, None), None);
    }
}
