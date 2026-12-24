//! The run's steps while the search field is open: whatever is done, the field's keys change no
//! text, and what is selected is the match the field shows unless the user moved it.

use egui::Key;

use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::rules::checks::check_markers;
use crate::project_notes::editor::tests::rules::random::{aim, line, reloaded};
use crate::project_notes::editor::tests::rules::run::{ALT, COMMAND, COMMAND_SHIFT, EDITS, MOVES, Run, settle};
use crate::project_notes::editor::tests::{NONE, SHIFT};

/// The match the field shows.
fn shown(run: &Run) -> Option<(Pos, Pos)> {
    let find = run.e.find.as_ref()?;
    find.index.map(|i| find.matches[i])
}

impl Run {
    /// One step with the field open.
    pub(super) fn step_finding(&mut self) {
        let text = self.e.text();
        let record = (self.e.edits, self.e.undo.len(), self.e.redo.len());
        let was = (self.e.caret, self.e.anchor);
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
            }
            8 | 9 => {
                let was_shown = shown(self).filter(|m| self.e.selection() == Some(*m));
                let text = reloaded(&mut self.r, &self.e, &mut self.n);
                self.say(&format!("find: reloaded as {text:?}"));
                self.e.set_text(&text);
                // Before any frame: Esc and typing can come first.
                match was_shown {
                    Some(_) => assert_eq!(self.e.selection(), shown(self), "not the match the field shows"),
                    None => assert_eq!(self.e.selection(), None),
                }
                self.rig.frame(&mut self.e, vec![]);
                if was_shown.is_some() {
                    assert_eq!(self.e.selection(), shown(self));
                }
            }
            // What the user does around the field.
            10 => {
                let at = aim(&mut self.r, &self.rig, &self.e, None);
                self.say(&format!("find: click at {at:?}"));
                self.rig.click(&mut self.e, at);
            }
            11 => {
                let l = self.r.below(self.e.lines.len());
                self.say(&format!("find: toggle the fold of {l}"));
                self.e.toggle_fold(l);
                self.rig.frame(&mut self.e, vec![]);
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
            }
            13 => {
                self.rig.width = self.r.pick(&[360.0, 800.0, 1100.0]);
                self.say(&format!("find: {} wide", self.rig.width));
                self.rig.frame(&mut self.e, vec![]);
                assert_eq!((self.e.text(), self.e.caret, self.e.anchor), (text, was.0, was.1));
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
