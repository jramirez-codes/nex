//! The run's steps while the search field is open: whatever is done, the field's keys change no
//! text, what is selected is the match the field shows unless the user moved it, and the folds
//! keep to the rules (see `checks`).

use egui::Key;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold::fold_range;
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::project_notes::editor::tests::rules::checks::{Allowed, State, check, check_markers};
use crate::project_notes::editor::tests::rules::random::{aim, line, reloaded};
use crate::project_notes::editor::tests::rules::run::{ALT, COMMAND, COMMAND_SHIFT, EDITS, MOVES, Run, settle};
use crate::project_notes::editor::tests::{NONE, SHIFT};

/// The match the field shows.
fn shown(run: &Run) -> Option<(Pos, Pos)> {
    let find = run.e.find.as_ref()?;
    find.index.map(|i| find.matches[i])
}

/// After a key of the field: only the folds the last match `opened` may close, and only one over
/// the current match open.
fn check_steps(e: &Editor, was: &State, opened: &[u64]) {
    let now = State::of(e);
    if !now.fold.iter().enumerate().any(|(l, f)| *f == Some(true) && was.fold[l] == Some(false)) {
        return check(e, was, Allowed::Edit);
    }
    for l in 0..now.lines.len() {
        match (was.fold[l], now.fold[l]) {
            (Some(false), Some(true)) => assert!(opened.contains(&e.ids[l]), "line {l} was folded by a search"),
            (Some(true), Some(false)) => {
                let over = fold_range(&now.lines, &now.kinds, l).is_some_and(|r| r.contains(&e.caret.line));
                assert!(over, "line {l} was opened by a search for nothing");
            }
            _ => {}
        }
    }
    assert!(!now.hidden[e.caret.line], "the match is out of sight");
}

/// After a click or a toggle: at most one fold changed, and nothing else went out of sight.
fn check_toggle(e: &Editor, was: &State) {
    let now = State::of(e);
    let changed = (0..now.lines.len()).find(|&l| was.fold[l].is_some() && was.fold[l] != now.fold[l]);
    check(e, was, changed.map_or(Allowed::Edit, Allowed::Toggle));
}

/// Right after a reload with the field open: a fold with nothing in it that was in sight stays
/// folded, and a match that was selected on the line with id `own` still is, if that has one in
/// sight.
fn check_reload(e: &mut Editor, was: &State, folded: &[u64], own: Option<u64>) {
    let kinds = model::classify(&e.lines);
    let still = e.folded_ids();
    let seen = |id: &u64| was.ids.iter().position(|i| i == id).is_some_and(|l| !was.hidden[l]);
    let was_code = |id: &u64| was.ids.iter().position(|i| i == id).is_some_and(|l| was.kinds[l] == LineKind::Code);
    for id in folded.iter().filter(|id| !was_code(id)) {
        let Some(line) = e.ids.iter().position(|i| i == id) else { continue };
        let Some(range) = fold_range(&e.lines, &kinds, line) else { continue };
        assert!(still.contains(id) || e.ids[range].iter().any(seen), "the reload opened the fold of line {line}");
    }
    let hidden = e.hidden_lines();
    let find = e.find.as_ref().expect("the field is open");
    if let Some(line) = own.and_then(|own| e.ids.iter().position(|i| *i == own))
        && !hidden[line]
        && find.matches.iter().any(|m| m.0.line == line)
    {
        assert_eq!(e.caret.line, line, "the match left its line");
    }
}

impl Run {
    /// One step with the field open.
    pub(super) fn step_finding(&mut self) {
        let text = self.e.text();
        let record = (self.e.edits, self.e.undo.len(), self.e.redo.len());
        let was = (self.e.caret, self.e.anchor);
        let shown_before = State::of(&self.e);
        let opened = self.e.find.as_ref().map_or(Vec::new(), |f| f.opened.clone());
        let what = self.r.below(16);
        match what {
            // The field's own input: it changes no text, and moves only to the match it shows.
            0..=7 => {
                match what {
                    0 | 1 => {
                        let typed = self.r.pick(&["a", "e", "d", "-", "#", "1", " ", "i@"]);
                        self.say(&format!("find types {typed:?}"));
                        self.e.insert_text(typed);
                    }
                    2 => {
                        let text = line(&mut self.r, &mut self.n);
                        self.say(&format!("find pastes {text:?}"));
                        self.e.paste(&text);
                    }
                    3 => {
                        self.say("find cuts");
                        assert_eq!(self.e.cut(), None);
                    }
                    _ => {
                        let (key, mods) = if self.r.below(2) == 0 {
                            (self.r.pick(&MOVES), self.r.pick(&[NONE, SHIFT, ALT, COMMAND, COMMAND_SHIFT]))
                        } else {
                            self.r.pick(&EDITS)
                        };
                        self.say(&format!("find {key:?} {mods:?}"));
                        self.e.key(key, mods);
                    }
                }
                self.rig.frame(&mut self.e, vec![]);
                assert_eq!(self.e.text(), text, "searching changed the note");
                assert_eq!((self.e.edits, self.e.undo.len(), self.e.redo.len()), record);
                if (self.e.caret, self.e.anchor) != was {
                    assert_eq!(self.e.selection(), shown(self), "selected something else");
                }
                check_steps(&self.e, &shown_before, &opened);
            }
            8 | 9 => {
                let was_shown = shown(self).filter(|m| self.e.selection() == Some(*m));
                let text = reloaded(&mut self.r, &self.e, &mut self.n);
                self.say(&format!("find: reloaded as {text:?}"));
                let folded = self.e.folded_ids();
                let own = was_shown.map(|m| self.e.ids[m.0.line]);
                self.e.set_text(&text);
                check_reload(&mut self.e, &shown_before, &folded, own);
                // Before any frame: Esc and typing can come first.
                match was_shown {
                    Some(_) => assert_eq!(self.e.selection(), shown(self), "not the match the field shows"),
                    None => assert_eq!(self.e.selection(), None),
                }
                self.rig.frame(&mut self.e, vec![]);
                if was_shown.is_some() {
                    assert_eq!(self.e.selection(), shown(self));
                }
                check(&self.e, &shown_before, Allowed::Edit);
            }
            // What the user does around the field.
            10 => {
                let at = aim(&mut self.r, &self.rig, &self.e, None);
                self.say(&format!("find: click at {at:?}"));
                self.rig.click(&mut self.e, at);
                check_toggle(&self.e, &shown_before);
            }
            11 => {
                let l = self.r.below(self.e.lines.len());
                self.say(&format!("find: toggle the fold of {l}"));
                self.e.toggle_fold(l);
                self.rig.frame(&mut self.e, vec![]);
                check_toggle(&self.e, &shown_before);
            }
            12 => {
                let what = self.r.below(3);
                self.say(&format!("find: menu action {what}"));
                match what {
                    0 => self.e.select_all(),
                    1 => self.e.clear_selection(),
                    _ => self.e.select_line(),
                }
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &shown_before, Allowed::None);
            }
            13 => {
                self.rig.width = self.r.pick(&[360.0, 800.0, 1100.0]);
                self.say(&format!("find: {} wide", self.rig.width));
                self.rig.frame(&mut self.e, vec![]);
                assert_eq!((self.e.text(), self.e.caret, self.e.anchor), (text, was.0, was.1));
                check(&self.e, &shown_before, Allowed::None);
            }
            _ => self.close_and_type(),
        }
        settle(&mut self.rig, &mut self.e);
        check_markers(&self.rig, &self.e);
    }

    /// Esc, then a letter: it replaces exactly what was selected.
    fn close_and_type(&mut self) {
        self.say("find: Esc and type");
        let selected = self.e.selection().unwrap_or((self.e.caret, self.e.caret));
        let mut lines = self.e.lines.clone();
        self.e.key(Key::Escape, NONE);
        assert!(!self.e.finding());
        // (Over several lines, markers and folds have their own say.)
        if selected.0.line != selected.1.line {
            return;
        }
        self.e.insert_text("q");
        let old: Vec<char> = lines[selected.0.line].chars().collect();
        lines[selected.0.line] = old[..selected.0.col].iter().chain(&['q']).chain(&old[selected.1.col..]).collect();
        assert_eq!(self.e.lines, lines);
        self.rig.frame(&mut self.e, vec![]);
    }
}
