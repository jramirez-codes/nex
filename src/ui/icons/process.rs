//! What kind of app a pane runs, from its process name: the pseudo process names of nex's own
//! panes, the kind each name is, and the title icon a program leads its title with.

/// Pseudo process name for file-explorer panes, so they get a folder tile and header glyph.
pub const EXPLORER_PROCESS: &str = "files";
/// Pseudo process name for Changes (git diff) panes.
pub const DIFF_PROCESS: &str = "changes";
/// Pseudo process name for Agents panes.
pub const AGENTS_PROCESS: &str = "agents";
/// Pseudo process name for note panes.
pub const NOTE_PROCESS: &str = "note";
/// Pseudo process name for a pipeline (`nex-host pipe`) in the Agents pane.
pub const PIPELINE_PROCESS: &str = "pipeline";

#[derive(Clone, Copy)]
pub(in crate::ui) enum Kind {
    Shell,
    Node,
    Folder,
    Diff,
    Agents,
    Note,
    Pipeline,
    Other,
}

pub(in crate::ui) fn kind(process: &str) -> Kind {
    match process {
        "bash" | "zsh" | "fish" | "sh" | "dash" | "nu" | "ksh" | "tcsh" | "elvish" | "xonsh" | "" => Kind::Shell,
        "node" | "nodejs" | "npm" | "npx" | "pnpm" | "yarn" | "deno" => Kind::Node,
        EXPLORER_PROCESS => Kind::Folder,
        DIFF_PROCESS => Kind::Diff,
        AGENTS_PROCESS => Kind::Agents,
        NOTE_PROCESS => Kind::Note,
        PIPELINE_PROCESS => Kind::Pipeline,
        _ => Kind::Other,
    }
}

/// The icon leading a pane's title (Claude Code's `✳ Claude Code` or the spinner frame it
/// cycles through while working, a Nerd Font glyph, an emoji), and the title without it. The
/// icon takes the place of the tile's own glyph, animating as the program rewrites its title;
/// a title without one leaves the tile as it was. File explorers keep their folder.
pub fn title_mark<'a>(process: &str, title: &'a str) -> (Option<&'a str>, &'a str) {
    if matches!(kind(process), Kind::Folder | Kind::Diff | Kind::Agents | Kind::Note | Kind::Pipeline) {
        return (None, title);
    }
    nex_host::proto::title_mark(title)
}

/// The process' initial, for tiles without a glyph of their own.
pub(in crate::ui) fn initial(process: &str) -> String {
    process.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_title_icon_moves_to_the_tile() {
        // Claude Code's idle mark and spinner frames.
        assert_eq!(title_mark("claude", "✳ Claude Code"), (Some("✳"), "Claude Code"));
        assert_eq!(title_mark("claude", "✻ Fixing tests"), (Some("✻"), "Fixing tests"));
        assert_eq!(title_mark("claude", "⠋ Working"), (Some("⠋"), "Working"));
        // Any icon, from any process: Nerd Font glyphs, emoji (with selectors and joiners).
        assert_eq!(title_mark("zsh", "\u{f07c} ~/code"), (Some("\u{f07c}"), "~/code"));
        assert_eq!(title_mark("nvim", "⚡\u{fe0f} main.rs"), (Some("⚡\u{fe0f}"), "main.rs"));
        assert_eq!(title_mark("codex", "👩\u{200d}💻 codex"), (Some("👩\u{200d}💻"), "codex"));
        assert_eq!(title_mark("claude", "✳"), (Some("✳"), ""));
    }

    #[test]
    fn titles_without_an_icon_are_untouched() {
        assert_eq!(title_mark("claude", "Claude Code"), (None, "Claude Code"));
        assert_eq!(title_mark("bash", "~/code"), (None, "~/code"));
        assert_eq!(title_mark("python", "Über script"), (None, "Über script"));
        assert_eq!(title_mark("bash", "★★★ rated"), (None, "★★★ rated"));
        assert_eq!(title_mark("bash", "*bold*"), (None, "*bold*"));
        // The explorer keeps its folder.
        assert_eq!(title_mark(super::EXPLORER_PROCESS, "✳ x"), (None, "✳ x"));
    }
}
