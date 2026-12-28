//! OpenCode (`opencode`), with its config in `$OPENCODE_CONFIG_DIR`, else
//! `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`. Its sessions are in an SQLite file
//! elsewhere, which nex doesn't read.
//!
//! OpenCode 2 says in its own output what it's doing and which session it is in (see
//! [`crate::program_status`]). OpenCode 1 doesn't, so for that nex-host looks for its
//! permission prompt on the screen, and the rest is its bell and output. nex lists no
//! sub-agents for either.
//!
//! ```text
//! opencode/
//!   mod.rs      this file: its AgentCli
//!   resume.rs   its command line, rewritten to pick a conversation up again
//! ```

mod resume;

use std::path::{Path, PathBuf};

use crate::clis::{AgentCli, Manual, Running, base};
use crate::proto::SubAgent;
use crate::transcript::Printer;

/// What leads its terminal title when the window is on a session that has a title.
const TITLED: &str = "OC | ";
/// How a session's title starts until OpenCode has made one up for it.
const UNTITLED: &str = "New session - ";

pub struct OpenCode;

impl AgentCli for OpenCode {
    fn kind(&self) -> &'static str {
        "opencode"
    }

    fn label(&self) -> &'static str {
        "OpenCode"
    }

    fn script(&self) -> &'static str {
        "@opencode/cli/bin/opencode.cjs"
    }

    /// Also `opencode2` (version 2's other name) and `opencode.exe` (what version 1's npm
    /// package calls its program on every system).
    fn program_len(&self, argv: &[String]) -> Option<usize> {
        let is = |s: &str| matches!(base(s), "opencode" | "opencode2" | "opencode.exe") || s.ends_with(self.script());
        match argv {
            [runtime, script, ..] if matches!(base(runtime), "node" | "bun") => is(script).then_some(2),
            [first, ..] => is(first).then_some(1),
            [] => None,
        }
    }

    fn home_var(&self) -> &'static str {
        "OPENCODE_CONFIG_DIR"
    }

    fn home_folder(&self) -> &'static str {
        ".config/opencode"
    }

    fn home_from(&self, var: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
        var(self.home_var()).or_else(|| Some(var("XDG_CONFIG_HOME").filter(|p| p.is_absolute())?.join("opencode")))
    }

    fn command_var(&self) -> &'static str {
        "OPENCODE"
    }

    fn subagents(&self, _home: &Path, _agent: &Running, _now: u64) -> Vec<SubAgent> {
        Vec::new()
    }

    fn subagent_transcript(&self, _home: &Path, _agent: &Running, _id: &str) -> Option<PathBuf> {
        None
    }

    fn render(&self, _line: &serde_json::Value, _out: &mut Printer) {}

    fn transcript_title(&self, _path: &Path) -> Option<String> {
        None
    }

    fn title_task<'a>(&self, title: &'a str) -> &'a str {
        title.strip_prefix(TITLED).unwrap_or(title)
    }

    /// `OC | <title>`, cut to 37 characters and `…` when it's long. `OpenCode` on a session
    /// that has no title of its own yet.
    fn title_names(&self, title: &str, session: Option<&str>) -> bool {
        let Some(shown) = title.strip_prefix(TITLED) else {
            return session.is_none_or(|s| s.starts_with(UNTITLED));
        };
        let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let (shown, session) = (words(shown), words(session.unwrap_or_default()));
        match shown.strip_suffix('…') {
            Some(start) => session.starts_with(start.trim_end()),
            None => session == shown,
        }
    }

    /// Version 1's permission prompt, and what its "Allow always" and "Reject" lead to
    /// (version 2 reports them).
    fn dialog_marks(&self) -> &'static [&'static str] {
        &["△ Permission required", "△ Always allow", "△ Reject permission"]
    }

    fn session_named(&self, argv: &[String]) -> Option<String> {
        resume::session_named(argv, self.program_len(argv)?)
    }

    /// Its screen takes a while when it first has to start its background server, and keys
    /// that come before are lost.
    fn drops_early_input(&self) -> bool {
        true
    }

    fn resume(&self, argv: &[String], session_id: Option<&str>) -> Option<Vec<String>> {
        resume::resume(argv, self.program_len(argv)?, session_id)
    }

    fn relaunch(&self, argv: &[String]) -> Vec<String> {
        self.program_len(argv).map_or_else(|| argv.to_vec(), |n| resume::relaunch(argv, n))
    }

    /// The same skill Claude Code gets, in OpenCode's `skills/` folder.
    fn manual(&self, manual: &str) -> Option<Manual> {
        Some(crate::clis::skill_manual(manual))
    }
}
