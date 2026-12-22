//! Reading a saved session, without an `App`: which tab and pane come first, and the saved trees' shapes.

use std::path::PathBuf;

use crate::app::PANE_GAP;
use crate::app::workspace::layout::Node;
use crate::pane::{PaneId, PaneKind};
use crate::session::{PaneNode, Session, TabState};

/// The folder a restored pane opens in: its saved one if it still exists, else home.
pub(super) fn restore_dir(cwd: Option<&PathBuf>) -> PathBuf {
    cwd.filter(|d| d.is_dir()).cloned().or_else(crate::platform::home_dir).unwrap_or_else(|| PathBuf::from("/"))
}

/// The saved tree with each leaf's index (in `leaves` order) for its id, to lay it out.
pub(super) fn shape(node: &PaneNode, next: &mut PaneId) -> Node {
    match node {
        PaneNode::Leaf(_) => {
            *next += 1;
            Node::Leaf(*next - 1)
        }
        PaneNode::Split { axis, ratio, a, b } => Node::Split { axis: *axis, ratio: *ratio, a: Box::new(shape(a, next)), b: Box::new(shape(b, next)) },
    }
}

/// The saved tree with leaf `i` as pane `ids[i]`; a leaf that didn't open is left out and its
/// sibling takes the split's place.
pub(super) fn build(node: &PaneNode, ids: &[Option<PaneId>], next: &mut usize) -> Option<Node> {
    match node {
        PaneNode::Leaf(_) => {
            *next += 1;
            ids[*next - 1].map(Node::Leaf)
        }
        PaneNode::Split { axis, ratio, a, b } => match (build(a, ids, next), build(b, ids, next)) {
            (Some(a), Some(b)) => Some(Node::Split { axis: *axis, ratio: *ratio, a: Box::new(a), b: Box::new(b) }),
            (one, other) => one.or(other),
        },
    }
}

/// The pane for saved leaf `want`, or the nearest one that opened (the earlier on a tie).
pub(super) fn nearest_open(ids: &[Option<PaneId>], want: usize) -> Option<PaneId> {
    ids.iter().enumerate().filter_map(|(i, id)| id.map(|id| (i.abs_diff(want), id))).min_by_key(|&(d, _)| d).map(|(_, id)| id)
}

/// The saved tabs in the order an eager restore builds them (the terminal tabs, then the
/// Files tab): the order pane ids and tab ids are handed out in.
pub(super) fn saved_tabs(s: &Session) -> Vec<&TabState> {
    s.tabs.iter().chain(&s.explorer).collect()
}

/// Which of [`saved_tabs`] shows first: the Files tab when it was showing (or is all there is),
/// else the active terminal tab.
pub(super) fn shown_saved_tab(s: &Session) -> usize {
    if s.explorer.is_some() && (s.explorer_active || s.tabs.is_empty()) { s.tabs.len() } else { s.active.min(s.tabs.len().saturating_sub(1)) }
}

/// [`saved_tabs`] indices in the order their panes open: the shown tab, then the rest as they were.
pub(super) fn opening_order(s: &Session) -> Vec<usize> {
    let shown = shown_saved_tab(s);
    std::iter::once(shown).chain((0..s.tabs.len() + usize::from(s.explorer.is_some())).filter(|&i| i != shown)).collect()
}

/// Where the first shell `restore_session` starts goes (for `Terminal::spawn_early`), or
/// `None` if the session has no terminal panes at all. It is the first terminal to open: the
/// shown tab's first, else the next tab's.
pub fn first_shell_dir(s: &Session) -> Option<PathBuf> {
    let tabs = saved_tabs(s);
    opening_order(s).into_iter().flat_map(|i| tabs[i].root.leaves()).find(|p| p.kind == PaneKind::Terminal).map(|p| restore_dir(p.cwd.as_ref()))
}

/// The saved tab's leaf cards, each sized for its place in the saved layout (a zoomed tab's
/// focused pane fills the area).
pub(super) fn leaf_cards(t: &TabState, zoomed: bool, area: egui::Rect) -> Vec<egui::Rect> {
    let mut cards = Vec::new();
    shape(&t.root, &mut 0).layout(area, PANE_GAP, &mut cards, &mut Vec::new());
    (0..t.root.leaves().len())
        .map(|i| match cards.iter().find(|(id, _)| *id == i as PaneId) {
            Some(&(_, r)) if !(zoomed && i == t.focused) => r,
            _ => area,
        })
        .collect()
}
