//! Pi (`pi`, the npm package `@earendil-works/pi-coding-agent`), with its files in
//! `$PI_CODING_AGENT_DIR`, else `~/.pi/agent`. It keeps no session file nex reads, runs no
//! sub-agents nex can list, and its terminal title (`π - <folder>`) doesn't say what it's
//! doing, so nex goes by its bell and output for that.

use std::path::{Path, PathBuf};

use crate::clis::{AgentCli, Manual, Running};
use crate::proto::SubAgent;
use crate::transcript::Printer;

pub struct Pi;

impl AgentCli for Pi {
    fn kind(&self) -> &'static str {
        "pi"
    }

    fn label(&self) -> &'static str {
        "Pi"
    }

    fn script(&self) -> &'static str {
        "@earendil-works/pi-coding-agent/dist/bundle/cli.js"
    }

    fn home_var(&self) -> &'static str {
        "PI_CODING_AGENT_DIR"
    }

    fn command_var(&self) -> &'static str {
        "PI_CODING_AGENT"
    }

    fn home_folder(&self) -> &'static str {
        ".pi/agent"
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

    /// A pane that ran plain `pi` picks its conversation up again: `--session <id>` when
    /// known, else `--continue` (the latest in its folder). One started with anything more
    /// runs again as it was, so a prompt isn't sent twice.
    fn resume(&self, argv: &[String], session_id: Option<&str>) -> Option<Vec<String>> {
        let n = self.program_len(argv)?;
        if argv.len() != n {
            return None;
        }
        let mut out = argv.to_vec();
        match session_id {
            Some(id) => out.extend(["--session".to_string(), id.to_string()]),
            None => out.push("--continue".to_string()),
        }
        Some(out)
    }

    /// The same skill Claude Code gets, in Pi's `skills/` folder.
    fn manual(&self, manual: &str) -> Option<Manual> {
        Some(crate::clis::skill_manual(manual))
    }
}
