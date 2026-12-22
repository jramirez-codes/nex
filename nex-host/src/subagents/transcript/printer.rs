//! [`Printer`]: how a transcript's lines look on the terminal, with nothing from the file acted on.

/// A tool result's lines shown, and how long a printed line gets.
const RESULT_LINES: usize = 4;
const LINE_CHARS: usize = 200;
/// A tool call's argument, cut to this.
pub const ARG_CHARS: usize = 100;
pub(super) const DIM: &str = "\x1b[2m";
pub(super) const BOLD: &str = "\x1b[1m";
pub(super) const RED: &str = "\x1b[31m";
pub(super) const GREEN: &str = "\x1b[32m";
pub(super) const CYAN: &str = "\x1b[36m";
pub(super) const RESET: &str = "\x1b[0m";

/// What a CLI's [`render`](crate::clis::AgentCli::render) prints a transcript's lines with:
/// the same look for every CLI, and nothing from the file acted on (see [`clean`]).
#[derive(Default)]
pub struct Printer {
    pub(super) lines: Vec<String>,
    /// The task has been printed (the first user message is the task; later ones are
    /// harness reminders, or messages sent to it).
    tasked: bool,
    pub(super) finished: bool,
}

impl Printer {
    /// Whether the task has been printed yet.
    pub fn tasked(&self) -> bool {
        self.tasked
    }

    /// A message to the sub-agent: the first is its task. Harness text (`<…>`) is skipped.
    pub fn task(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() || text.starts_with('<') {
            return;
        }
        let out = &mut self.lines;
        if self.tasked {
            out.push(String::new());
            out.push(format!("{CYAN}{BOLD}\u{203a} Message{RESET}"));
        } else {
            out.push(format!("{CYAN}{BOLD}\u{203a} Task{RESET}"));
            self.tasked = true;
        }
        out.extend(text.lines().map(|l| format!("  {}", cut(l, LINE_CHARS * 4))));
    }

    /// What the sub-agent says.
    pub fn say(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let out = &mut self.lines;
        out.push(String::new());
        // The text often quotes what it read: its escape sequences must not reach the tab.
        let mut lines = text.lines().map(clean);
        if let Some(first) = lines.next() {
            out.push(format!("{BOLD}\u{25cf}{RESET} {first}"));
        }
        out.extend(lines.map(|l| format!("  {l}")));
    }

    /// A tool call, with the argument that says what it does (see [`key_arg`]).
    pub fn call(&mut self, name: &str, arg: Option<String>) {
        let arg = arg.map(|a| format!("{DIM}({a}){RESET}")).unwrap_or_default();
        self.lines.push(format!("{GREEN}\u{25cf}{RESET} {BOLD}{}{RESET}{arg}", cut(name, ARG_CHARS)));
    }

    /// A tool's result: its first few lines.
    pub fn result(&mut self, text: &str, error: bool) {
        let out = &mut self.lines;
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let color = if error { RED } else { DIM };
        if lines.is_empty() {
            out.push(format!("  {color}\u{2514} (no output){RESET}"));
            return;
        }
        for (i, l) in lines.iter().take(RESULT_LINES).enumerate() {
            let lead = if i == 0 { "\u{2514} " } else { "  " };
            out.push(format!("  {color}{lead}{}{RESET}", cut(l, LINE_CHARS)));
        }
        if lines.len() > RESULT_LINES {
            out.push(format!("  {DIM}  \u{2026} +{} lines{RESET}", lines.len() - RESULT_LINES));
        }
    }

    /// The file says the sub-agent has finished.
    pub fn finish(&mut self) {
        self.finished = true;
    }
}

/// The text in a message's content: a string, or the `text` of each block in a list.
pub fn text_of(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(blocks)) => {
            blocks.iter().filter_map(|b| b.as_str().or_else(|| b.get("text").and_then(|t| t.as_str()))).collect::<Vec<_>>().join("\n")
        }
        Some(serde_json::Value::Object(o)) => o.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// The argument that says what a tool call does: its command, file, pattern, address, …,
/// else its first short text. One line, cut short.
pub fn key_arg(input: &serde_json::Value) -> Option<String> {
    const KEYS: [&str; 12] =
        ["command", "cmd", "file_path", "path", "pattern", "query", "url", "description", "skill", "subagent_type", "prompt", "plan"];
    let obj = input.as_object()?;
    let text = |v: &serde_json::Value| match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(a) => Some(a.iter().filter_map(|w| w.as_str()).collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty()),
        _ => None,
    };
    let found = KEYS.iter().find_map(|k| obj.get(*k).and_then(text)).or_else(|| obj.values().find_map(text))?;
    let first = found.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    (!first.is_empty()).then(|| cut(first, ARG_CHARS))
}

/// `s` cut to `n` characters, with an ellipsis when it was longer. Control characters (a
/// result's own escape sequences) are dropped: they'd restyle the tab.
pub fn cut(s: &str, n: usize) -> String {
    let clean = clean(s);
    if clean.chars().count() <= n { clean } else { clean.chars().take(n.saturating_sub(1)).chain(['\u{2026}']).collect() }
}

/// `s` with tabs as spaces and every other control character dropped (ESC, BEL, the 8-bit
/// C1 ones such as CSI): text from the file is printed, never acted on. A sequence a sub-agent
/// read (`ESC ] 52`, which sets the clipboard; `ESC [ 2J`) loses its ESC and is left as
/// plain characters.
pub(super) fn clean(s: &str) -> String {
    s.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::transcript::{Renderer, missing};

    #[test]
    fn escape_sequences_in_the_file_never_reach_the_terminal() {
        const EVIL: &str = "x\u{1b}]52;c;aGk=\u{7}y\u{1b}[2J\u{9b}31mz\u{1b}]2;pwned\u{7}";
        // Our own styling is ESC-led too: compare without it.
        let ours = |lines: &[String]| {
            lines.iter().map(|l| [DIM, BOLD, RED, GREEN, CYAN, RESET].iter().fold(l.clone(), |l, s| l.replace(s, ""))).collect::<Vec<_>>()
        };
        let mut r = Renderer::new(crate::clis::CLAUDE);
        let text =
            serde_json::json!({"type":"assistant","message":{"content":[{"type":"text","text":format!("{EVIL}\nsecond {EVIL}")}]}}).to_string();
        let call =
            serde_json::json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":EVIL,"input":{"command":EVIL}}]}}).to_string();
        let task = serde_json::json!({"type":"user","message":{"content":format!("do {EVIL}")}}).to_string();
        let result = serde_json::json!({"type":"user","message":{"content":[{"type":"tool_result","content":EVIL}]}}).to_string();
        let mut codex = Renderer::new(crate::clis::CODEX);
        let codex_text = serde_json::json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":EVIL}]}}).to_string();
        let codex_call = serde_json::json!({"type":"response_item","payload":{"type":"custom_tool_call","name":EVIL,"input":EVIL}}).to_string();
        let mut all = Vec::new();
        for line in [&task, &text, &call, &result] {
            all.extend(r.line(line));
        }
        all.extend(codex.line(&codex_text));
        all.extend(codex.line(&codex_call));
        assert!(all.len() >= 7);
        for l in ours(&all) {
            assert!(!l.chars().any(|c| c.is_control()), "a control character got through: {l:?}");
        }
        assert!(ours(&all).iter().any(|l| l.contains("x]52;c;aGk=y[2J31mz]2;pwned")), "the rest is kept, as plain text");

        let mut out = Vec::new();
        missing(&mut out, EVIL).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("\u{7}") && !text.contains("]52;c;aGk=\u{7}") && !text.contains("\u{9b}"));
        assert_eq!(text.matches('\u{1b}').count(), 3, "only our own: hide the cursor, dim, reset");
    }
}
