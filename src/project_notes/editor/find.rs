//! Find in the note: the query, its matches in the source lines, and the current one, which is
//! also the editor's selection.

use egui::{Key, Modifiers, Painter, Pos2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::view::Layout;
use crate::render::{CURRENT_MATCH_BG, MATCH_BG};
use crate::ui::search_bar::{SEARCH_ROOM, SearchField};
use crate::ui::theme::Theme;

/// The search of a note, while its field is open.
pub struct Find {
    /// What is searched for.
    pub(super) query: String,
    /// Where typing searches from.
    pub(super) from: Pos,
    /// Each match's start and end, top first.
    pub(super) matches: Vec<(Pos, Pos)>,
    /// The current match.
    pub(super) index: Option<usize>,
    /// The editor's edit count the matches were found in.
    edits: u64,
    /// The folds the current match opened (their lines' ids), closed again when it moves on.
    pub(super) opened: Vec<u64>,
    /// The caret and anchor as the search last left them.
    left: (Pos, Option<Pos>),
}

/// What the open field had in a text that is about to be replaced.
pub(super) struct Reload {
    /// The current match's line id and start, when it is what was selected.
    selected: Option<(u64, Pos)>,
    /// Where typing searched from, and its line's id.
    from: (u64, Pos),
    /// The caret, and its line's id.
    caret: (u64, Pos),
}

/// Where `query` is in `lines`: literal text within a line, not overlapping. The case counts only
/// when the query has a capital, as in the terminal.
fn matches_in(lines: &[String], query: &str) -> Vec<(Pos, Pos)> {
    let query: Vec<char> = query.chars().collect();
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    let exact = query.iter().any(|c| c.is_uppercase());
    let same = |(a, b): (&char, &char)| a == b || !exact && a.to_lowercase().eq(b.to_lowercase());
    for (line, text) in lines.iter().enumerate() {
        // Char by char, so the columns are the source's.
        let chars: Vec<char> = text.chars().collect();
        let mut col = 0;
        while col + query.len() <= chars.len() {
            if chars[col..].iter().zip(&query).all(same) {
                out.push((Pos::new(line, col), Pos::new(line, col + query.len())));
                col += query.len();
            } else {
                col += 1;
            }
        }
    }
    out
}

impl Editor {
    /// Open the search field.
    pub(super) fn open_find(&mut self) {
        let from = self.selection().map_or(self.caret, |(start, _)| start);
        let left = (self.caret, self.anchor);
        self.find = Some(Find { query: String::new(), from, matches: Vec::new(), index: None, edits: self.edits, opened: Vec::new(), left });
        // The field takes a strip above the text: a scrolled note's text stays where it is.
        if self.scroll.pos > 0.0 {
            self.scroll.set(self.scroll.pos + SEARCH_ROOM);
        }
    }

    /// Whether the search field is open.
    pub fn finding(&self) -> bool {
        self.find.is_some()
    }

    /// Close the search field, leaving the selection where it is.
    pub fn close_find(&mut self) {
        if self.find.take().is_some() && self.scroll.pos > 0.0 {
            self.scroll.set((self.scroll.pos - SEARCH_ROOM).max(0.0));
        }
    }

    /// What the search field shows, while it is open.
    pub fn find_field(&self) -> Option<SearchField<'_>> {
        self.find.as_ref().map(|f| SearchField { query: &f.query, index: f.index, count: f.matches.len() })
    }

    /// A key while the search field is open: `Some` is whether it used it. `None` while closed.
    pub(super) fn find_key(&mut self, key: Key, modifiers: Modifiers) -> Option<bool> {
        self.find.as_ref()?;
        if key == Key::Escape || key == Key::F && Editor::wants(key, modifiers) {
            self.close_find();
            return Some(true);
        }
        // With other modifiers these are the app's (Ctrl+Alt+arrows move the focus).
        if key != Key::F3 && !Editor::wants(key, modifiers) {
            return Some(false);
        }
        match key {
            Key::Backspace => {
                self.follow_caret();
                if let Some(find) = &mut self.find {
                    find.query.pop();
                }
                self.search();
            }
            Key::Enter | Key::F3 => self.find_step(!modifiers.shift),
            Key::ArrowDown => self.find_step(true),
            Key::ArrowUp => self.find_step(false),
            // The note isn't edited while the field is open.
            _ => return Some(Editor::wants(key, modifiers)),
        }
        Some(true)
    }

    /// Text typed or pasted while the search field is open goes into it; whether it did.
    pub(super) fn find_type(&mut self, text: &str) -> bool {
        self.follow_caret();
        let Some(find) = &mut self.find else { return false };
        find.query.extend(text.chars().take_while(|c| !matches!(c, '\n' | '\r')));
        self.search();
        true
    }

    /// When the caret has been put elsewhere since, typing searches from there.
    fn follow_caret(&mut self) {
        let from = self.selection().map_or(self.caret, |(start, _)| start);
        if let Some(find) = &mut self.find
            && find.left != (self.caret, self.anchor)
        {
            find.from = from;
        }
    }

    /// Search again for a changed query, and go to the first match from where the search began.
    fn search(&mut self) {
        let Some(find) = &mut self.find else { return };
        find.matches = matches_in(&self.lines, &find.query);
        find.edits = self.edits;
        find.from = model::clamp(&self.lines, find.from);
        find.index = None;
        find.left = (self.caret, self.anchor);
        if !find.matches.is_empty() {
            let first = find.matches.iter().position(|m| m.0 >= find.from).unwrap_or(0);
            self.select_match(first);
        }
    }

    /// Go to the next match (`down`) or the one before, from the current one or, when the caret
    /// has been put elsewhere, from there.
    fn find_step(&mut self, down: bool) {
        self.refresh_find();
        let selection = self.selection();
        let Some(find) = &self.find else { return };
        let count = find.matches.len();
        if count == 0 {
            return;
        }
        let next = match find.index.filter(|&i| selection == Some(find.matches[i])) {
            Some(i) if down => (i + 1) % count,
            Some(i) => (i + count - 1) % count,
            None if down => find.matches.iter().position(|m| m.0 >= self.caret).unwrap_or(0),
            None => {
                let before = selection.map_or(self.caret, |(start, _)| start);
                find.matches.iter().rposition(|m| m.0 < before).unwrap_or(count - 1)
            }
        };
        self.select_match(next);
        if let Some(find) = &mut self.find {
            find.from = find.matches[next].0;
        }
    }

    /// Make match `index` the current one and the selection, in sight: what the last one opened
    /// is folded again.
    fn select_match(&mut self, index: usize) {
        let Some(find) = &mut self.find else { return };
        find.index = Some(index);
        let (start, end) = find.matches[index];
        self.anchor = Some(start);
        self.caret = end;
        self.typing = false;
        self.pref_x = None;
        self.reveal_caret = true;
        find.left = (self.caret, self.anchor);
        let opened = std::mem::take(&mut find.opened);
        self.refold(&opened);
        let mut folded = self.folded_ids();
        self.show_lines(start.line..start.line + 1);
        let still = self.folded_ids();
        folded.retain(|id| !still.contains(id));
        if let Some(find) = &mut self.find {
            find.opened = folded;
        }
    }

    /// Search again when the text has changed under the field, moving nothing.
    pub(super) fn refresh_find(&mut self) {
        // A fold closed by hand since the match opened it is the user's now.
        if self.find.as_ref().is_some_and(|f| !f.opened.is_empty()) {
            let folded = self.folded_ids();
            if let Some(find) = &mut self.find {
                find.opened.retain(|id| !folded.contains(id));
            }
        }
        let selection = self.selection();
        let Some(find) = &mut self.find else { return };
        if find.edits == self.edits {
            return;
        }
        find.matches = matches_in(&self.lines, &find.query);
        find.edits = self.edits;
        find.from = model::clamp(&self.lines, find.from);
        let selected = find.matches.iter().position(|&m| selection == Some(m));
        let last = find.matches.len().checked_sub(1);
        find.index = last.map(|last| selected.unwrap_or_else(|| find.index.unwrap_or(0).min(last)));
    }

    /// Before the text is replaced: what of the search has to follow its line. `None` while the
    /// field is closed.
    pub(super) fn before_reload(&mut self) -> Option<Reload> {
        self.refresh_find();
        let selection = self.selection();
        let find = self.find.as_ref()?;
        let current = find.index.map(|i| find.matches[i]).filter(|&m| selection == Some(m));
        let id = |pos: Pos| self.ids[pos.line];
        Some(Reload { selected: current.map(|(start, _)| (id(start), start)), from: (id(find.from), find.from), caret: (id(self.caret), self.caret) })
    }

    /// Search the new text at once, as keys can come before a frame: a selected match stays
    /// selected where its line went (the nearest one on it), or the next one in sight is, else
    /// nothing, and the caret goes with its line. Nothing scrolls and no fold opens.
    pub(super) fn after_reload(&mut self, was: Option<Reload>) {
        let Some(was) = was else { return };
        let hidden = self.folded_away();
        let Some(find) = &mut self.find else { return };
        find.matches = matches_in(&self.lines, &find.query);
        find.edits = self.edits;
        // A position on the line that had `id`, or at the start of what took a deleted one's place.
        let ids = &self.ids;
        let moved = |id: u64, at: Pos| ids.iter().position(|&i| i == id).map_or(Pos::new(at.line, 0), |line| Pos::new(line, at.col));
        find.from = model::clamp(&self.lines, moved(was.from.0, was.from.1));
        find.index = match was.selected {
            Some((id, at)) => {
                let place = moved(id, at);
                let in_sight = |m: &(Pos, Pos)| !hidden[m.0.line];
                let line = ids.iter().position(|&i| i == id);
                let all = || find.matches.iter().enumerate().filter(|(_, m)| in_sight(m));
                let on_it = all().filter(|(_, m)| Some(m.0.line) == line);
                let nearest = on_it.min_by_key(|(_, m)| m.0.col.abs_diff(at.col)).map(|(i, _)| i);
                let next = || all().find(|(_, m)| m.0 >= place).map(|(i, _)| i);
                nearest.or_else(next).or_else(|| find.matches.iter().position(in_sight))
            }
            None => find.matches.len().checked_sub(1).map(|last| find.index.unwrap_or(0).min(last)),
        };
        let selected = was.selected.and(find.index).map(|i| find.matches[i]);
        let caret = model::clamp(&self.lines, moved(was.caret.0, was.caret.1));
        self.anchor = selected.map(|m| m.0);
        self.caret = match selected {
            Some((_, end)) => end,
            None => self.in_sight(caret),
        };
        self.pref_x = None;
        if let Some(find) = &mut self.find {
            find.left = (self.caret, self.anchor);
        }
    }

    /// [`after_reload`](Self::after_reload) for a change merged into the text, where the caret
    /// and selection have been put where they went: a selected match still goes by the search's
    /// rule, and without one they stay.
    pub(super) fn after_merge(&mut self, was: Option<Reload>) {
        let placed = was.as_ref().is_some_and(|w| w.selected.is_none()).then_some((self.caret, self.anchor));
        self.after_reload(was);
        if let Some(placed) = placed {
            (self.caret, self.anchor) = placed;
            if let Some(find) = &mut self.find {
                find.left = placed;
            }
        }
    }

    /// Highlight the matches on screen. The current one is left to be painted as the selection,
    /// with the theme returned, unless something else is selected.
    pub(super) fn paint_matches(
        &self,
        p: &Painter,
        lay: &Layout,
        origin: Pos2,
        t: &Theme,
        selection: Option<(Pos, Pos)>,
    ) -> Option<(Theme, (Pos, Pos))> {
        let find = self.find.as_ref()?;
        let current = find.index.map(|i| find.matches[i]);
        let as_selection = current.filter(|&c| selection.is_none_or(|s| s == c));
        let clip = p.clip_rect();
        // Long notes have many matches: only those on screen are measured.
        for &(start, end) in &find.matches {
            let Some(line) = lay.lines.get(start.line) else { continue };
            if origin.y + line.top + line.reach() < clip.top() || origin.y + line.top > clip.bottom() {
                continue;
            }
            if as_selection == Some((start, end)) {
                continue;
            }
            let color = if current == Some((start, end)) { CURRENT_MATCH_BG } else { MATCH_BG };
            for r in lay.selection_rects(start, end) {
                p.rect_filled(r.translate(origin.to_vec2()), 0.0, color);
            }
        }
        as_selection.map(|found| {
            let mut theme = t.clone();
            theme.selection = CURRENT_MATCH_BG;
            // Dark on the bright background, as in the terminal.
            theme.selection_text = Some(t.card.to_opaque());
            (theme, found)
        })
    }
}
