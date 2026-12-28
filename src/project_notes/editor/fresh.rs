//! The lines an agent changed that haven't been read yet: highlighted behind the text until
//! they have been on screen, in the focused pane, for as long as reading them takes. Which
//! ones they are comes from the note's index ([`Editor::set_fresh`]); the ones read here go
//! back there ([`Editor::take_read`]). Nothing of it is in the text.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use egui::{Painter, Pos2, Rangef, Rect, Ui};
use nex_host::notes::{FreshLine, line_hash};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::outside::words_of;
use crate::project_notes::editor::reading::Reading;
use crate::ui::theme::Theme;

/// Without input for this long (seconds) nobody is taken to be reading.
const ATTENTION: f64 = 60.0;
/// The most one frame adds to a line's time on screen (seconds).
const MAX_STEP: f64 = 1.0;
/// The time any block takes to be read, before its words (seconds).
const BASE_TIME: f64 = 3.0;
/// How fast words are read.
const WORDS_PER_SECOND: f64 = 4.0;
/// The longest a block takes to be read (seconds).
const MAX_TIME: f64 = 30.0;
/// The longest wait for the next frame while something is being read (seconds).
const MAX_WAIT: f64 = 0.5;
/// How long a read line's highlight takes to fade (seconds).
const FADE: f64 = 0.4;
/// How strong the highlight behind a line is.
const FILL_ALPHA: f32 = 0.12;
/// How strong the bar beside it is.
const BAR_ALPHA: f32 = 0.7;
/// How far right of the column the bar is, and its width (at zoom 1): the left margin has the
/// fold arrows and the headings' markers. A folded line's `…` can reach here; the bar leaves
/// room for it.
const BAR_OUT: f32 = 6.0;
const BAR_WIDTH: f32 = 2.0;
/// How much of a line's top or bottom may be cut off with the line still shown whole.
const CUT: f32 = 2.0;

/// One highlighted line.
struct Mark {
    /// What the note's index knows it by ([`FreshLine::id`]).
    index_id: u64,
    /// The line's text when it was marked: with other text it is no longer the agent's.
    text: String,
    /// How long it has been read so far (seconds).
    on_screen: f64,
    /// The parts of the line that have been on screen, as fractions of its height, in order
    /// and apart.
    shown: Vec<(f32, f32)>,
    /// The agent's version of the line, when its change and the user's were put together (see
    /// `outside`): undo and redo take the user's part out and back, and the mark stays.
    theirs: Option<String>,
}

impl Mark {
    /// The line has the user's words too. The index doesn't know such a line once it is saved,
    /// so [`set_fresh`](Editor::set_fresh) keeps the mark though it isn't listed.
    fn woven(&self) -> bool {
        self.theirs.as_ref().is_some_and(|t| *t != self.text)
    }

    /// Whether `line` still has something of the agent's version.
    fn has_theirs(&self, line: &str) -> bool {
        self.theirs.as_ref().is_some_and(|t| t == line || words_of(t).any(|w| words_of(line).any(|l| l == w)))
    }

    /// The part of the line from `from` to `to` is on screen.
    fn show(&mut self, from: f32, to: f32) {
        let mut all = (from, to);
        self.shown.retain(|&(a, b)| {
            let apart = b < all.0 || a > all.1;
            if !apart {
                all = (all.0.min(a), all.1.max(b));
            }
            apart
        });
        self.shown.push(all);
        self.shown.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// Whether all of the line, `height` tall, has been on screen.
    fn all_shown(&self, height: f32) -> bool {
        let cut = CUT / height.max(1.0);
        matches!(self.shown[..], [(from, to)] if from <= cut && to >= 1.0 - cut)
    }
}

/// A read line whose highlight is going.
struct Fading {
    id: u64,
    text: String,
    since: f64,
}

/// The highlighted lines, and what has been read of them.
#[derive(Default)]
pub(super) struct Fresh {
    /// The marks, by line id.
    marks: HashMap<u64, Mark>,
    /// The marks of lines the user took out, by the id the line had: an undo or a paste may bring
    /// them back. Until then only a save says they are gone.
    lost: Vec<(u64, Mark)>,
    /// The text the marks were last [settled](Editor::settle_fresh) in: its edit count, and each
    /// line's id and hash.
    edits: u64,
    then: HashMap<u64, u64>,
    /// The user's own lines (id and hash) that went or were changed since the marks were set:
    /// one that an undo brings back is still theirs.
    gone: HashSet<(u64, u64)>,
    /// The lines whose whole text the edit under way takes out, and whether it is an undo or a
    /// redo: neither changes a line of the agent's into one of the user's.
    taken: HashSet<u64>,
    pub(super) undoing: bool,
    /// The lines read, and those the user changed (theirs now), not yet taken: their ids in the
    /// index.
    read: Vec<u64>,
    mine: Vec<u64>,
    fading: Vec<Fading>,
    /// The last frame's time, and the marked lines that were being read in it.
    seen_at: f64,
    reading: Vec<u64>,
    /// The pane and its window had the keyboard in the last frame.
    was_focused: bool,
    /// When the user last did something in this pane.
    acted_at: Option<f64>,
    /// They edited or moved the caret since the last frame, which a phone's keyboard does without
    /// an input event.
    pub(super) acted: bool,
}

#[cfg(test)]
impl Editor {
    /// The texts of the marks, each of which has to be on its line.
    pub(super) fn fresh_marks(&self) -> Vec<String> {
        let on_its_line = |(id, mark): (&u64, &Mark)| {
            let line = self.ids.iter().position(|i| i == id).expect("a mark on a line that is gone");
            assert_eq!(self.lines[line], mark.text, "a mark on a changed line");
            mark.text.clone()
        };
        self.fresh.marks.iter().map(on_its_line).collect()
    }

    /// [`take_read`](Self::take_read), what was read apart from what the user changed.
    pub(super) fn take_read_and_mine(&mut self) -> (Vec<u64>, Vec<u64>) {
        (std::mem::take(&mut self.fresh.read), std::mem::take(&mut self.fresh.mine))
    }
}

impl Editor {
    /// Highlight `lines` of the text as it is now, in place of the ones highlighted before.
    pub fn set_fresh(&mut self, lines: &[FreshLine]) {
        let mut old = std::mem::take(&mut self.fresh.marks);
        for f in lines {
            let Some(text) = self.lines.get(f.line).filter(|l| line_hash(l) == f.hash) else { continue };
            let id = self.ids[f.line];
            let same = old.remove(&id).filter(|m| m.index_id == f.id && m.text == *text);
            let mark = same.unwrap_or_else(|| Mark { index_id: f.id, text: text.clone(), on_screen: 0.0, shown: Vec::new(), theirs: None });
            self.fresh.marks.insert(id, mark);
        }
        for (id, mark) in old.into_iter().filter(|(_, m)| m.woven()) {
            if self.ids.iter().position(|i| *i == id).is_some_and(|line| self.lines[line] == mark.text) {
                self.fresh.marks.entry(id).or_insert(mark);
            }
        }
        self.fresh.lost.clear();
        self.fresh.gone.clear();
        self.fresh.edits = self.edits;
        self.fresh.then = if self.fresh.marks.is_empty() { HashMap::new() } else { self.line_hashes() };
        let marks = &self.fresh.marks;
        self.fresh.fading.retain(|f| !marks.contains_key(&f.id));
    }

    /// The marks on these lines, by id, are of woven lines: each with the agent's version.
    pub(super) fn mark_woven(&mut self, lines: Vec<(u64, String)>) {
        for (id, theirs) in lines {
            if let Some(mark) = self.fresh.marks.get_mut(&id) {
                mark.theirs = Some(theirs);
            }
        }
    }

    /// A new load keeps no woven mark.
    pub(super) fn forget_woven(&mut self) {
        self.fresh.marks.retain(|_, m| !m.woven());
        self.fresh.marks.values_mut().for_each(|m| m.theirs = None);
    }

    /// The lines read since the last call, and those the user changed, by their ids in the
    /// note's index, which is to forget them. (A save takes away the changed ones too, but one
    /// changed back before it leaves nothing to save.) Lines taken out aren't told: by the save
    /// they may be back.
    pub fn take_read(&mut self) -> Vec<u64> {
        let mut read = std::mem::take(&mut self.fresh.read);
        read.append(&mut self.fresh.mine);
        read
    }

    /// The text was replaced by the file's: highlights of lines that aren't in it go, which says
    /// nothing about who changed them.
    pub(super) fn fresh_reloaded(&mut self) {
        let mine = self.fresh.mine.len();
        self.settle_fresh();
        self.fresh.mine.truncate(mine);
        self.fresh.lost.clear();
        self.fresh.gone.clear();
    }

    /// The user changed the text.
    pub(super) fn fresh_edited(&mut self) {
        self.fresh.acted = true;
        self.settle_fresh();
        self.fresh.taken.clear();
        self.fresh.undoing = false;
    }

    /// The user is about to take `a..b` out of the text.
    pub(super) fn fresh_taken_out(&mut self, a: Pos, b: Pos) {
        if self.fresh.marks.is_empty() {
            return;
        }
        for line in a.line..=b.line {
            let whole = (line > a.line || a.col == 0) && (line < b.line || b.col >= model::line_len(&self.lines, line));
            if whole {
                self.fresh.taken.insert(self.ids[line]);
            }
        }
    }

    fn line_hashes(&self) -> HashMap<u64, u64> {
        self.ids.iter().copied().zip(self.lines.iter().map(|l| line_hash(l))).collect()
    }

    /// The text was edited: each mark stays with its line, and goes along when the line's text is
    /// moved to a line that is new (cut and pasted, or pushed down by an Enter before it). One
    /// whose text was changed is the user's now. One taken out may come back.
    fn settle_fresh(&mut self) {
        if self.fresh.edits == self.edits || (self.fresh.marks.is_empty() && self.fresh.lost.is_empty()) {
            return;
        }
        self.fresh.edits = self.edits;
        let now = self.line_hashes();
        let then = std::mem::replace(&mut self.fresh.then, now);
        let now = &self.fresh.then;
        // A change that took lines out joined what was left of them: a line it changed wasn't
        // edited for itself, and an undo brings it back.
        let took_out = then.keys().any(|id| !now.contains_key(id));

        for (id, hash) in &then {
            let was_marked = self.fresh.marks.get(id).is_some_and(|m| line_hash(&m.text) == *hash);
            if !was_marked && now.get(id) != Some(hash) {
                self.fresh.gone.insert((*id, *hash));
            }
        }

        let text_of: HashMap<u64, &str> = self.ids.iter().copied().zip(self.lines.iter().map(String::as_str)).collect();
        let marked = std::mem::take(&mut self.fresh.marks).into_iter().map(|(id, mark)| (id, mark, true));
        let lost = std::mem::take(&mut self.fresh.lost).into_iter().map(|(id, mark)| (id, mark, false));
        let mut homeless: Vec<(u64, Mark, bool)> = Vec::new();
        for (id, mut mark, was_marked) in marked.chain(lost) {
            let line = text_of.get(&id).filter(|_| !self.fresh.marks.contains_key(&id));
            if let Some(line) = line.filter(|l| **l == mark.text || self.fresh.undoing && mark.has_theirs(l)) {
                if *line != mark.text {
                    mark.text = line.to_string();
                    mark.shown.clear();
                }
                self.fresh.marks.insert(id, mark);
            } else {
                homeless.push((id, mark, was_marked));
            }
        }
        if homeless.is_empty() {
            return;
        }
        // The lines that got the text of one, unless there are more of them: some are the user's.
        let mut places: HashMap<&str, Vec<u64>> = HashMap::new();
        for (id, text) in self.ids.iter().zip(&self.lines) {
            let new = then.get(id) != now.get(id) && !self.fresh.marks.contains_key(id);
            let back = self.fresh.gone.contains(&(*id, now[id]));
            if new && !back && homeless.iter().any(|(_, mark, _)| mark.text == *text) {
                places.entry(text).or_default().push(*id);
            }
        }
        places.retain(|text, ids| ids.len() <= homeless.iter().filter(|(_, mark, _)| mark.text == **text).count());
        for (id, mark, was_marked) in homeless {
            let place = places.get_mut(mark.text.as_str()).filter(|ids| !ids.is_empty()).map(|ids| ids.remove(0));
            if let Some(place) = place {
                self.fresh.marks.insert(place, mark);
            } else if was_marked && !took_out && !self.fresh.undoing && !self.fresh.taken.contains(&id) && now.contains_key(&id) {
                self.fresh.mine.push(mark.index_id);
            } else {
                self.fresh.lost.push((id, mark));
            }
        }
    }

    /// This frame of the reading of the highlighted lines (after it is laid out and scrolled).
    pub(super) fn follow_fresh(&mut self, ui: &Ui, rect: Rect, focused: bool, animate: bool) {
        let (now, window, input) = ui.input(|i| (i.time, i.focused, !i.events.is_empty()));
        // Behind a dialog the pane keeps the focus, but nobody reads there.
        let focused = focused && window && ui.ctx().memory(|m| m.top_modal_layer().is_none());
        let fresh = &mut self.fresh;
        let acted = std::mem::take(&mut fresh.acted);
        // Following the Reading aid is reading, with the hands off.
        let following = self.reading.as_ref().is_some_and(Reading::playing);
        if focused && (input || acted || following || !fresh.was_focused) {
            fresh.acted_at = Some(now);
        }
        fresh.was_focused = focused;
        let step = (now - fresh.seen_at).clamp(0.0, MAX_STEP);
        fresh.seen_at = now;
        let before = std::mem::take(&mut fresh.reading);
        if fresh.marks.is_empty() && fresh.fading.is_empty() {
            return;
        }
        self.settle_fresh();
        let lines = &self.lines;
        let line_of: HashMap<u64, usize> = self.ids.iter().enumerate().map(|(line, id)| (*id, line)).collect();
        let fresh = &mut self.fresh;
        fresh.fading.retain(|f| now - f.since < FADE && line_of.get(&f.id).is_some_and(|line| lines[*line] == f.text));
        for id in before {
            if let Some(mark) = fresh.marks.get_mut(&id) {
                mark.on_screen += step;
            }
        }
        let attentive = focused && fresh.acted_at.is_some_and(|t| now - t <= ATTENTION);
        if let Some((_, lay)) = self.view.as_ref().filter(|_| attentive) {
            let view = self.scroll.pos..self.scroll.pos + rect.height();
            // The marked lines on screen: whether each fills enough of it to be read now, and
            // whether it is taller than all of it.
            let mut on_screen: Vec<(usize, u64, bool, bool)> = Vec::new();
            for (&id, mark) in &mut fresh.marks {
                let Some(&line) = line_of.get(&id) else { continue };
                let Some(l) = lay.lines.get(line).filter(|l| !l.hidden && l.height > 0.0) else { continue };
                let height = l.reach();
                let (from, to) = (l.top.max(view.start), (l.top + height).min(view.end));
                if to <= from {
                    continue;
                }
                mark.show((from - l.top) / height, (to - l.top) / height);
                on_screen.push((line, id, to - from >= 0.5 * height.min(rect.height()), height > rect.height()));
            }
            on_screen.sort_unstable();
            let words = |line: usize| lines[line].split_whitespace().count();
            let time_for = |words: usize| (BASE_TIME + words as f64 / WORDS_PER_SECOND).min(MAX_TIME);
            let need = time_for(on_screen.iter().filter(|(_, _, read, _)| *read).map(|(line, ..)| words(*line)).sum());
            let mut wait = f64::INFINITY;
            let mut any_read = false;
            for (line, id, being_read, tall) in on_screen {
                // Of a tall line that has had its time, the end may be all that was missing.
                if !being_read && !tall {
                    continue;
                }
                let need = if being_read { need } else { time_for(words(line)) };
                let Some(mark) = fresh.marks.get(&id) else { continue };
                // The steps are sums of floats: a hair short is there.
                let left = need - mark.on_screen;
                if left > 1e-6 {
                    if being_read {
                        wait = wait.min(left);
                        fresh.reading.push(id);
                    }
                    continue;
                }
                if !mark.all_shown(lay.lines[line].reach()) {
                    continue;
                }
                let Some(mark) = fresh.marks.remove(&id) else { continue };
                any_read = true;
                fresh.read.push(mark.index_id);
                if animate {
                    fresh.fading.push(Fading { id, text: mark.text, since: now });
                }
            }
            if any_read {
                ui.ctx().request_repaint();
            }
            if wait.is_finite() {
                ui.ctx().request_repaint_after(Duration::from_secs_f64(wait.min(MAX_WAIT)));
            }
        }
        if !fresh.fading.is_empty() {
            ui.ctx().request_repaint();
        }
    }

    /// The highlights, to go under the text.
    pub(super) fn paint_fresh(&self, p: &Painter, origin: Pos2, t: &Theme) {
        let Some((_, lay)) = &self.view else { return };
        if self.fresh.marks.is_empty() && self.fresh.fading.is_empty() {
            return;
        }
        let now = p.ctx().input(|i| i.time);
        // Runs of highlighted lines: top, bottom and how much of the highlight is left.
        let mut runs: Vec<(f32, f32, f32)> = Vec::new();
        // Whether only blank and folded lines came since the last run.
        let mut open = false;
        let mut dots: Vec<Rect> = Vec::new();
        for (n, ((line, id), text)) in lay.lines.iter().zip(&self.ids).zip(&self.lines).enumerate() {
            if line.hidden {
                continue;
            }
            let strength = if self.fresh.marks.get(id).is_some_and(|m| m.text == *text) {
                Some(1.0)
            } else {
                let fading = self.fresh.fading.iter().find(|f| f.id == *id && f.text == *text);
                fading.map(|f| (1.0 - (now - f.since) / FADE) as f32).filter(|left| *left > 0.0)
            };
            let Some(strength) = strength else {
                open &= text.trim().is_empty();
                continue;
            };
            dots.extend(lay.fold_dots(n).map(|r| r.translate(origin.to_vec2())));
            let bottom = line.top + line.reach();
            // A table's header can reach over its first row, which isn't to be filled twice.
            let top = runs.last().map_or(line.top, |run| run.1.max(line.top));
            match runs.last_mut() {
                Some(run) if open && run.2 == strength => run.1 = run.1.max(bottom),
                _ if bottom > top => runs.push((top, bottom, strength)),
                _ => {}
            }
            open = true;
        }
        let clip = p.clip_rect();
        let bar_left = (origin.x + lay.width + BAR_OUT * lay.zoom).min(clip.right() - BAR_WIDTH * lay.zoom);
        for (top, bottom, strength) in runs {
            let (top, bottom) = (origin.y + top, origin.y + bottom);
            if bottom < clip.top() || top > clip.bottom() {
                continue;
            }
            let column = Rect::from_min_max(Pos2::new(origin.x, top), Pos2::new(origin.x + lay.width, bottom));
            p.rect_filled(column, 0.0, t.green.gamma_multiply(FILL_ALPHA * strength));
            let bar = Rect::from_min_max(Pos2::new(bar_left, top), Pos2::new(bar_left + BAR_WIDTH * lay.zoom, bottom));
            let mut from = top;
            for gap in dots.iter().filter(|r| r.intersects(bar)).map(|r| r.y_range()).chain([Rangef::point(bottom)]) {
                if gap.min > from {
                    let piece = Rect::from_x_y_ranges(bar.x_range(), from..=gap.min);
                    p.rect_filled(piece, 0.0, t.green.gamma_multiply(BAR_ALPHA * strength));
                }
                from = from.max(gap.max);
            }
        }
    }
}
