//! The floating edit menu over selected terminal text on a touch screen, as iOS's edit menu
//! draws it: a Liquid Glass capsule (flat where glass can't draw) of icon-and-label buttons,
//! 44pt tall, separated by hairlines, centred above the selection (below it when there's no
//! room above), kept inside the pane and clear of the keyboard button. It glides to where the
//! selection goes and fades in and out. The app decides what it offers and does what was
//! tapped (`app/input/edit_menu.rs`).

use egui::{Align2, Color32, Id, Order, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::ui::icons::{EditGlyph, icon_edit};
use crate::ui::motion::glide::Glide;
use crate::ui::overlays::painted;
use crate::ui::surfaces::paint::{bold, glass_pill};
use crate::ui::theme::white_alpha;

/// The buttons' height: a touch target.
pub const HEIGHT: f32 = 44.0;
/// The most buttons a terminal's menu offers (a note's menu has six).
pub const MAX_ITEMS: usize = 4;
/// How long the menu takes to fade in or out (seconds).
pub const FADE: f64 = 0.2;
/// The gap between the menu and the selection, and the least room kept to `bounds`' edges.
pub const GAP: f32 = 8.0;

/// One of the menu's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuItem {
    Cut,
    Copy,
    Paste,
    SelectAll,
    SelectLine,
    Open,
    Search,
    /// The Reading aid (a note's menu).
    Read,
}

impl MenuItem {
    /// The button's icon.
    pub fn glyph(self) -> EditGlyph {
        match self {
            MenuItem::Cut => EditGlyph::Cut,
            MenuItem::Copy => EditGlyph::Copy,
            MenuItem::Paste => EditGlyph::Paste,
            MenuItem::SelectAll => EditGlyph::SelectAll,
            MenuItem::SelectLine => EditGlyph::SelectLine,
            MenuItem::Open => EditGlyph::Open,
            MenuItem::Search => EditGlyph::Search,
            MenuItem::Read => EditGlyph::Read,
        }
    }

    /// The button's label.
    pub fn label(self) -> &'static str {
        match self {
            MenuItem::Cut => "Cut",
            MenuItem::Copy => "Copy",
            MenuItem::Paste => "Paste",
            MenuItem::SelectAll => "Select All",
            MenuItem::SelectLine => "Select Line",
            MenuItem::Open => "Open",
            MenuItem::Search => "Search",
            MenuItem::Read => "Read",
        }
    }
}

/// What became of the menu this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Showing (or hidden, or fading), nothing tapped.
    Open,
    /// This button was tapped.
    Tapped(MenuItem),
    /// A tap landed somewhere else while it showed.
    Dismissed,
}

/// The menu's frame: what happened, where it takes taps, and how far it has faded in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuShown {
    pub outcome: MenuOutcome,
    /// Where it is while it shows and takes taps; `None` while hidden or fading out.
    pub rect: Option<Rect>,
    /// 0 (gone) to 1 (fully shown). Once it is 0 with `visible` false, the caller can stop
    /// showing it.
    pub alpha: f32,
}

/// The buttons' height in [`MenuStyle::Mouse`].
pub const MOUSE_HEIGHT: f32 = 30.0;

/// How big the menu is drawn: for a finger, or for a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MenuStyle {
    #[default]
    Touch,
    Mouse,
}

/// A style's measures.
struct Metrics {
    height: f32,
    pad_x: f32,
    icon: f32,
    font: f32,
    gap: f32,
}

impl MenuStyle {
    fn metrics(self) -> Metrics {
        match self {
            MenuStyle::Touch => Metrics { height: HEIGHT, pad_x: PAD_X, icon: ICON, font: FONT, gap: ICON_GAP },
            MenuStyle::Mouse => Metrics { height: MOUSE_HEIGHT, pad_x: 10.0, icon: 16.0, font: 13.0, gap: 5.0 },
        }
    }
}

/// A button's room left and right of its contents.
const PAD_X: f32 = 14.0;
/// The icon's side, and the space between it and the label.
const ICON: f32 = 20.0;
const ICON_GAP: f32 = 6.0;
/// The label's font size.
const FONT: f32 = 14.0;
/// How far the menu rises while it fades in.
const RISE: f32 = 4.0;
/// How long it takes to glide to a new place (seconds).
const GLIDE: f64 = 0.15;
/// How faded in it must be for a click elsewhere to dismiss it.
const DISMISSIBLE: f32 = 0.5;
/// How far the hairline between two buttons stops short of the top and bottom.
const DIVIDER_INSET: f32 = 12.0;
/// How opaque the white is over a hovered and a pressed button, and in the outline and hairlines.
const HOVER_ALPHA: u8 = 18;
const PRESSED_ALPHA: u8 = 30;
const OUTLINE_ALPHA: u8 = 24;
const DIVIDER_ALPHA: u8 = 40;

/// Where a menu of `size` goes for a selection shown at `target`: centred on it sideways,
/// `GAP` above it, or `GAP` below when there's no room above, inside `bounds` (`GAP` from its
/// edges), and moved off `avoid` (the keyboard button).
pub fn place(size: Vec2, target: Rect, bounds: Rect, avoid: Option<Rect>) -> Rect {
    let inner = bounds.shrink(GAP);
    let clamp_x = |left: f32| {
        if size.x > inner.width() { inner.left() } else { left.clamp(inner.left(), inner.right() - size.x) }
    };
    let left = clamp_x(target.center().x - size.x / 2.0);

    let mut t = target.intersect(bounds);
    if !t.is_positive() {
        let y = |v: f32| v.clamp(bounds.top(), bounds.bottom());
        t = Rect::from_min_max(Pos2::new(target.left(), y(target.top())), Pos2::new(target.right(), y(target.bottom())));
    }
    let fits = |top: f32| top >= inner.top() && top + size.y <= inner.bottom();
    let at = |top: f32| Rect::from_min_size(Pos2::new(left, top), size);
    let above = t.top() - GAP - size.y;
    let below = t.bottom() + GAP;
    let (top, was_above) = if above >= inner.top() {
        (above, true)
    } else if fits(below) {
        (below, false)
    } else {
        (inner.top(), true)
    };
    let mut rect = at(top);

    if let Some(avoid) = avoid.filter(|a| rect.intersects(*a)) {
        let other = if was_above { below } else { above };
        let flipped = at(other);
        if fits(other) && !flipped.intersects(avoid) {
            return flipped;
        }
        let mut x = avoid.left() - GAP - size.x;
        if x < inner.left() {
            x = avoid.right() + GAP;
        }
        let x = if size.x > inner.width() { inner.left() } else { x.clamp(inner.left(), inner.right() - size.x) };
        rect = Rect::from_min_size(Pos2::new(x, rect.top()), size);
    }
    rect
}

#[derive(Clone)]
struct State {
    alpha: Glide,
    x: Glide,
    y: Glide,
    /// Where it was last placed (not risen), and so where it fades out.
    rect: Option<Rect>,
    items: Vec<MenuItem>,
    /// Each button's width, as last laid out.
    widths: Vec<f32>,
    icons_only: bool,
}

/// Each button's width for `items`, and whether they had to drop their labels to fit `bounds`.
fn layout(ctx: &egui::Context, items: &[MenuItem], bounds: Rect, m: &Metrics) -> (Vec<f32>, bool) {
    let widths: Vec<f32> = items
        .iter()
        .map(|it| {
            let label = ctx.fonts_mut(|f| f.layout_no_wrap(it.label().to_owned(), bold(m.font), Color32::WHITE).size().x);
            2.0 * m.pad_x + m.icon + m.gap + label
        })
        .collect();
    if widths.iter().sum::<f32>() > bounds.width() - 2.0 * GAP { (vec![m.height; items.len()], true) } else { (widths, false) }
}

/// What the menu shows, and where: the selection at `target`, kept inside `bounds` and off
/// `avoid` (the keyboard button), with `items` at `style`'s size. While `visible` is false it
/// fades out (or stays hidden) where it last was and takes no taps.
#[derive(Clone, Copy, Debug)]
pub struct MenuSpec<'a> {
    pub target: Rect,
    pub bounds: Rect,
    pub avoid: Option<Rect>,
    pub items: &'a [MenuItem],
    pub visible: bool,
    pub style: MenuStyle,
}

impl State {
    fn new(ctx: &egui::Context) -> Self {
        let mut alpha = Glide::new(FADE);
        alpha.snap(ctx, 0.0);
        State { alpha, x: Glide::new(GLIDE), y: Glide::new(GLIDE), rect: None, items: Vec::new(), widths: Vec::new(), icons_only: false }
    }

    /// Lay out `spec`'s items and glide to where they go; straight there when it was `hidden`.
    fn glide_to(&mut self, ctx: &egui::Context, spec: &MenuSpec<'_>, m: &Metrics, hidden: bool) {
        self.items = spec.items.to_vec();
        (self.widths, self.icons_only) = layout(ctx, &self.items, spec.bounds, m);
        let size = Vec2::new(self.widths.iter().sum::<f32>().max(m.height), m.height);
        let to = place(size, spec.target, spec.bounds, spec.avoid);
        if self.rect.is_none() || hidden {
            self.x.snap(ctx, to.left());
            self.y.snap(ctx, to.top());
        }
        let min = Pos2::new(self.x.value(ctx, to.left()), self.y.value(ctx, to.top()));
        self.rect = Some(Rect::from_min_size(min, size));
    }
}

/// Show the menu `id` as `spec` says. Draws on the foreground layer, over everything.
pub fn edit_menu_styled(ctx: &egui::Context, id: Id, spec: &MenuSpec<'_>) -> MenuShown {
    let visible = spec.visible;
    let m = spec.style.metrics();
    let mut st: State = ctx.data_mut(|d| d.get_temp(id)).unwrap_or_else(|| State::new(ctx));

    let was = st.alpha.value(ctx, st.alpha.to);
    if visible {
        let hidden = was <= 0.0 && st.alpha.to <= 0.0;
        st.glide_to(ctx, spec, &m, hidden);
    }
    let alpha = st.alpha.value(ctx, if visible { 1.0 } else { 0.0 });
    let Some(placed) = st.rect.filter(|_| alpha > 0.0 && !st.items.is_empty()) else {
        ctx.data_mut(|d| d.insert_temp(id, st));
        return MenuShown { outcome: MenuOutcome::Open, rect: None, alpha };
    };

    let drawn = placed.translate(Vec2::new(0.0, RISE * (1.0 - alpha)));
    let area = egui::Area::new(id).order(Order::Foreground).fixed_pos(drawn.min).interactable(visible);
    // (While it fades out it is no longer interactable, and lets presses through.)
    painted::note(ctx, painted::EDIT_MENU, drawn);
    let tapped = area.show(ctx, |ui| draw_buttons(ui, id, &st, &m, placed.size(), alpha)).inner;
    ctx.data_mut(|d| d.insert_temp(id, st));

    let outcome = if visible { outcome(ctx, tapped, drawn, alpha) } else { MenuOutcome::Open };
    MenuShown { outcome, rect: visible.then_some(drawn), alpha }
}

/// Draw the capsule and its buttons, `alpha` faded in; the button tapped this frame.
fn draw_buttons(ui: &mut egui::Ui, id: Id, st: &State, m: &Metrics, size: Vec2, alpha: f32) -> Option<MenuItem> {
    let radius = (m.height / 2.0) as u8;
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut p = ui.painter().clone();
    p.multiply_opacity(alpha);
    glass_pill(&p, r, radius);
    let mut tapped = None;
    let mut x = r.left();
    for (i, (&item, &w)) in st.items.iter().zip(&st.widths).enumerate() {
        let cell = Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(w, r.height()));
        let resp = ui.interact(cell, id.with(i), Sense::click());
        if resp.is_pointer_button_down_on() {
            p.rect_filled(cell, radius, white_alpha(PRESSED_ALPHA));
        } else if resp.hovered() {
            p.rect_filled(cell, radius, white_alpha(HOVER_ALPHA));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, item.label()));
        if i > 0 {
            p.vline(cell.left(), cell.y_range().shrink(DIVIDER_INSET), Stroke::new(1.0_f32, white_alpha(DIVIDER_ALPHA)));
        }
        paint_face(&p, item, cell, m, st.icons_only);
        if resp.clicked() {
            tapped = Some(item);
        }
        x += w;
    }
    p.rect_stroke(r, radius, Stroke::new(1.0_f32, white_alpha(OUTLINE_ALPHA)), StrokeKind::Inside);
    tapped
}

/// A button's icon and label in `cell`, or its icon alone in the middle.
fn paint_face(p: &Painter, item: MenuItem, cell: Rect, m: &Metrics, icon_only: bool) {
    let white = Color32::WHITE;
    if icon_only {
        paint_icon(p, item, Rect::from_center_size(cell.center(), Vec2::splat(m.icon)), white);
    } else {
        let icon = Rect::from_min_size(Pos2::new(cell.left() + m.pad_x, cell.center().y - m.icon / 2.0), Vec2::splat(m.icon));
        paint_icon(p, item, icon, white);
        p.text(Pos2::new(icon.right() + m.gap, cell.center().y), Align2::LEFT_CENTER, item.label(), bold(m.font), white);
    }
}

/// What became of a visible menu at `drawn`: a button tapped, a click elsewhere, or neither.
fn outcome(ctx: &egui::Context, tapped: Option<MenuItem>, drawn: Rect, alpha: f32) -> MenuOutcome {
    let clicked_elsewhere = || ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|pos| !drawn.contains(pos)));
    match tapped {
        Some(item) => MenuOutcome::Tapped(item),
        None if alpha > DISMISSIBLE && clicked_elsewhere() => MenuOutcome::Dismissed,
        None => MenuOutcome::Open,
    }
}

fn paint_icon(p: &Painter, item: MenuItem, r: Rect, c: Color32) {
    icon_edit(p, r, c, item.glyph());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overlays::test_support::{plain_ctx, press};

    const BOUNDS: Rect = Rect { min: Pos2::new(0.0, 0.0), max: Pos2::new(400.0, 800.0) };
    const ITEMS: [MenuItem; 2] = [MenuItem::Copy, MenuItem::Paste];
    const SIZE: Vec2 = Vec2::new(200.0, HEIGHT);

    fn target_at(x: f32, y: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(60.0, 20.0))
    }

    fn inside(r: Rect, bounds: Rect) -> bool {
        r.left() >= bounds.left() && r.right() <= bounds.right() && r.top() >= bounds.top() && r.bottom() <= bounds.bottom()
    }

    #[test]
    fn place_centres_above_the_selection() {
        let target = target_at(170.0, 400.0);
        let r = place(SIZE, target, BOUNDS, None);
        assert!(r.bottom() <= target.top() - GAP + 0.5, "{r:?}");
        assert_eq!(r.center().x, target.center().x);
    }

    #[test]
    fn place_flips_below_at_the_top() {
        let target = target_at(170.0, 0.0);
        let r = place(SIZE, target, BOUNDS, None);
        assert!(r.top() >= target.bottom(), "{r:?}");
    }

    #[test]
    fn place_stays_inside_bounds() {
        for target in [target_at(0.0, 400.0), target_at(340.0, 400.0), BOUNDS, target_at(-50.0, 900.0)] {
            let r = place(SIZE, target, BOUNDS, None);
            assert!(inside(r, BOUNDS), "{target:?} -> {r:?}");
        }
    }

    #[test]
    fn place_moves_off_the_keyboard_button() {
        let target = target_at(170.0, 400.0);
        let spot = place(SIZE, target, BOUNDS, None);
        for avoid in [spot, spot.translate(Vec2::new(0.0, -30.0)), Rect::from_min_size(Pos2::new(300.0, 340.0), Vec2::new(80.0, 80.0))] {
            let r = place(SIZE, target, BOUNDS, Some(avoid));
            assert!(!r.intersects(avoid), "{avoid:?} vs {r:?}");
            assert!(inside(r, BOUNDS), "{r:?}");
        }
        // Boxed in above and below: it moves sideways.
        let tall = Rect::from_min_size(Pos2::new(300.0, 0.0), Vec2::new(100.0, 800.0));
        let r = place(SIZE, target, BOUNDS, Some(tall));
        assert!(!r.intersects(tall) && inside(r, BOUNDS), "{r:?}");
    }

    /// One frame at `time` with `events`, showing `items` over a selection mid-pane.
    fn frame(ctx: &egui::Context, time: f64, items: &[MenuItem], visible: bool, events: Vec<egui::Event>) -> MenuShown {
        let input = egui::RawInput { screen_rect: Some(BOUNDS), time: Some(time), events, ..Default::default() };
        let mut out = None;
        let _ = ctx.run(input, |ctx| {
            out = Some(edit_menu_styled(
                ctx,
                Id::new("menu"),
                &MenuSpec { target: target_at(170.0, 400.0), bounds: BOUNDS, avoid: None, items, visible, style: MenuStyle::Touch },
            ))
        });
        out.expect("ran")
    }

    /// Frames 0.05s apart until it has faded fully in (or out); returns the last and the time.
    fn settle(ctx: &egui::Context, items: &[MenuItem], visible: bool, from: f64) -> (MenuShown, f64) {
        let mut t = from;
        let mut shown = frame(ctx, t, items, visible, vec![]);
        for _ in 0..10 {
            t += 0.05;
            shown = frame(ctx, t, items, visible, vec![]);
        }
        (shown, t)
    }

    #[test]
    fn a_tap_on_a_button_picks_it() {
        let ctx = plain_ctx();
        let (shown, t) = settle(&ctx, &ITEMS, true, 1.0);
        let rect = shown.rect.expect("shown");
        assert_eq!(shown.outcome, MenuOutcome::Open);
        let at = Pos2::new(rect.right() - 10.0, rect.center().y);
        frame(&ctx, t + 0.05, &ITEMS, true, vec![egui::Event::PointerMoved(at), press(at, true)]);
        let shown = frame(&ctx, t + 0.1, &ITEMS, true, vec![press(at, false)]);
        assert_eq!(shown.outcome, MenuOutcome::Tapped(ITEMS[1]));
    }

    #[test]
    fn a_tap_elsewhere_dismisses_it() {
        let ctx = plain_ctx();
        let (_, t) = settle(&ctx, &ITEMS, true, 1.0);
        let at = Pos2::new(30.0, 750.0);
        frame(&ctx, t + 0.05, &ITEMS, true, vec![egui::Event::PointerMoved(at), press(at, true)]);
        let shown = frame(&ctx, t + 0.1, &ITEMS, true, vec![press(at, false)]);
        assert_eq!(shown.outcome, MenuOutcome::Dismissed);
    }

    #[test]
    fn hidden_it_takes_no_taps_and_fades_out() {
        let ctx = plain_ctx();
        let (shown, t) = settle(&ctx, &ITEMS, true, 1.0);
        let rect = shown.rect.expect("shown");
        assert!(shown.alpha > 0.99);
        let hidden = frame(&ctx, t + 0.05, &ITEMS, false, vec![]);
        assert!(hidden.rect.is_none());
        let (hidden, t) = settle(&ctx, &ITEMS, false, t + 0.1);
        assert_eq!(hidden.alpha, 0.0);
        assert!(hidden.rect.is_none());
        let at = rect.center();
        frame(&ctx, t + 0.05, &ITEMS, false, vec![egui::Event::PointerMoved(at), press(at, true)]);
        let shown = frame(&ctx, t + 0.1, &ITEMS, false, vec![press(at, false)]);
        assert!(!matches!(shown.outcome, MenuOutcome::Tapped(_)), "{shown:?}");
    }

    #[test]
    fn it_draws_all_six_of_a_notes_buttons() {
        use MenuItem::*;
        let items = [Cut, Copy, Paste, Read, SelectLine, SelectAll];
        let out = render_all(&plain_ctx(), Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 800.0)), &items);
        let drawn = texts(&out.shapes);
        for item in items {
            assert!(drawn.contains(item.label()), "{item:?} isn't drawn: {drawn}");
        }
    }

    #[test]
    fn mouse_style_is_smaller() {
        let mut heights = Vec::new();
        for style in [MenuStyle::Touch, MenuStyle::Mouse] {
            let ctx = plain_ctx();
            let mut shown = None;
            for i in 0..12 {
                let input = egui::RawInput { screen_rect: Some(BOUNDS), time: Some(1.0 + i as f64 * 0.05), ..Default::default() };
                let _ = ctx.run(input, |ctx| {
                    shown = Some(edit_menu_styled(
                        ctx,
                        Id::new("menu"),
                        &MenuSpec { target: target_at(170.0, 400.0), bounds: BOUNDS, avoid: None, items: &ITEMS, visible: true, style },
                    ));
                });
            }
            heights.push(shown.and_then(|s| s.rect).expect("shown").height());
        }
        assert!(heights[1] <= MOUSE_HEIGHT + 1.0 && heights[1] < heights[0], "{heights:?}");
    }

    #[test]
    fn a_click_takes_no_focus() {
        let ctx = plain_ctx();
        let styled = |ctx: &egui::Context, time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(BOUNDS), time: Some(time), events, ..Default::default() };
            let mut out = None;
            let _ = ctx.run(input, |ctx| {
                out = Some(edit_menu_styled(
                    ctx,
                    Id::new("menu"),
                    &MenuSpec { target: target_at(170.0, 400.0), bounds: BOUNDS, avoid: None, items: &ITEMS, visible: true, style: MenuStyle::Mouse },
                ));
            });
            out.expect("ran")
        };
        let mut t = 1.0;
        let mut shown = styled(&ctx, t, vec![]);
        for _ in 0..10 {
            t += 0.05;
            shown = styled(&ctx, t, vec![]);
        }
        let rect = shown.rect.expect("shown");
        let at = Pos2::new(rect.left() + 10.0, rect.center().y);
        styled(&ctx, t + 0.05, vec![egui::Event::PointerMoved(at), press(at, true)]);
        let shown = styled(&ctx, t + 0.1, vec![press(at, false)]);
        assert_eq!(shown.outcome, MenuOutcome::Tapped(ITEMS[0]));
        assert!(ctx.memory(|m| m.focused()).is_none());
    }

    #[test]
    fn it_draws_without_glass() {
        let ctx = plain_ctx();
        let all = [MenuItem::Copy, MenuItem::Paste, MenuItem::SelectAll, MenuItem::Open, MenuItem::Search];
        let (shown, _) = settle(&ctx, &all, true, 1.0);
        let rect = shown.rect.expect("shown");
        assert!(rect.height() <= HEIGHT + 1.0, "{rect:?}");
        assert!(rect.width() > HEIGHT, "{rect:?}");
    }

    /// Every galley's text in `shapes`, however deep.
    fn texts(shapes: &[egui::epaint::ClippedShape]) -> String {
        fn walk(shape: &egui::Shape, out: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push_str(t.galley.text());
                    out.push('\n');
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = String::new();
        shapes.iter().for_each(|c| walk(&c.shape, &mut out));
        out
    }

    /// Runs frames until the menu has faded in; the last frame's output.
    fn render_all(ctx: &egui::Context, bounds: Rect, items: &[MenuItem]) -> egui::FullOutput {
        let mut out = None;
        for i in 0..12 {
            let input = egui::RawInput { screen_rect: Some(bounds), time: Some(1.0 + i as f64 * 0.05), ..Default::default() };
            out = Some(ctx.run(input, |ctx| {
                edit_menu_styled(
                    ctx,
                    Id::new("menu"),
                    &MenuSpec { target: target_at(170.0, 400.0), bounds, avoid: None, items, visible: true, style: MenuStyle::Touch },
                );
            }));
        }
        out.expect("ran")
    }

    /// Two menus that between them hold every item.
    const SETS: [&[MenuItem]; 2] = [&[MenuItem::Copy, MenuItem::Paste, MenuItem::SelectAll, MenuItem::Open], &[MenuItem::Search, MenuItem::Copy]];

    #[test]
    fn each_item_draws_its_icon() {
        let wide = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0));
        for items in SETS {
            let ctx = plain_ctx();
            let text = texts(&render_all(&ctx, wide, items).shapes);
            for item in items.iter() {
                assert_eq!(text.matches(item.glyph().char()).count(), 1, "{item:?} icon in {text:?}");
                assert_eq!(text.matches(item.label()).count(), 1, "{item:?} label in {text:?}");
            }
        }
    }

    #[test]
    fn icons_only_keeps_the_label_as_accessibility_text() {
        let narrow = Rect::from_min_size(Pos2::ZERO, Vec2::new(150.0, 800.0));
        for items in SETS {
            let ctx = plain_ctx();
            ctx.enable_accesskit();
            let out = render_all(&ctx, narrow, items);
            let text = texts(&out.shapes);
            for item in items.iter() {
                assert_eq!(text.matches(item.glyph().char()).count(), 1, "{item:?} icon in {text:?}");
                assert_eq!(text.matches(item.label()).count(), 0, "{item:?} label drawn in {text:?}");
            }
            let update = out.platform_output.accesskit_update.expect("accesskit update");
            let labels: Vec<String> = update.nodes.iter().filter_map(|(_, n)| n.label().map(str::to_owned)).collect();
            for item in items.iter() {
                assert!(labels.iter().any(|l| l == item.label()), "{item:?} in {labels:?}");
            }
        }
    }

    #[test]
    fn a_menu_fading_out_says_where_it_still_is() {
        let ctx = plain_ctx();
        (0..20).for_each(|i| _ = frame(&ctx, i as f64 * 0.016, &ITEMS, true, Vec::new()));
        frame(&ctx, 0.34, &ITEMS, false, Vec::new());
        let shown = frame(&ctx, 0.36, &ITEMS, false, Vec::new());
        assert!(shown.alpha > 0.0 && shown.rect.is_none(), "fading, and takes no taps");
        assert!(painted::rects(&ctx).iter().any(|r| r.contains(target_at(170.0, 400.0).center() - Vec2::new(0.0, GAP + 20.0))));
    }
}
