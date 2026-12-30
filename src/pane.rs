//! What names a pane and where it goes: its id, its kind (with what each kind does that
//! needs no pane state: its saved name, whether it keeps the window open, what the on-screen
//! keyboard types into it), and the axes and directions panes split and move along. The
//! split tree itself is app/workspace/layout.rs; what a kind does with its state is
//! `Pane`'s methods (app/workspace/panes/store.rs).

pub type PaneId = u64;

/// What a pane in the split tree shows. The app keeps every pane's state in one store,
/// `Panes` (see `App::pane_kind`); sessions save the kind per leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneKind {
    Terminal,
    Explorer,
    /// A Changes (git diff) pane; in a session, `cwd` is the folder whose repository it shows.
    Diff,
    /// An Agents pane (in a session, `cwd` is unused).
    Agents,
    /// A note pane (in a session, `cwd` is the note's folder and `note` its file).
    Note,
}

/// What the on-screen keyboard (and its button) types into a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftKeys {
    /// Text and control keys, for the shell.
    Shell,
    /// One-key commands (`j`, `k`, Enter...), for an Agents pane.
    Commands,
}

impl PaneKind {
    /// Every kind, in the order sessions name them.
    pub const ALL: [PaneKind; 5] = [PaneKind::Terminal, PaneKind::Explorer, PaneKind::Diff, PaneKind::Agents, PaneKind::Note];

    /// The name a session file saves this kind under.
    pub fn name(self) -> &'static str {
        match self {
            PaneKind::Terminal => "terminal",
            PaneKind::Explorer => "explorer",
            PaneKind::Diff => "diff",
            PaneKind::Agents => "agents",
            PaneKind::Note => "note",
        }
    }

    /// The kind a session file names `name` ([`name`](Self::name)), `None` for one nex
    /// doesn't know.
    pub fn from_name(name: &str) -> Option<PaneKind> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Whether a pane of this kind is worth keeping the window open for on its own (an
    /// Agents or Changes pane alone has nothing left to watch).
    pub fn keeps_window(self) -> bool {
        match self {
            PaneKind::Terminal | PaneKind::Explorer => true,
            PaneKind::Diff | PaneKind::Agents | PaneKind::Note => false,
        }
    }

    /// What the on-screen keyboard types into a focused pane of this kind, `None` where it
    /// isn't offered.
    pub fn soft_keys(self) -> Option<SoftKeys> {
        match self {
            PaneKind::Terminal | PaneKind::Note => Some(SoftKeys::Shell),
            PaneKind::Agents => Some(SoftKeys::Commands),
            PaneKind::Explorer | PaneKind::Diff => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Children side by side (divider is vertical). "Split right".
    Horizontal,
    /// Children stacked (divider is horizontal). "Split down".
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub fn opposite(self) -> Self {
        match self {
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        for kind in PaneKind::ALL {
            assert_eq!(PaneKind::from_name(kind.name()), Some(kind));
        }
        let names: Vec<_> = PaneKind::ALL.iter().map(|k| k.name()).collect();
        assert_eq!(names, ["terminal", "explorer", "diff", "agents", "note"]);
        assert_eq!(PaneKind::from_name("bogus"), None);
    }

    #[test]
    fn only_terminals_notes_and_agents_take_the_soft_keyboard() {
        assert_eq!(PaneKind::Terminal.soft_keys(), Some(SoftKeys::Shell));
        assert_eq!(PaneKind::Agents.soft_keys(), Some(SoftKeys::Commands));
        assert_eq!(PaneKind::Note.soft_keys(), Some(SoftKeys::Shell));
        assert_eq!(PaneKind::Explorer.soft_keys(), None);
        assert_eq!(PaneKind::Diff.soft_keys(), None);
        assert!(PaneKind::Terminal.keeps_window() && PaneKind::Explorer.keeps_window());
        assert!(!PaneKind::Agents.keeps_window() && !PaneKind::Diff.keeps_window() && !PaneKind::Note.keeps_window());
    }
}
