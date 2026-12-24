//! Presses, drags and long presses, and what their release may do (rule 4).

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, Pos};
use crate::project_notes::editor::tests::rules::checks::{Allowed, State, check};
use crate::project_notes::editor::tests::rules::random::{SCROLLBAR, aim, reloaded};
use crate::project_notes::editor::tests::rules::run::Run;
use crate::project_notes::editor::tests::{CTRL, NONE, Rig};
use crate::project_notes::editor::view::Hit;

/// How near the last click a press is in the same place (points).
const SAME_PLACE: f32 = 6.0;

/// The last click on an arrow: the same place is still that arrow's until something changes.
#[derive(Clone)]
pub(super) struct Arrow {
    at: Pos2,
    line: usize,
    edits: u64,
    folds: u64,
    /// Where the line was on screen, in what pane, at what zoom.
    place: (f32, f32, f32),
}

/// A press, and the note as it was then.
struct Press {
    at: Pos2,
    hit: Option<Hit>,
    finger: bool,
    mods: Modifiers,
    /// Ctrl (Cmd) is held for it.
    ctrl: bool,
    /// What the link under it opens, when it is on text.
    link: Option<String>,
    /// It only stops a fling, or closes the edit menu over a selection in sight.
    stops: bool,
    /// It may close the menu of a long press that selected nothing.
    menu: bool,
    caret: Pos,
    /// How many links had been opened.
    opened: usize,
    /// It is on a code block's Copy or Run button, which take their own clicks.
    copies: bool,
    /// The line that the run of clicks it goes on with started on.
    first: Option<usize>,
    /// It is where the last run of clicks was, so it can be a double click.
    repeats: bool,
    /// It is below all the text, whose last line in sight is `last_shown`.
    below: bool,
    last_shown: usize,
    text: String,
    selected: Option<(Pos, Pos)>,
    menus: usize,
}

/// What came between a press and its release.
struct Between {
    /// Where the release is.
    to: Pos2,
    /// The note was reloaded, as this.
    reload: Option<String>,
    /// It was a long press.
    held: bool,
}

/// Where `line` is on screen, the pane's width and the zoom.
fn place(rig: &Rig, e: &Editor, line: usize) -> (f32, f32, f32) {
    (e.layout().expect("laid out").lines[line].top - e.scroll.pos, rig.width, rig.zoom)
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
}

impl Run {
    /// A press, perhaps a move, and the release; at times the pane gets the keyboard or the note is
    /// reloaded between.
    pub(super) fn gesture(&mut self, was: &State) {
        let (finger, kind) = (self.rig.touch && self.r.below(4) > 0, self.r.below(8));
        let shift = !finger && self.r.below(8) == 0;
        let press = self.press(was, finger, shift, kind);
        let between = self.between(&press, kind);
        let caret = self.e.caret;
        let at_press = match press.hit {
            Some(Hit::Fold(l)) if between.reload.is_none() => place(&self.rig, &self.e, l),
            _ => (0.0, 0.0, 0.0),
        };
        if finger {
            self.rig.touch(&mut self.e, TouchPhase::End, between.to);
        } else {
            self.rig.frame(&mut self.e, vec![button(between.to, false, press.mods)]);
        }
        self.rig.frame(&mut self.e, vec![]);
        self.rig.modifiers = NONE;
        self.last = Some(between.to);
        let click = between.to == press.at && !between.held && !press.copies && between.reload.is_none();
        let opened = self.check_opened(&press, click);
        if between.held && self.e.selection().is_none() {
            self.empty_hold = Some(self.e.edits);
        } else if click {
            self.empty_hold = None;
        }
        // Rule 4.
        if let Some(new) = between.reload {
            assert_eq!(self.e.text(), new, "a release changed a reloaded note");
            if self.e.selection().is_none() {
                assert_eq!(self.e.caret.line, caret.line, "a release moved the caret in a reloaded note");
            }
            return check(&self.e, was, Allowed::Edit);
        }
        self.check_release(was, &press, click, between.held, at_press, opened);
    }

    /// Check what `press` opened: a link opens once for a Ctrl+press on it or one finger tap on it,
    /// and for nothing else; then the caret, selection and text stay. Whether it opened one.
    fn check_opened(&mut self, press: &Press, click: bool) -> bool {
        let opened = &self.rig.opened[press.opened..];
        let tapped = press.finger && click && !press.stops;
        let link = press.link.as_ref().filter(|_| !press.copies && (press.ctrl || tapped));
        // A double tap takes the word, and a tap may only close a menu: it may have opened the link or not.
        let may_skip = !press.ctrl && (press.repeats || press.menu);
        match link {
            Some(link) if !(may_skip && opened.is_empty()) => assert_eq!(opened, std::slice::from_ref(link), "a link's press"),
            _ => assert!(opened.is_empty(), "opened {opened:?}"),
        }
        let any = !opened.is_empty();
        // (A reload has its own rule.)
        if any && self.e.text() == press.text {
            assert_eq!((self.e.caret, self.e.selection()), (press.caret, press.selected), "opening a link moved the caret");
        }
        any
    }

    /// Whether some of a selection is on screen.
    fn selected_in_sight(&self) -> bool {
        let Some((a, b)) = self.e.selection().filter(|_| self.rig.focused) else { return false };
        let lay = self.e.layout().expect("laid out");
        let all = lay.selection_rects(a, b).into_iter().reduce(|a, b| a.union(b));
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(self.rig.width, 600.0));
        all.is_some_and(|r| r.translate(Vec2::new(lay.left, -self.e.scroll.pos)).intersects(screen))
    }

    /// Press somewhere, and note what is there.
    fn press(&mut self, was: &State, finger: bool, shift: bool, kind: usize) -> Press {
        let again = std::mem::take(&mut self.again);
        let at = match self.last.filter(|p| again && p.x < self.rig.width - SCROLLBAR) {
            Some(at) => at,
            None => aim(&mut self.r, &self.rig, &self.e, self.last),
        };
        let ctrl = !finger && self.r.below(4) == 0;
        let held = if ctrl { CTRL } else { NONE };
        let mods = Modifiers { shift, ..held };
        if !finger {
            self.rig.frame(&mut self.e, vec![Event::PointerMoved(at)]);
        }
        let lay = self.e.layout().expect("laid out");
        let point = Vec2::new(at.x - lay.left, at.y + self.e.scroll.pos);
        let same = self.arrow.take().filter(|a| {
            a.at.distance(at) <= SAME_PLACE && a.edits == self.e.edits && a.folds == self.e.folds.rev() && {
                let now = place(&self.rig, &self.e, a.line);
                (now.0 - a.place.0).abs() < 0.5 && (now.1, now.2) == (a.place.1, a.place.2)
            }
        });
        let hit = same.as_ref().map(|a| Hit::Fold(a.line)).or(lay.hit(point));
        let touch = self.rig.touch;
        let on = |r: egui::Rect| r.expand(2.0).contains(point.to_pos2());
        let copies =
            lay.block_code.iter().enumerate().any(|(b, c)| !c.is_empty() && (on(lay.copy_hit(b, touch)) || lay.run_hit(b, touch).is_some_and(on)));
        let repeats = self.first.is_some_and(|(p, ..)| p.distance(at) <= SAME_PLACE);
        let first = self.first.filter(|(_, _, edits)| repeats && *edits == self.e.edits);
        self.first = first.or(match hit {
            Some(Hit::Text(p)) => Some((at, p.line, self.e.edits)),
            _ => None,
        });
        let link = self.e.link_under(point).filter(|_| matches!(hit, Some(Hit::Text(_))));
        let press = Press {
            ctrl,
            link,
            stops: self.e.scroll.pan.flinging(&self.rig.ctx) || self.selected_in_sight(),
            menu: self.empty_hold == Some(self.e.edits),
            caret: self.e.caret,
            opened: self.rig.opened.len(),
            at,
            hit,
            finger,
            mods,
            copies,
            first: first.map(|(_, line, _)| line),
            repeats,
            below: lay.lines.iter().all(|v| v.hidden || v.top + v.height < point.y),
            last_shown: was.hidden.iter().rposition(|h| !h).unwrap_or(0),
            text: self.e.text(),
            selected: self.e.selection(),
            menus: self.rig.menus,
        };
        self.say(&format!("press {hit:?} at {at:?}, kind {kind}, finger {finger}, shift {shift}, ctrl {ctrl}"));
        self.rig.modifiers = held;
        if finger {
            self.rig.touch(&mut self.e, TouchPhase::Start, at);
        } else {
            self.rig.frame(&mut self.e, vec![button(at, true, mods)]);
        }
        self.rig.focused |= self.r.below(4) > 0;
        self.rig.frame(&mut self.e, vec![]);
        press
    }

    /// What happens before the release: a drag, a long press, a reload or nothing, going by `kind`.
    fn between(&mut self, press: &Press, kind: usize) -> Between {
        let Press { at, finger, .. } = *press;
        let mut out = Between { to: at, reload: None, held: false };
        match kind {
            0 | 1 => {
                let to = aim(&mut self.r, &self.rig, &self.e, None);
                // (This near, it is a click.)
                out.to = if to.distance(at) < 12.0 { at } else { to };
                for k in 1..=4 {
                    let p = at + (out.to - at) * (k as f32 / 4.0);
                    if finger {
                        self.rig.touch(&mut self.e, TouchPhase::Move, p);
                    } else {
                        self.rig.frame(&mut self.e, vec![Event::PointerMoved(p)]);
                    }
                }
            }
            2 if finger => {
                out.held = true;
                for _ in 0..20 {
                    self.rig.frame(&mut self.e, vec![]);
                }
            }
            3 => {
                let new = reloaded(&mut self.r, &self.e, &mut self.n);
                self.say(&format!("reloaded as {new:?}"));
                self.e.set_text(&new);
                if self.r.below(2) == 0 {
                    self.rig.frame(&mut self.e, vec![]);
                }
                out.reload = Some(self.e.text());
            }
            _ => {}
        }
        out
    }

    /// Check what the release of `press` did, `click` being whether the two made one. `at_press` is
    /// where the line pressed was.
    fn check_release(&mut self, was: &State, press: &Press, click: bool, held: bool, at_press: (f32, f32, f32), opened: bool) {
        let hit = press.hit;
        if click && matches!(hit, Some(Hit::Box(_) | Hit::Fold(_) | Hit::Dots(_))) {
            let now = self.e.selection();
            assert!(now.is_none() || now == press.selected, "a click on no text selected {now:?}");
            assert_eq!(self.rig.menus, press.menus, "a click on no text asked for the menu");
        }
        match hit {
            Some(Hit::Box(l)) if click => {
                let changed: Vec<usize> = (0..was.lines.len()).filter(|i| was.lines[*i] != self.e.lines[*i]).collect();
                assert_eq!(changed, [l], "the box pressed is ticked");
                check(&self.e, was, Allowed::None);
            }
            Some(Hit::Fold(l) | Hit::Dots(l)) if click => {
                assert_eq!(self.e.text(), press.text);
                check(&self.e, was, Allowed::Toggle(l));
                if matches!(hit, Some(Hit::Fold(_))) {
                    self.arrow = Some(Arrow { at: press.at, line: l, edits: self.e.edits, folds: self.e.folds.rev(), place: at_press });
                }
            }
            _ => {
                assert_eq!(self.e.text(), press.text, "it edits nothing");
                check(&self.e, was, Allowed::None);
                if let (Some(Hit::Text(p)), true, false) = (hit, click, opened) {
                    let line = self.e.caret.line;
                    assert!(line == p.line || press.first == Some(line), "line {} was pressed, the caret is in {line}", p.line);
                }
                if held && press.below && !press.copies && matches!(hit, Some(Hit::Text(_))) {
                    let end = Pos::new(press.last_shown, model::line_len(&self.e.lines, press.last_shown));
                    assert_eq!(self.e.caret, end, "a long press below the text");
                }
            }
        }
    }
}
