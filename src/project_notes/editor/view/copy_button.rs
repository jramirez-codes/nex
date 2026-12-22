//! A fenced code block's Copy button: shown in the block's top-right corner while the pointer
//! is over the block (always, faintly, on a touch screen), copying the block's code lines
//! (no fences) to the clipboard. For a moment after it the button reads "Copied". It is an
//! `impl Editor` over the last layout ([`Layout::copy_button`] says where each one is); a
//! press on it never reaches [`Editor::mouse`], so the caret and selection stay put. A press
//! that then moves (a scroll) is not a click, and the button only takes the pointer while
//! the editor is on top there (not a menu or a dialog over it).

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::time::Duration;

use egui::{Color32, FontId, Painter, PointerButton, Pos2, Rect, Response, Ui};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::view::Layout;
use crate::project_notes::editor::view::sizes::*;
use crate::ui::icons;
use crate::ui::theme::Theme;

/// How long the button says "Copied", in seconds.
const COPIED_FOR: f64 = 1.5;
/// How far a press may move and still be a click, in points.
const SLOP: f32 = 6.0;
/// The button's label once it has copied, its font as a multiple of the body's, and the space at
/// its left (and between it and the check).
const COPIED_LABEL: &str = "Copied";
const LABEL_SCALE: f32 = 0.75;
const LABEL_PAD: f32 = 6.0;
/// The button's corner radius, the icon's distance from its edges, and its background's white
/// alpha, with the pointer on it and not.
const RADIUS: f32 = 4.0;
const ICON_INSET: f32 = 4.0;
const HOT_ALPHA: u8 = 40;
const REST_ALPHA: u8 = 20;

/// A copy that just happened.
struct Copied {
    block: usize,
    /// The copied text's hash: an edit of the block ends the "Copied".
    hash: u64,
    /// When, by egui's clock.
    at: f64,
}

/// What the Copy buttons remember between frames.
#[derive(Default)]
pub(in crate::project_notes::editor) struct CopyState {
    /// The pane is used by finger.
    touch: bool,
    /// The block the pointer is over.
    hover: Option<usize>,
    /// The block whose button the pointer is on (and which can be pressed).
    hot: Option<usize>,
    /// A press landed on this block's button, at this point, and has neither been released
    /// nor moved away.
    armed: Option<(usize, Pos2)>,
    /// This frame's pointer events belong to a button: the mouse must not see them.
    swallow: bool,
    copied: Option<Copied>,
}

impl CopyState {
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

impl Editor {
    /// The code of block `block`: its lines without the fences, joined with `\n`.
    fn block_text(&self, code: &Range<usize>) -> String {
        self.lines[code.clone()].join("\n")
    }

    /// Whether block `block`'s button reads "Copied" at `now`.
    fn copied_now(&self, block: usize, code: &Range<usize>, now: f64) -> bool {
        self.copy.copied.as_ref().is_some_and(|c| c.block == block && now - c.at < COPIED_FOR && c.hash == hash_of(&self.block_text(code)))
    }

    /// Whether block `block`'s button is shown: while the pointer is over the block, always
    /// on a touch screen, and while it says "Copied".
    pub(in crate::project_notes::editor) fn copy_shown(&self, block: usize, now: f64) -> bool {
        let Some(code) = self.layout().and_then(|l| l.block_code.get(block)) else { return false };
        !code.is_empty() && (self.copy.touch || self.copy.hover == Some(block) || self.copied_now(block, code, now))
    }

    /// The pointer and the buttons for this frame (`resp` is the editor's), before the mouse: which block is hovered,
    /// whether a press landed on a button, and the copy when it is released on it.
    pub(in crate::project_notes::editor) fn copy_buttons(&mut self, ui: &Ui, rect: Rect, touch: bool, resp: &Response) {
        let Some(lay) = self.layout() else { return };
        let origin = Pos2::new(rect.left() + lay.left, rect.top() - self.scroll.pos);
        let (pointer, hovering, pressed, released, now) = ui.input(|i| {
            (
                i.pointer.interact_pos().or(i.pointer.hover_pos()),
                i.pointer.hover_pos(),
                i.pointer.button_pressed(PointerButton::Primary),
                i.pointer.button_released(PointerButton::Primary),
                i.time,
            )
        });
        let inside = |r: Rect, p: Option<Pos2>| p.is_some_and(|p| rect.contains(p) && r.translate(origin.to_vec2()).contains(p));
        // Not while something else (the edit menu, a dialog) is on top there.
        let on_top = resp.contains_pointer();
        let over = |r: Rect, p: Option<Pos2>| on_top && inside(r, p);
        let mut hover = None;
        let mut hot = None;
        for (i, _) in lay.block_code.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            if over(lay.blocks[i], hovering) {
                hover = Some(i);
            }
            if (touch || over(lay.blocks[i], pointer)) && over(lay.copy_button(i), pointer) {
                hot = Some(i);
            }
        }
        let codes = lay.block_code.clone();
        self.copy.touch = touch;
        self.copy.hover = hover;
        self.copy.hot = hot;
        if pressed {
            self.copy.armed = hot.zip(pointer);
        }
        // Moved too far: this is a scroll, not a click.
        if self.copy.armed.is_some_and(|(_, from)| pointer.is_some_and(|p| p.distance(from) > SLOP)) {
            self.copy.armed = None;
        }
        self.copy.swallow = self.copy.armed.is_some();
        // (A tap's release may carry no pointer; a press that left the button was disarmed.)
        if released
            && let Some((block, _)) = self.copy.armed.take()
            && let Some(code) = codes.get(block)
        {
            let text = self.block_text(code);
            self.copy.copied = Some(Copied { block, hash: hash_of(&text), at: now });
            ui.ctx().copy_text(text);
        }
        if let Some(c) = &self.copy.copied {
            let left = COPIED_FOR - (now - c.at);
            if left > 0.0 {
                // One repaint when it is over.
                ui.ctx().request_repaint_after(Duration::from_secs_f64(left + 0.02));
            }
        }
    }

    /// Paint the buttons that are shown, over the text; `origin` is the column's top-left.
    pub(in crate::project_notes::editor) fn paint_copy_buttons(&self, p: &Painter, origin: Pos2, t: &Theme) {
        let Some(lay) = self.layout() else { return };
        let now = p.ctx().input(|i| i.time);
        for (i, code) in lay.block_code.iter().enumerate() {
            if !self.copy_shown(i, now) {
                continue;
            }
            let copied = self.copied_now(i, code, now);
            let faint = self.copy.touch && self.copy.hover != Some(i) && !copied;
            let look = ButtonLook { alpha: if faint { COPY_TOUCH_ALPHA } else { 1.0 }, hot: self.copy.hot == Some(i), copied };
            paint_copy_button(p, lay, origin, t, i, look);
        }
    }
}

/// How a code block's Copy button is drawn.
#[derive(Clone, Copy)]
struct ButtonLook {
    /// How opaque it is: 1.0, or [`COPY_TOUCH_ALPHA`] on a touch screen.
    alpha: f32,
    /// The pointer is on it.
    hot: bool,
    /// It has just copied: a check, and "Copied" where there is room.
    copied: bool,
}

/// Paint block `block`'s Copy button, `origin` being the column's top-left on screen.
fn paint_copy_button(p: &Painter, lay: &Layout, origin: Pos2, t: &Theme, block: usize, look: ButtonLook) {
    let z = lay.zoom;
    let mut r = lay.copy_button(block).translate(origin.to_vec2());
    let tint = |c: Color32| c.gamma_multiply(look.alpha);
    let label = look.copied.then(|| p.layout_no_wrap(COPIED_LABEL.to_owned(), FontId::proportional(BODY_FONT * LABEL_SCALE * z), tint(t.text_dim)));
    let icon = r;
    // The label only where it covers no text (a long first line leaves no room for it).
    let label =
        label.filter(|g| !lay.covers_text(block, lay.copy_button(block).with_min_x(lay.copy_button(block).left() - g.size().x - LABEL_PAD * z)));
    if let Some(g) = &label {
        r.min.x -= g.size().x + LABEL_PAD * z;
    }
    p.rect_filled(r, RADIUS * z, tint(Color32::from_white_alpha(if look.hot { HOT_ALPHA } else { REST_ALPHA })));
    if let Some(g) = label {
        p.galley(Pos2::new(r.left() + LABEL_PAD * z, r.center().y - g.size().y / 2.0), g, t.text_dim);
    }
    let glyph = icon.shrink(ICON_INSET * z);
    let color = tint(if look.hot || look.copied { t.text } else { t.text_dim });
    if look.copied {
        icons::icon_tick(p, glyph, color);
    } else {
        icons::icon_copy(p, glyph, color);
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

    use crate::project_notes::editor::Editor;
    use crate::project_notes::editor::tests::Rig;

    const NOTE: &str = "intro\n```rust\nlet a = 1;\nlet b = 2;\n```\nafter";

    /// The editor on [`NOTE`] with the caret in "after", laid out.
    fn rig_with_note() -> (Rig, Editor) {
        let mut rig = Rig::new();
        let mut e = Editor::new(NOTE);
        e.set_caret(5, 2);
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        (rig, e)
    }

    /// The button's centre and the block's, on screen.
    fn spots(e: &Editor) -> (Pos2, Pos2) {
        let lay = &e.view.as_ref().expect("laid out").1;
        let origin = Pos2::new(lay.left, -e.scroll.pos);
        (origin + lay.copy_button(0).center().to_vec2(), origin + lay.blocks[0].center().to_vec2())
    }

    /// Whether a rect the size of the button is among what a frame painted.
    fn button_painted(rig: &Rig, e: &Editor) -> bool {
        let lay = &e.view.as_ref().expect("laid out").1;
        let want = lay.copy_button(0).translate(Pos2::new(lay.left, -e.scroll.pos).to_vec2());
        rig.rects.iter().any(|r| (r.min - want.min).abs().max_elem() < 0.5 && (r.max - want.max).abs().max_elem() < 0.5)
    }

    #[test]
    fn a_click_copies_the_code_alone_and_leaves_the_caret() {
        let (mut rig, mut e) = rig_with_note();
        let (button, block) = spots(&e);
        rig.frame(&mut e, vec![Event::PointerMoved(block)]);
        let (caret, anchor) = (e.caret(), e.anchor);
        rig.click(&mut e, button);
        assert_eq!(rig.copied, ["let a = 1;\nlet b = 2;"]);
        assert_eq!(e.caret(), caret);
        assert_eq!(e.anchor, anchor);
    }

    #[test]
    fn it_copies_from_a_raw_block_too() {
        let (mut rig, mut e) = rig_with_note();
        e.set_caret(2, 1);
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let (button, block) = spots(&e);
        rig.frame(&mut e, vec![Event::PointerMoved(block)]);
        rig.click(&mut e, button);
        assert_eq!(rig.copied, ["let a = 1;\nlet b = 2;"]);
        assert_eq!(e.caret(), (2, 1), "the caret stays");
    }

    #[test]
    fn the_button_shows_on_hover_and_always_on_touch() {
        let (mut rig, mut e) = rig_with_note();
        let (_, block) = spots(&e);
        rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(1.0, 1.0))]);
        assert!(!button_painted(&rig, &e), "the pointer is away");
        rig.frame(&mut e, vec![Event::PointerMoved(block)]);
        assert!(button_painted(&rig, &e), "the pointer is over the block");
        rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(1.0, 1.0))]);
        rig.touch = true;
        rig.frame(&mut e, vec![]);
        assert!(button_painted(&rig, &e), "a touch pane shows it without hover");
    }

    #[test]
    fn a_drag_that_starts_on_the_button_scrolls_and_copies_nothing() {
        let mut rig = Rig::new();
        rig.touch = true;
        let mut e = Editor::new(&format!("{}```\nlet a = 1;\n```\n{}", "line\n".repeat(8), "line\n".repeat(60)));
        e.set_caret(0, 0);
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let (button, _) = spots(&e);
        let finger = |phase, pos| Event::Touch { device_id: TouchDeviceId(0), id: TouchId(1), phase, pos, force: None };
        let press = |pressed, pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        rig.frame(&mut e, vec![finger(TouchPhase::Start, button), Event::PointerMoved(button), press(true, button)]);
        let mut at = button;
        for _ in 0..12 {
            at.y -= 10.0;
            rig.frame(&mut e, vec![finger(TouchPhase::Move, at), Event::PointerMoved(at)]);
        }
        rig.frame(&mut e, vec![finger(TouchPhase::End, at), press(false, at), Event::PointerGone]);
        rig.frame(&mut e, vec![]);
        assert!(rig.copied.is_empty(), "{:?}", rig.copied);
        assert!(e.scroll.pos > 50.0, "the view scrolled: {}", e.scroll.pos);
    }

    #[test]
    fn a_click_on_something_over_the_button_copies_nothing() {
        let (mut rig, mut e) = rig_with_note();
        let (button, _) = spots(&e);
        rig.cover = Some(Rect::from_center_size(button, Vec2::splat(60.0)));
        rig.frame(&mut e, vec![]);
        rig.click(&mut e, button);
        assert!(rig.copied.is_empty(), "{:?}", rig.copied);
    }

    #[test]
    fn copied_never_covers_a_long_first_line() {
        let mut rig = Rig::new();
        let mut e = Editor::new(&format!("intro\n```\n{}\n```\nafter", "x".repeat(200)));
        e.set_caret(4, 0);
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let (button, block) = spots(&e);
        rig.frame(&mut e, vec![Event::PointerMoved(block)]);
        rig.click(&mut e, button);
        let shown = rig.frame(&mut e, vec![]);
        assert_eq!(rig.copied.len(), 1);
        assert!(!shown.iter().any(|t| t == "Copied"), "no room for the label: {shown:?}");
        assert!(button_painted(&rig, &e), "only the check, in the button's square");
    }

    #[test]
    fn copied_shows_for_a_moment() {
        let (mut rig, mut e) = rig_with_note();
        let (button, block) = spots(&e);
        rig.frame(&mut e, vec![Event::PointerMoved(block)]);
        rig.click(&mut e, button);
        let shown = rig.frame(&mut e, vec![]);
        assert!(shown.iter().any(|t| t == "Copied"), "{shown:?}");
        for _ in 0..40 {
            rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(1.0, 1.0))]);
        }
        let shown = rig.frame(&mut e, vec![]);
        assert!(!shown.iter().any(|t| t == "Copied"), "{shown:?}");
    }
}
