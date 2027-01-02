//! Which items an agent's right-click menu has ([`items`]), and how each is drawn.

use crate::agents::model::{AgentKind, Source};
use crate::agents::view::rows::Row;
use crate::project_notes::Folder;
use crate::ui::icons;
use crate::ui::overlays::dropdown::DropdownItem;

/// One of the menu's items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agents::view) enum Item {
    /// Start another agent of the same CLI under this one.
    SpawnSub,
    /// Make a note in this folder.
    NewNote(Folder),
    /// End the agent (or the pipeline), after asking.
    Delete,
}

impl Item {
    /// The item as `row`'s menu shows it.
    pub(super) fn shown(&self, row: &Row) -> DropdownItem<'static> {
        match self {
            Item::SpawnSub => DropdownItem { label: "Spawn sub-agent", icon: icons::icon_branch, danger: false },
            Item::NewNote(_) => DropdownItem { label: "New note", icon: icons::icon_note_new, danger: false },
            Item::Delete => {
                let label = if row.agent.kind == AgentKind::Pipeline { "Delete pipeline…" } else { "Delete agent…" };
                DropdownItem { label, icon: icons::icon_trash, danger: true }
            }
        }
    }
}

/// The items of `row`'s menu, `note_folder` being where it offers to make a note
/// ([`Rows::new_note_folder`](crate::agents::view::rows::Rows::new_note_folder)). None for a
/// notes row or a sub-agent, which have no menu.
pub(in crate::agents::view) fn items(row: &Row, note_folder: Option<Folder>) -> Vec<Item> {
    let source = &row.agent.source;
    if row.note.is_some() || matches!(source, Source::Sub { .. }) {
        return Vec::new();
    }
    // Only what `nex-host` keeps can have another started under it.
    let spawns = row.agent.kind.cli().is_some() && matches!(source, Source::Remote { .. } | Source::Daemon { .. });
    let spawn = spawns.then_some(Item::SpawnSub);
    spawn.into_iter().chain(note_folder.map(Item::NewNote)).chain([Item::Delete]).collect()
}
