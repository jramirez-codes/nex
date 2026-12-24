//! Moving a project note to another folder: the dialog that picks one, and the move
//! itself, which waits for the note's open panes and takes them with it.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use egui::{Align, Color32, Id, Key, Layout, RichText, Sense, Vec2};
use nex_host::notes::{self, Identity};
use nex_host::proto::BAD_REQUEST;

use crate::app::App;
use crate::pane::{PaneId, PaneKind};
use crate::project_notes::pane::{Handover, NotePane};
use crate::project_notes::store::Folder;
use crate::ui::icons::icon_folder;
use crate::ui::overlays::sheet;
use crate::ui::theme::Theme;

const WIDTH: f32 = 380.0;

/// How long after the dialog closes the on-screen keyboard's text is still taken to be for it:
/// the keyboard finishes a glided word, with a space after it, once the field is gone.
const TAIL: Duration = Duration::from_millis(500);

/// The moves asked for: the one still being asked about, and those chosen and not done.
#[derive(Default)]
pub(in crate::app) struct NoteMoves {
    asking: Option<NoteMove>,
    moving: Vec<Moving>,
    /// A line to toast at the next draw.
    say: Option<&'static str>,
    /// To go on with the moves as the app quits, when there is no frame.
    ctx: Option<egui::Context>,
    /// Until when what the on-screen keyboard types is dropped.
    dropping_until: Option<Instant>,
}

impl NoteMoves {
    /// The dialog closes: what the on-screen keyboard typed into it, or still will, goes with
    /// it, not to the pane behind.
    fn drop_typed(&mut self) {
        drop(crate::platform::typed_text());
        self.dropping_until = Some(Instant::now() + TAIL);
    }

    /// Whether what the on-screen keyboard types is still for the dialog that just closed.
    pub(in crate::app) fn dropping(&self) -> bool {
        self.dropping_until.is_some_and(|end| Instant::now() < end)
    }

    /// Whether the note called `file` in `folder` is being moved.
    fn is_moving(&self, folder: &Folder, file: &str) -> bool {
        self.moving.iter().any(|m| m.folder == *folder && (m.file == file || m.sent.as_ref().is_some_and(|(sent, _)| sent == file)))
    }

    /// Whether the dialog is up.
    pub(in crate::app) fn asking(&self) -> bool {
        self.asking.is_some()
    }

    pub(in crate::app) fn ctx(&self) -> Option<egui::Context> {
        self.ctx.clone()
    }

    /// Whether a chosen move is still to be done.
    pub(in crate::app) fn busy(&self) -> bool {
        !self.moving.is_empty()
    }

    /// Whether every chosen move is marked sent, on its own thread.
    #[cfg(all(test, target_os = "linux"))]
    pub(in crate::app) fn sent(&self) -> bool {
        self.moving.iter().all(|m| m.handover.is_sent())
    }
}

/// The dialog's state.
struct NoteMove {
    folder: Folder,
    file: String,
    title: String,
    identity: Identity,
    /// What is typed for a new folder.
    name: String,
    error: Option<String>,
    just_opened: bool,
    /// The note's panes with text not yet saved as the dialog opened: a save may change
    /// what the row said of the note.
    unsaved: Vec<PaneId>,
    /// The field has the keyboard. Not at first on touch, where a phone's keyboard would
    /// cover the list.
    typing: bool,
}

/// A move chosen.
struct Moving {
    folder: Folder,
    file: String,
    identity: Identity,
    to: String,
    /// The panes held for it.
    panes: Vec<PaneId>,
    /// Those a save may have changed the note of: they know it better than the row did.
    saved: Vec<PaneId>,
    /// Shared with those panes, for one that closes before it's done.
    handover: Handover,
    /// The file and note the library was asked to move, once no pane is busy with it.
    sent: Option<(String, Identity)>,
}

impl App {
    /// Ask which folder to move note `file` of `folder` into, which the Agents pane's row calls
    /// `title`.
    pub(in crate::app) fn ask_move_note(&mut self, folder: Folder, file: String, title: String, identity: Identity) {
        if self.project_notes.is_deleting(&folder, &file) {
            self.note_move.say = Some("That note is being deleted.");
        } else if self.refuse_moving(&folder, &file, &identity) {
        } else {
            let of_note = |(_, p): &(PaneId, &NotePane)| p.folder() == &folder && p.is_note(&identity, &file);
            let unsaved = self.panes.notes().filter(of_note).filter(|(_, p)| p.unsaved()).map(|(id, _)| id).collect();
            let typing = !self.chrome.soft_keyboard;
            self.note_move.asking =
                Some(NoteMove { folder, file, title, identity, name: String::new(), error: None, just_opened: true, unsaved, typing });
        }
    }

    /// Whether note `identity` of `folder`, asked for as `file`, is being moved, and so is not
    /// to be moved or deleted: said in a toast then.
    pub(in crate::app) fn refuse_moving(&mut self, folder: &Folder, file: &str, identity: &Identity) -> bool {
        let moving = self.note_move.moving.iter().any(|m| {
            let recorded = identity.started_by.is_some() && m.identity == *identity;
            let shown = m.panes.iter().filter_map(|id| self.panes.note(*id)).any(|p| p.is_note(identity, file));
            m.folder == *folder && (m.file == file || recorded || shown)
        });
        if moving {
            self.note_move.say = Some("That note is still being moved.");
        }
        moving
    }

    /// Whether note `file` of `folder` is being moved, and so is not to be opened: a read of
    /// its old file would land after the move. Said in a toast then.
    pub(in crate::app) fn refuse_opening(&mut self, folder: &Folder, file: &str) -> bool {
        let moving = self.note_move.is_moving(folder, file);
        if moving {
            self.note_move.say = Some("That note is still being moved.");
        }
        moving
    }

    /// The dialog, if it is up.
    pub(in crate::app) fn note_move_dialog(&mut self, ctx: &egui::Context, theme: &Theme) {
        if let Some(line) = self.note_move.say.take() {
            self.toast_long(ctx, line);
        }
        let Some(mut ask) = self.note_move.asking.take() else { return };
        let folders = self.note_folders(&ask.folder);
        let current = notes::split(&ask.file).0.to_string();
        let touch = self.chrome.soft_keyboard;
        let row = if touch { 44.0 } else { 32.0 };
        let first = std::mem::replace(&mut ask.just_opened, false);
        let (mut enter, escape) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let (mut picked, mut cancel) = (None, false);
        let modal = sheet::show(ctx, Id::new("nex-note-move"), sheet::card_frame(ctx, theme), WIDTH, None, |ui| {
            let title = RichText::new(format!("Move “{}”", ask.title)).size(17.0).color(theme.text_bright);
            ui.add(egui::Label::new(title).truncate());
            ui.add_space(10.0);
            let height = ctx.content_rect().height() * 0.45;
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for folder in std::iter::once("").chain(folders.iter().map(String::as_str)) {
                    if folder_row(ui, theme, folder, folder == current, row) {
                        picked = Some(folder.to_string());
                    }
                }
            });
            ui.add_space(10.0);
            let id = Id::new("nex-note-move-name");
            // The app lets go of every widget's focus each frame, so the field asks for it
            // back for as long as it is the one typed into.
            if ask.typing {
                ui.memory_mut(|m| m.request_focus(id));
            }
            let field = egui::TextEdit::singleline(&mut ask.name)
                .id(id)
                .hint_text("New folder (a/b for one inside another)")
                .desired_width(f32::INFINITY)
                .margin(Vec2::new(8.0, 6.0));
            let field = ui.add(field);
            ask.typing |= field.clicked();
            if field.changed() {
                ask.error = None;
            }
            if let Some(error) = &ask.error {
                ui.add_space(4.0);
                ui.label(RichText::new(error).color(theme.red));
            }
            ui.add_space(14.0);
            let button = |label: &str, fill: Color32, text: Color32| {
                let size = Vec2::new(if touch { 110.0 } else { 88.0 }, row);
                egui::Button::new(RichText::new(label).color(text)).fill(fill).corner_radius(row / 2.0).min_size(size)
            };
            // As tall as the buttons, or the modal grows to fill the window.
            let buttons = Vec2::new(ui.available_width(), row);
            ui.allocate_ui_with_layout(buttons, Layout::right_to_left(Align::Center), |ui| {
                let named = !ask.name.trim().is_empty();
                enter |= ui.add_enabled(named, button("Move", theme.accent, Color32::WHITE)).clicked();
                ui.add_space(6.0);
                cancel = ui.add(button("Cancel", Color32::from_white_alpha(18), theme.text_bright)).clicked();
            });
        });
        // The click or key that opened the dialog doesn't also act in it.
        if first {
            self.note_move.asking = Some(ask);
            ctx.request_repaint();
            return;
        }
        if cancel || escape || modal.backdrop_response.clicked() {
            self.note_move.drop_typed();
            ctx.request_repaint();
            return;
        }
        if picked.is_none() && enter && !ask.name.trim().is_empty() {
            match notes::clean_folder(&ask.name) {
                Ok(to) if to.is_empty() => ask.error = Some("Type a folder's name".to_string()),
                Ok(to) => picked = Some(to),
                Err(e) => ask.error = Some(e.to_string()),
            }
        }
        let Some(to) = picked else {
            self.note_move.asking = Some(ask);
            return;
        };
        self.note_move.drop_typed();
        let NoteMove { folder, file, identity, unsaved, .. } = ask;
        let handover = Handover::default();
        self.note_move.moving.push(Moving { folder, file, identity, to, panes: Vec::new(), saved: unsaved, handover, sent: None });
        self.note_move.ctx = Some(ctx.clone());
        self.advance_note_moves(ctx);
        ctx.request_repaint();
    }

    /// Every folder the listing of `folder` has notes in, and those they are in.
    fn note_folders(&self, folder: &Folder) -> Vec<String> {
        let mut found = BTreeSet::new();
        for note in self.project_notes.notes(folder).unwrap_or_default() {
            let mut at = notes::split(&note.file).0;
            while !at.is_empty() {
                found.insert(at.to_string());
                at = notes::split(at).0;
            }
        }
        // Only those that moving there would reach: a name `clean_folder` changes or refuses
        // is another folder, or none.
        found.retain(|f| notes::clean_folder(f).is_ok_and(|clean| clean == *f));
        let mut folders: Vec<String> = found.into_iter().collect();
        folders.sort_by_key(|f| f.to_lowercase());
        folders
    }

    /// Hold every pane of a note being moved, and start each move whose panes are all done
    /// reading and writing.
    pub(in crate::app) fn advance_note_moves(&mut self, ctx: &egui::Context) {
        let mut moves = std::mem::take(&mut self.note_move.moving);
        for m in &mut moves {
            let mut busy = false;
            for (id, pane) in self.panes.notes_mut() {
                let sent = m.sent.as_ref().is_some_and(|(file, identity)| pane.is_note(identity, file));
                if pane.folder() == &m.folder && (sent || pane.is_note(&m.identity, &m.file)) && !m.panes.contains(&id) {
                    m.panes.push(id);
                }
                if m.panes.contains(&id) {
                    if pane.saving() && !m.saved.contains(&id) {
                        m.saved.push(id);
                    }
                    pane.hold(m.handover.clone());
                    busy |= !pane.settled();
                }
            }
            if busy || m.sent.is_some() {
                continue;
            }
            // A save that ran may have renamed or changed the note: its pane knows. Else the
            // row does, as a pane that isn't shown reads nothing again.
            let known = m.panes.iter().filter_map(|id| Some((*id, self.panes.note(*id)?))).filter(|(_, p)| !p.file().is_empty());
            let changed = known.filter(|(id, p)| m.saved.contains(id) || p.file() != m.file);
            let now = changed.filter_map(|(_, p)| Some((p.file().to_string(), Identity::of(p.note()?)))).next();
            let (file, identity) = now.unwrap_or_else(|| (m.file.clone(), m.identity.clone()));
            m.sent = Some((file.clone(), identity.clone()));
            let folder = self.linked(m.folder.clone());
            self.project_notes.move_note(ctx, folder, file, identity, m.to.clone(), m.handover.clone());
        }
        self.note_move.moving = moves;
    }

    /// The moves that finished: the list and the note's panes follow, or a toast says why
    /// the note stayed.
    pub(in crate::app) fn finish_note_moves(&mut self, ctx: &egui::Context) {
        for moved in self.project_notes.poll_moved() {
            let at = self.note_move.moving.iter().position(|m| {
                m.folder == moved.folder && m.sent.as_ref().is_some_and(|(file, identity)| *file == moved.file && *identity == moved.identity)
            });
            let held = at.map(|at| self.note_move.moving.remove(at).panes).unwrap_or_default();
            let note = moved.result.as_ref().ok();
            if let Some(note) = note {
                if moved.from != moved.file {
                    self.project_notes.remove(&moved.folder, &moved.from);
                }
                self.project_notes.put(&moved.folder, &moved.file, note.clone());
                let lists: Vec<PaneId> = self.panes.ids(PaneKind::Agents).collect();
                for id in lists {
                    if let Some(list) = self.panes.agents_mut(id) {
                        list.note_moved(&moved.folder, &moved.file, &note.file);
                    }
                }
            }
            let mut followed = false;
            for (_, pane) in self.panes.notes_mut().filter(|(id, _)| held.contains(id)) {
                pane.release(note);
                followed = true;
            }
            if followed && note.is_some() {
                self.mark_session_dirty();
            }
            if let Err(e) = moved.result {
                let host = moved.folder.host().map(|h| h.target.host().to_string());
                let said = match (e.kind(), host) {
                    // An unusable folder name is `InvalidInput` too, and is said as it is.
                    (std::io::ErrorKind::InvalidInput, Some(host)) if e.to_string().starts_with(BAD_REQUEST) => {
                        format!("Couldn't move the note: the nex-host on {host} is too old for that. Update it.")
                    }
                    (std::io::ErrorKind::NotFound, _) => "Couldn't find the note to move: it was renamed or is already gone.".to_string(),
                    _ => format!("Couldn't move the note: {e}"),
                };
                self.toast_long(ctx, said);
            }
            ctx.request_repaint();
        }
    }
}

/// A folder's path as its row shows it, cut to what `fits` in the middle: its last folders and
/// its first tell it from others. A last name too long by itself is cut at its end, by the row.
fn row_label(folder: &str, fits: impl Fn(&str) -> bool) -> String {
    let parts: Vec<&str> = folder.split('/').collect();
    let whole = parts.join(" / ");
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if parts.len() == 1 || fits(&whole) {
        return whole;
    }
    let shorter = (2..parts.len()).map(|from| format!("{first} / \u{2026} / {}", parts[from..].join(" / "))).find(|s| fits(s));
    if let Some(shorter) = shorter {
        return shorter;
    }
    // The first name cut in its own middle, as names can differ only at their end.
    let between = if parts.len() == 2 { "" } else { " / \u{2026}" };
    let name: Vec<char> = first.chars().collect();
    let cut = (2..name.len()).rev().map(|keep| {
        let (head, tail) = (&name[..keep - keep / 2], &name[name.len() - keep / 2..]);
        format!("{}\u{2026}{}{between} / {last}", String::from_iter(head), String::from_iter(tail))
    });
    cut.into_iter().find(|s| fits(s)).unwrap_or_else(|| format!("\u{2026} / {last}"))
}

/// One folder of the list (empty: the notes folder's top): whether it was picked.
fn folder_row(ui: &mut egui::Ui, theme: &Theme, folder: &str, current: bool, height: f32) -> bool {
    let sense = if current { Sense::hover() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), sense);
    let mark = if current { 64.0 } else { 0.0 };
    let text = egui::Rect::from_min_max(egui::pos2(rect.left() + 32.0, rect.top()), egui::pos2(rect.right() - mark - 6.0, rect.bottom()));
    let font = egui::FontId::proportional(14.0);
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), theme.text).size().x <= text.width();
    let label = if folder.is_empty() { "Notes (no folder)".to_string() } else { row_label(folder, fits) };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !current, label.as_str()));
    let whole = folder.replace('/', " / ");
    let response = if folder.is_empty() || label == whole { response } else { response.on_hover_text(whole) };
    if !current && response.hovered() {
        ui.painter().rect_filled(rect, 6, Color32::from_white_alpha(16));
    }
    let color = if current { theme.text_dim } else { theme.text };
    let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::new(16.0, 13.0));
    icon_folder(ui.painter(), icon, color);
    let mut job = egui::text::LayoutJob::simple_singleline(label, font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(text.width());
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(text.left(), text.center().y - galley.size().y / 2.0), galley, color);
    if current {
        ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, "Current", font, theme.text_dim);
    }
    response.clicked()
}
