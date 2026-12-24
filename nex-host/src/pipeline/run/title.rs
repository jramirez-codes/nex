//! The run's terminal title: which stage it is on and what happened last.

use std::io::{self, IsTerminal, Write};

use crate::pipeline::spec::Pipeline;

/// The run's terminal title (OSC 0), set again only when it changes, and only on a
/// terminal: output that's piped or kept in a file stays free of escape sequences.
#[derive(Default)]
pub(super) struct Title(String);

impl Title {
    pub(super) fn set(&mut self, title: String) {
        if title != self.0 {
            if let Some(osc) = osc_title(&title, io::stdout().is_terminal()) {
                print!("{osc}");
                let _ = io::stdout().flush();
            }
            self.0 = title;
        }
    }

    /// A run without an `each` stage: which group of stages it's on, and the line it just
    /// printed.
    pub(super) fn stage(&mut self, p: &Pipeline, g: usize, event: &str) {
        self.set(nex_host::proto::pipeline_title(&stage_counts(p, g), event));
    }

    /// The run ended on an error, `why`: said after the counts it had (the first group of
    /// stages', when it hadn't got to any).
    pub(super) fn stopped(&mut self, p: &Pipeline, why: &str) {
        let counts = match nex_host::proto::split_pipeline_title(&self.0).0 {
            "" => stage_counts(p, 0),
            counts => counts.to_string(),
        };
        self.set(nex_host::proto::pipeline_title(&counts, &format!("✗ stopped: {why}")));
    }
}

/// What sets a terminal's title to `title`; nothing when there's no terminal to take it.
fn osc_title(title: &str, terminal: bool) -> Option<String> {
    terminal.then(|| format!("\x1b]0;{title}\x07"))
}

/// Where a run without a queue stands: `stage 2 of 3: review` (stages run together joined
/// with `+`).
fn stage_counts(p: &Pipeline, g: usize) -> String {
    let groups = p.groups();
    let names: Vec<&str> = groups.get(g).into_iter().flatten().map(|&i| p.stages[i].name.as_str()).collect();
    format!("stage {} of {}: {}", g + 1, groups.len(), names.join(" + "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_without_a_queue_says_which_stage_it_is_on() {
        let stage = |name: &str, more: &str| format!("[[stage]]\nname='{name}'\ntask='x'\n{more}\n");
        let p = Pipeline::parse(&[stage("plan", ""), stage("build", ""), stage("tests", "parallel=true"), stage("review", "")].concat()).unwrap();
        assert_eq!(stage_counts(&p, 0), "stage 1 of 3: plan");
        assert_eq!(stage_counts(&p, 1), "stage 2 of 3: build + tests");
        assert_eq!(stage_counts(&p, 2), "stage 3 of 3: review");
        assert_eq!(
            nex_host::proto::pipeline_title(&stage_counts(&p, 2), "✓ build [approved] (PR 7): done"),
            "stage 3 of 3: review — ✓ build [approved] (PR 7): done"
        );
    }

    #[test]
    fn a_run_that_ends_on_an_error_keeps_its_counts() {
        let p = Pipeline::parse("[[stage]]\nname='plan'\ntask='x'\n").unwrap();
        for (was, now) in [
            ("", "stage 1 of 1: plan — ✗ stopped: no daemon"),
            ("2 building · 1 merged", "2 building · 1 merged — ✗ stopped: no daemon"),
            ("1 in review — ▸ build is next", "1 in review — ✗ stopped: no daemon"),
        ] {
            let mut title = Title(was.to_string());
            title.stopped(&p, "no daemon");
            assert_eq!(title.0, now);
        }
    }

    #[test]
    fn the_title_is_only_set_on_a_terminal() {
        assert_eq!(osc_title("stage 1 of 3: plan", true).as_deref(), Some("\x1b]0;stage 1 of 3: plan\x07"));
        assert_eq!(osc_title("stage 1 of 3: plan", false), None);
    }
}
