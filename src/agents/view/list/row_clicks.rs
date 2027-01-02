//! What takes clicks and hovers inside a row, over its own click: the chevron, a note's ⋮
//! menu, the worktree's full path on hover, and an agent's right-click menu. Also what deleting
//! a note asks for ([`AgentsPane::delete_note_request`]), which the Delete key uses too.

use egui::{Pos2, Rect, Response, Sense, Vec2};

use crate::agents::model::AgentKey;
use crate::agents::view::list::agent_menu::{self, Item};
use crate::agents::view::list::{List, Shown};
use crate::agents::view::paint::RowHits;
use crate::agents::view::rows::NoteItem;
use crate::agents::{AgentsPane, Request};
use crate::project_notes::Folder;
use crate::project_notes::store::Identity;
use crate::ui::icons;
use crate::ui::overlays::dropdown::{DropdownItem, dropdown, dropdown_id};

impl AgentsPane {
    /// What `Delete` on row `key` asks for when it is a note's: delete that note, the row's
    /// name being its title. `None` for any other row.
    pub(in crate::agents) fn delete_note_request(&self, key: AgentKey) -> Option<Request> {
        let (folder, file, title, identity) = self.note_of(key)?;
        Some(Request::DeleteNote { folder, file, title, identity })
    }

    /// The note on row `key`, if it is a note's: its folder, file, title and which note it is.
    fn note_of(&self, key: AgentKey) -> Option<(Folder, String, String, Identity)> {
        let note = self.view.note_rows.get(&key)?;
        let NoteItem::Note { file, identity, .. } = &note.item else { return None };
        let title = self.view.rows.as_ref()?.rows.iter().find(|r| r.key() == key).map(|r| r.name.clone())?;
        Some((note.folder.clone(), file.clone(), title, identity.clone()))
    }

    /// The clicks and hovers inside a row, over its own click (`hit`): the later one takes it.
    pub(super) fn row_clicks(&mut self, l: &List, shown: &Shown, hits: RowHits, hit: Option<Response>) {
        let chevron = hits.chevron.and_then(|c| self.chevron_click(l, shown, c));
        if let Some(more) = hits.more {
            self.note_menu(l, shown.key, more, hit.as_ref());
        }
        if let Some((r, path)) = hits.worktree {
            let r = r.intersect(l.h.clip);
            if r.is_positive() {
                l.f.ui.interact(r, l.f.id(("worktree", shown.key)), Sense::hover()).on_hover_text(path);
            }
        }
        if let Some(resp) = hit {
            self.card_menu(l, shown, resp, chevron.as_ref());
        }
    }

    /// The chevron at `c`: folds its team, the Notes group or a folder of notes. Returns what
    /// the pointer does with it.
    fn chevron_click(&mut self, l: &List, shown: &Shown, c: Rect) -> Option<Response> {
        let key = shown.key;
        let resp = l.h.interact(c, ("chevron", key))?;
        if resp.clicked() {
            if shown.row.note.is_some() {
                self.note_click(key);
            } else {
                self.selected = Some(key);
                self.toggle_team(key);
            }
            l.f.ui.ctx().request_repaint();
        }
        Some(resp.on_hover_cursor(egui::CursorIcon::PointingHand))
    }

    /// A note's ⋮ at `more`: its glass menu moves or deletes the note. A mouse right-click on the row
    /// (`hit`) opens it too; a finger's long press (which egui also calls a right click) opens
    /// nothing.
    fn note_menu(&mut self, l: &List, key: AgentKey, more: Rect, hit: Option<&Response>) {
        let ui = l.f.ui;
        let Some(button) = l.h.interact(more, ("more", key)) else { return };
        let finger = self.view.reveal.is_some_and(|r| r.touch);
        let right_clicked = [hit, Some(&button)].into_iter().flatten().any(|r| r.secondary_clicked() && !r.long_touched()) && !finger;
        if right_clicked {
            egui::Popup::open_id(ui.ctx(), dropdown_id(&button));
        }
        if button.clicked() || right_clicked {
            self.selected = Some(key);
            ui.ctx().request_repaint();
        }
        let delete = DropdownItem { label: "Delete", icon: icons::icon_trash, danger: true };
        let to_folder = DropdownItem { label: "Move to folder…", icon: icons::icon_folder, danger: false };
        match dropdown(&button, &[to_folder, delete]) {
            Some(0) => {
                let request = self.note_of(key).map(|(folder, file, title, identity)| Request::MoveNote { folder, file, title, identity });
                self.requests.extend(request);
            }
            Some(_) => self.requests.extend(self.delete_note_request(key)),
            None => {}
        }
        button.on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    /// An agent's menu (see [`agent_menu::items`]): the glass menu of a note's ⋮, at the same
    /// place, opened by a mouse's right click on the row (`hit`) or its `chevron`. Not by a
    /// finger's long press, which is the hold that scrolls cut-off lines (and egui would take
    /// it for a right click too).
    fn card_menu(&mut self, l: &List, shown: &Shown, hit: Response, chevron: Option<&Response>) {
        let (data, row, key, placed) = (&shown.item.data, shown.row, shown.key, &shown.placed);
        let items = agent_menu::items(row, data.rows.new_note_folder(placed.row));
        if !items.is_empty() {
            let ui = l.f.ui;
            let at = Pos2::new(placed.rect.right() - l.m.pad - 6.0, placed.avatar.center().y);
            // Hover only: a click there is the row's or the chevron's, and never toggles the menu.
            let anchor = ui.interact(Rect::from_center_size(at, Vec2::splat(32.0)), l.f.id(("agent-menu", key)), Sense::hover());
            let finger = self.view.reveal.is_some_and(|r| r.touch);
            let right_clicked = [Some(&hit), chevron].into_iter().flatten().any(|r| r.secondary_clicked() && !r.long_touched()) && !finger;
            if right_clicked {
                egui::Popup::open_id(ui.ctx(), dropdown_id(&anchor));
                self.selected = Some(key);
                ui.ctx().request_repaint();
            }
            let entries: Vec<DropdownItem> = items.iter().map(|i| i.shown(row)).collect();
            match dropdown(&anchor, &entries).and_then(|i| items.get(i)) {
                Some(Item::SpawnSub) => self.requests.push(Request::SpawnSub(key)),
                Some(Item::NewNote(folder)) => {
                    let asked = self.requests.len();
                    self.requests.push(Request::NewNote { folder: folder.clone() });
                    if self.same_tab_key.held(ui.input(|i| i.modifiers)) {
                        self.ask_for_this_tab(asked);
                    }
                    // Open the card and its group, so the new note shows.
                    self.expanded.insert(data.rows.teams[row.team].key);
                    self.notes_open.insert(folder.clone(), true);
                }
                Some(Item::Delete) => self.requests.push(Request::Dismiss(key)),
                None => {}
            }
        }
        hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
}
