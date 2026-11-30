//! The one rule for what an agent is doing ([`status`]), and the icon leading its terminal
//! title ([`title_mark`]), which the rule reads through its CLI. nex-host applies it to the
//! agents it holds ([`Session::compute_status`]); nex's `agents::model::Probe::status`
//! applies the same rules to its own panes: keep the two in step.

#[cfg(doc)]
use crate::proto::Session;
use crate::proto::Status;

/// Output this recent (and not just the echo of typing) counts as working.
pub const BUSY_WINDOW_MS: u64 = 1500;

/// What a running agent is doing at `now`, most telling first: what its CLI reports
/// (`reported`: Claude Code's session file, through [`Status::from_claude`]) when that's
/// "needs you", then a bell it rang (`bell`), then the rest of what its CLI reports, then what
/// its CLI reads from its title's [`title_mark`] (`mark`: Claude Code's ✳ waiting, a spinner
/// frame working), then whether it has been printing on its own: output in the last
/// [`BUSY_WINDOW_MS`] that isn't just the echo of a key (`last_output`, `last_input` and `now`
/// in unix ms). Whether it has exited is the caller's to check first.
pub fn status(reported: Option<Status>, bell: bool, mark: Option<Status>, last_output: u64, last_input: u64, now: u64) -> Status {
    if reported == Some(Status::NeedsYou) || bell {
        return Status::NeedsYou;
    }
    if let Some(s) = reported.or(mark) {
        return s;
    }
    let recent = |t: u64| now.saturating_sub(t) < BUSY_WINDOW_MS;
    if recent(last_output) && !recent(last_input) { Status::Working } else { Status::Idle }
}

/// Whether `c` reads as an icon rather than text: any non-ASCII symbol (Nerd Font and other
/// private-use glyphs, emoji, dingbats like Claude Code's ✳ spinner, braille spinners), or the
/// ASCII `*` some agents use as a spinner frame. Letters of any script are text.
fn is_icon(c: char) -> bool {
    c == '*' || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
}

/// Code points that extend the icon before them: variation selectors, zero-width joiners,
/// skin tones and other combining marks (so `⚡️` or `👩‍💻` stay one icon).
fn extends_icon(c: char) -> bool {
    matches!(c, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{20d0}'..='\u{20ff}' | '\u{e0020}'..='\u{e007f}')
}

/// The icon leading a terminal title (Claude Code's `✳ Claude Code` or the spinner frame it
/// cycles through while working, a Nerd Font glyph, an emoji, however many code points it
/// takes), and the title without it. An icon is set apart from the rest by a space (or ends
/// the title): `*bold*` or `★★★` are just text, and give `(None, title)`.
pub fn title_mark(title: &str) -> (Option<&str>, &str) {
    let mut it = title.char_indices();
    let Some((_, first)) = it.next().filter(|&(_, c)| is_icon(c)) else { return (None, title) };
    let mut end = first.len_utf8();
    let mut after_joiner = false;
    for (i, c) in it {
        if extends_icon(c) || (after_joiner && is_icon(c)) {
            after_joiner = c == '\u{200d}';
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    let rest = &title[end..];
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return (None, title);
    }
    (Some(&title[..end]), rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clis::{CLAUDE, CODEX};

    #[test]
    fn marks_of_any_length() {
        // Claude Code's idle mark and spinner frames.
        assert_eq!(title_mark("✳ Claude Code"), (Some("✳"), "Claude Code"));
        assert_eq!(title_mark("✻ Fixing tests"), (Some("✻"), "Fixing tests"));
        assert_eq!(title_mark("⠋ Working"), (Some("⠋"), "Working"));
        assert_eq!(title_mark("* Working"), (Some("*"), "Working"));
        assert_eq!(title_mark("✳"), (Some("✳"), ""));
        // Nerd Font glyphs, and emoji with selectors and joiners: nex-host used to see only
        // their first code point, and so no mark at all.
        assert_eq!(title_mark("\u{f07c} ~/code"), (Some("\u{f07c}"), "~/code"));
        assert_eq!(title_mark("⚡\u{fe0f} main.rs"), (Some("⚡\u{fe0f}"), "main.rs"));
        assert_eq!(title_mark("👩\u{200d}💻 codex"), (Some("👩\u{200d}💻"), "codex"));
        assert_eq!(title_mark("👍\u{1f3fd} ok"), (Some("👍\u{1f3fd}"), "ok"));
    }

    #[test]
    fn titles_without_a_mark() {
        for title in ["Claude Code", "~/code", "Über script", "★★★ rated", "*bold*", "", " ✳ x", "✳x"] {
            assert_eq!(title_mark(title), (None, title), "{title:?}");
        }
        // Non-ASCII whitespace is no icon (nex-host used to take it for one).
        assert_eq!(title_mark("\u{3000} x"), (None, "\u{3000} x"));
        assert_eq!(title_mark("\u{a0} x"), (None, "\u{a0} x"));
    }

    /// What Claude Code's title says, through the rule: the mark nex-host used to miss.
    #[test]
    fn a_long_mark_still_tells_the_status() {
        let through = |title: &str| title_mark(title).0.and_then(|m| CLAUDE.title_status(m));
        assert_eq!(through("✳ Fix the tests"), Some(Status::Idle));
        assert_eq!(through("✻ Fix the tests"), Some(Status::Working));
        assert_eq!(through("⚡\u{fe0f} Fix the tests"), Some(Status::Working));
        assert_eq!(through("Fix the tests"), None);
        assert_eq!(title_mark("✳ x").0.and_then(|m| CODEX.title_status(m)), None, "Codex keeps no mark");
    }

    #[test]
    fn the_rule_in_order() {
        use Status::*;
        let now = 10_000;
        let quiet = (0, 0);
        let printing = (9_500, 0);
        let echo = (9_500, 9_400);
        #[rustfmt::skip]
        let table = [
            // reported,      bell,  mark,          (output, input), status
            (Some(NeedsYou), false, Some(Working), printing, NeedsYou),
            (Some(Working),  true,  None,          quiet,    NeedsYou),
            (None,           true,  Some(Idle),    quiet,    NeedsYou),
            (Some(Working),  false, Some(Idle),    quiet,    Working),
            (Some(Idle),     false, Some(Working), printing, Idle),
            (None,           false, Some(Idle),    printing, Idle),
            (None,           false, Some(Working), quiet,    Working),
            (None,           false, None,          printing, Working),
            (None,           false, None,          echo,     Idle),
            (None,           false, None,          quiet,    Idle),
        ];
        for (i, (reported, bell, mark, (output, input), want)) in table.into_iter().enumerate() {
            assert_eq!(status(reported, bell, mark, output, input, now), want, "row {i}");
        }
        assert_eq!(status(None, false, None, 9_500, 0, 9_500 + BUSY_WINDOW_MS), Idle, "the window has passed");
        assert_eq!(status(None, false, None, 20_000, 0, 10_000), Working, "output stamped after now (clock skew)");
    }
}
