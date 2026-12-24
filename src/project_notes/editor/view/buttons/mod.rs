//! The buttons in the corner of a code block: Copy on every block with code, which puts the code
//! (without the fences) on the clipboard, and left of it, on a shell block, Run, which hands the
//! commands out as `EditorOutput::run`. Both always show. This has what they remember and the
//! pointer; `paint` draws them. A press counts only on a note that is still, and where the editor
//! has the pointer (nothing is drawn over it there).

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::time::Duration;

use egui::{Event, PointerButton, Pos2, Rect, Response, Ui, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model;
use crate::project_notes::editor::view::Layout;

#[cfg(test)]
mod guards;
mod paint;
#[cfg(test)]
mod rules;
#[cfg(test)]
mod tests;

/// How long the Copy button says "Copied", in seconds.
const COPIED_FOR: f64 = 1.5;
/// How far a press may move and still be a click, in points.
const SLOP: f32 = 6.0;
/// How long after its last movement a note still counts as scrolling, in seconds.
const SCROLL_CALM: f64 = 0.1;
/// A second click this soon after one that ran a block is part of a double click, in seconds.
const RUN_AGAIN: f64 = 0.4;

/// One of a block's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Button {
    Copy,
    Run,
}

/// A press that landed on a button.
struct Press {
    /// The block, and which of its buttons.
    on: (usize, Button),
    from: Pos2,
    /// The hash of what it would copy or run: a release does nothing once that has changed.
    hash: u64,
}

/// A copy that just happened.
struct Copied {
    block: usize,
    /// The copied text's hash: an edit of the block ends the "Copied".
    hash: u64,
    /// When, by egui's clock.
    at: f64,
}

/// What the buttons remember between frames.
#[derive(Default)]
pub(in crate::project_notes::editor) struct ButtonState {
    /// The button the pointer is on.
    hot: Option<(usize, Button)>,
    /// A press on a button that has neither been released nor moved away.
    armed: Option<Press>,
    /// This frame's pointer events belong to a button: the mouse must not see them.
    swallow: bool,
    copied: Option<Copied>,
    /// The hash of what a Run button last handed out, and when it was last clicked.
    ran: Option<(u64, f64)>,
    /// The scroll offset the last frame began with and when that was, and when the frame was
    /// that last moved it.
    seen: (f32, f64),
    moved_at: Option<f64>,
    /// The note's folder can't run code: there is no Run button.
    no_run: bool,
}

impl ButtonState {
    /// Whether shell blocks get a Run button.
    pub(in crate::project_notes::editor) fn can_run(&self) -> bool {
        !self.no_run
    }

    /// This frame's pointer events are a button's.
    pub(in crate::project_notes::editor) fn swallows(&self) -> bool {
        self.swallow
    }
}

fn hash_of(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// The button at `at` (column coordinates).
fn button_at(lay: &Layout, at: Pos2, touch: bool) -> Option<(usize, Button)> {
    (0..lay.blocks.len()).filter(|&i| lay.has_buttons(i)).find_map(|i| {
        if lay.run_hit(i, touch).is_some_and(|r| r.contains(at)) {
            Some((i, Button::Run))
        } else {
            lay.copy_hit(i, touch).contains(at).then_some((i, Button::Copy))
        }
    })
}

impl Editor {
    /// Whether the note's folder can run code at all (it can unless told otherwise). Without,
    /// no block has a Run button or keeps room for one.
    #[allow(dead_code)] // Until the note pane says which folders can.
    pub fn set_can_run(&mut self, yes: bool) {
        self.buttons.no_run = !yes;
    }

    /// Whether the note is scrolling: a fling, a wheel's or a key's easing, or it moved a moment
    /// ago. A press then is to stop it, or was aimed at something that has moved on. Call once
    /// a frame.
    fn scrolling(&mut self, ui: &Ui) -> bool {
        let (now, wheel) = ui.input(|i| (i.time, i.smooth_scroll_delta.y != 0.0));
        let (pos, then) = self.buttons.seen;
        // (The last frame's scrolling moved it, at that frame's time.)
        if pos != self.scroll.pos {
            self.buttons.moved_at = Some(then);
        }
        self.buttons.seen = (self.scroll.pos, now);
        let s = &self.scroll;
        let moved = self.buttons.moved_at.is_some_and(|at| now - at < SCROLL_CALM);
        wheel || moved || s.pan.flinging(ui.ctx()) || (s.target - s.pos).abs() >= 0.5
    }

    /// The code of a block: its lines without the fences and without the indentation of the
    /// opening one (which is on the line before them), joined with `\n`.
    fn block_text(&self, code: &Range<usize>) -> String {
        let fence = code.start.checked_sub(1).map_or("", |i| &self.lines[i]);
        model::without_fence_indent(fence, &self.lines[code.clone()]).join("\n")
    }

    /// What a button would copy or run.
    fn button_text(&self, lay: &Layout, (block, button): (usize, Button)) -> Option<String> {
        match button {
            Button::Copy => lay.block_code.get(block).map(|code| self.block_text(code)),
            Button::Run => lay.block_run.get(block)?.clone(),
        }
    }

    /// Whether block `block`'s button reads "Copied" at `now`.
    fn copied_now(&self, block: usize, code: &Range<usize>, now: f64) -> bool {
        self.buttons.copied.as_ref().is_some_and(|c| c.block == block && now - c.at < COPIED_FOR && c.hash == hash_of(&self.block_text(code)))
    }

    /// The pointer and the buttons for this frame (`resp` is the editor's), before the mouse:
    /// which button the pointer is on, whether a press landed on one, and what it does when it
    /// is released there. Returns the commands of a Run button that was clicked.
    pub(in crate::project_notes::editor) fn block_buttons(&mut self, ui: &Ui, rect: Rect, touch: bool, resp: &Response) -> Option<String> {
        let scrolling = self.scrolling(ui);
        let (_, lay) = self.view.as_ref()?;
        let origin = Vec2::new(rect.left() + lay.left, rect.top() - self.scroll.pos);
        let (events, pointer, hovering, down, pinching, now) = ui.input(|i| {
            let p = &i.pointer;
            (i.events.clone(), p.interact_pos().or(p.hover_pos()), p.hover_pos(), p.primary_down(), i.multi_touch().is_some(), i.time)
        });
        let under = |p: Pos2| rect.contains(p).then(|| button_at(lay, p - origin, touch)).flatten();
        // Not while something else (the edit menu, a dialog, the Reading bar) is on top there.
        let on_top = resp.contains_pointer();
        let hot = pointer.filter(|_| resp.hovered()).and_then(under);
        // Whose click a release ends: what is drawn later over the editor (the Reading bar)
        // takes it from the editor, though the pointer is over both.
        let ours = resp.clicked();
        let mut armed = self.buttons.armed.take();
        let (mut swallow, mut copy, mut run) = (false, None, None);
        for event in events {
            let (pos, pressed) = match event {
                Event::PointerMoved(pos) => (pos, None),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, .. } => (pos, Some(pressed)),
                _ => continue,
            };
            if pressed == Some(true) {
                let on = under(pos).filter(|_| on_top);
                // On a moving note a press only stops it, and moves no caret either.
                swallow |= on.is_some();
                armed = on.filter(|_| !scrolling).and_then(|on| Some(Press { on, from: pos, hash: hash_of(&self.button_text(lay, on)?) }));
                continue;
            }
            // Moved too far: this is a scroll, not a click.
            if armed.as_ref().is_some_and(|a| pos.distance(a.from) > SLOP) {
                armed = None;
            }
            if pressed.is_none() {
                continue;
            }
            let Some(press) = armed.take() else { continue };
            swallow = true;
            // (A tap takes the pointer away as it lifts, so nothing is known to be on top.)
            let free = on_top || hovering.is_none();
            if copy.is_some() || run.is_some() || !ours || !free || under(pos) != Some(press.on) {
                continue;
            }
            let Some(text) = self.button_text(lay, press.on).filter(|t| hash_of(t) == press.hash) else { continue };
            match press.on {
                (block, Button::Copy) => copy = Some((block, text)),
                (_, Button::Run) => {
                    let again = self.buttons.ran.is_some_and(|(hash, at)| hash == press.hash && now - at < RUN_AGAIN);
                    self.buttons.ran = Some((press.hash, now));
                    run = Some(text).filter(|_| !again);
                }
            }
        }
        // A release that never came here, or a second finger, ends the press.
        self.buttons.armed = armed.filter(|_| down && !pinching);
        self.buttons.swallow = swallow || self.buttons.armed.is_some();
        self.buttons.hot = hot;
        if let Some((block, text)) = copy {
            self.buttons.copied = Some(Copied { block, hash: hash_of(&text), at: now });
            ui.ctx().copy_text(text);
        }
        if let Some(c) = &self.buttons.copied {
            let left = COPIED_FOR - (now - c.at);
            if left > 0.0 {
                // One repaint when it is over.
                ui.ctx().request_repaint_after(Duration::from_secs_f64(left + 0.02));
            }
        }
        run
    }
}
