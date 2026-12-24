//! The Changes pane's Liquid Glass: the selected file, the filter's pill and the floating file
//! header. Tests have no GL, so glass is its flat fallback; that is how it's found here. Of the
//! real glass only the header's material is checked.

use egui::epaint::TextShape;
use egui::{Color32, Event, Key, Pos2, Rect, Shape, Vec2};

use super::{HEIGHT, Harness};
use crate::git_diff::git::diff::FileDiff;
use crate::git_diff::view::diff::{header_material, header_rect};
use crate::git_diff::view::{FILE_HEADER_H, HUNK_CAPTION_H, HUNK_GAP, HUNK_PAD_BOTTOM, NARROW, ROW_H, SIDE, TOOLBAR_H, opaque, sidebar_width};
use crate::git_diff::{Column, Sel};
use crate::ui::theme::white_alpha;

/// The rectangles filled with `fill` in the last frame.
fn filled(h: &Harness, fill: Color32) -> Vec<Rect> {
    h.shapes.iter().filter_map(|(_, s)| if let Shape::Rect(r) = s { (r.fill == fill).then_some(r.rect) } else { None }).collect()
}

/// The selection glass `strength` strong, in the toolbar or below it.
fn glass_at(h: &Harness, strength: f32, toolbar: bool) -> Vec<Rect> {
    let fill = h.theme.accent.gamma_multiply(0.25 * strength);
    filled(h, fill).into_iter().filter(|r| (r.center().y < TOOLBAR_H) == toolbar).collect()
}

/// The list's selection glass, at either strength.
fn list_glass(h: &Harness) -> Vec<Rect> {
    [glass_at(h, 1.0, false), glass_at(h, 0.4, false)].concat()
}

/// The header's flat fill: the card's color, opaque. The narrow layout's diff has it too, but is
/// taller.
fn headers(h: &Harness) -> Vec<Rect> {
    filled(h, opaque(h.theme.card)).into_iter().filter(|r| r.height() < FILE_HEADER_H).collect()
}

fn close(a: Rect, b: Rect) -> bool {
    a.min.distance(b.min) < 0.5 && a.max.distance(b.max) < 0.5
}

fn narrow(h: &Harness) -> bool {
    h.width < NARROW
}

/// The list's width: the whole pane when it's narrow.
fn side(h: &Harness) -> f32 {
    if narrow(h) { h.width } else { sidebar_width(h.width) }
}

/// The diff column.
fn area(h: &Harness) -> Rect {
    let left = if narrow(h) { 0.0 } else { side(h) };
    Rect::from_min_max(Pos2::new(left, TOOLBAR_H), Pos2::new(h.width, HEIGHT))
}

fn text_rect(t: &TextShape) -> Rect {
    Rect::from_min_size(t.pos, t.galley.size())
}

/// The last frame's texts, with where they are.
fn texts(h: &Harness) -> impl Iterator<Item = (&TextShape, Rect)> {
    h.shapes.iter().filter_map(|(_, s)| if let Shape::Text(t) = s { Some((t, text_rect(t))) } else { None })
}

/// Where `label` is drawn in the toolbar.
fn label(h: &Harness, label: &str) -> Pos2 {
    texts(h).find(|(t, r)| t.galley.text() == label && r.center().y < TOOLBAR_H).expect("a filter label").1.center()
}

/// The middle of every file row of the list, from the top. All twelve files fit.
fn rows(h: &Harness) -> Vec<f32> {
    let mut ys: Vec<f32> = texts(h)
        .filter(|(t, r)| t.galley.text().starts_with("file") && r.left() < side(h) && r.top() > TOOLBAR_H)
        .filter(|_| !narrow(h) || !h.g.show_detail)
        .map(|(_, r)| r.center().y)
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 2.0);
    ys
}

/// Where row `y`'s highlight goes.
fn row_rect(h: &Harness, y: f32) -> Rect {
    Rect::from_min_max(Pos2::new(6.0, y - (ROW_H - 2.0) / 2.0), Pos2::new(side(h) - 6.0, y + (ROW_H - 2.0) / 2.0))
}

fn near(a: Rect, b: Rect) -> bool {
    a.min.distance(b.min) <= 1.0 && a.max.distance(b.max) <= 1.0
}

/// The hunk cards on screen, from the top.
fn cards(h: &Harness) -> Vec<Rect> {
    filled(h, white_alpha(5))
}

fn is_line_tint(h: &Harness, s: &Shape) -> bool {
    let tints = [h.theme.green.gamma_multiply(0.11), h.theme.red.gamma_multiply(0.11)];
    matches!(s, Shape::Rect(r) if tints.contains(&r.fill))
}

#[test]
fn the_selected_row_has_one_glass_dimmer_without_the_keys() {
    let mut h = Harness::new(900.0);
    let row = row_rect(&h, rows(&h)[0]);
    let strong = glass_at(&h, 1.0, false);
    assert_eq!(strong.len(), 1);
    assert!(near(strong[0], row), "{:?} is not on {row:?}", strong[0]);
    assert!(glass_at(&h, 0.4, false).is_empty());

    h.g.focus = Column::Diff;
    h.frame(vec![]);
    assert!(glass_at(&h, 1.0, false).is_empty());
    let weak = glass_at(&h, 0.4, false);
    assert_eq!(weak.len(), 1);
    assert!(near(weak[0], row));
}

#[test]
fn clicking_another_row_glides_the_glass_there() {
    let mut h = Harness::new(900.0);
    let ys = rows(&h);
    let from = list_glass(&h)[0];
    h.click(Pos2::new(40.0, ys[5]));
    h.frame(vec![]);
    h.frame(vec![]);
    let on_the_way = list_glass(&h);
    assert_eq!(on_the_way.len(), 1);
    let to = row_rect(&h, ys[5]);
    assert!(on_the_way[0].top() > from.top() + 1.0 && on_the_way[0].top() < to.top() - 1.0, "{:?}", on_the_way[0]);
    h.settle();
    assert!(near(list_glass(&h)[0], to));
}

#[test]
fn a_tint_marks_the_new_row_until_the_glass_gets_there() {
    let mut h = Harness::new(900.0);
    let ys = rows(&h);
    let tints = |h: &Harness, y: f32| {
        let row = row_rect(h, y);
        let marks = |r: &egui::epaint::RectShape| near(r.rect, row) && r.fill.a() > 0 && r.fill.r() == r.fill.a();
        h.shapes.iter().filter_map(|(_, s)| if let Shape::Rect(r) = s { marks(r).then_some(r.fill.a()) } else { None }).collect::<Vec<_>>()
    };
    assert!(tints(&h, ys[0]).is_empty());

    // Far off, the row is marked in full; the next row a little less as the glass comes over it.
    h.click(Pos2::new(40.0, ys[8]));
    h.g.focus = Column::List;
    h.frame(vec![Event::PointerGone]);
    assert_eq!(tints(&h, ys[8]), [26]);
    h.settle();
    assert!(tints(&h, ys[8]).is_empty());
    h.key(Key::ArrowUp);
    h.frame(vec![]);
    let on_the_way = tints(&h, ys[7]);
    assert!(on_the_way.len() == 1 && (1..26).contains(&on_the_way[0]), "{on_the_way:?}");
}

#[test]
fn no_glass_is_drawn_for_a_row_scrolled_out_of_the_list() {
    let mut h = Harness::with_height(900.0, 260.0);
    assert_eq!(list_glass(&h).len(), 1);
    h.wheel(Pos2::new(40.0, 150.0), -2000.0);
    h.settle();
    assert!(h.g.list_scroll.pos > ROW_H * 3.0);
    assert!(list_glass(&h).is_empty(), "{:?}", list_glass(&h));
}

#[test]
fn the_headers_glass_is_tinted_with_the_card_over_any_backdrop() {
    let h = Harness::new(900.0);
    let glass = header_material(&h.theme);
    assert_eq!((glass.body, glass.glow), (0.0, 0.0), "a glow would lighten it");
    let (tint, card) = (glass.tint.to_srgba_unmultiplied(), opaque(h.theme.card));
    assert!(tint[3] >= 220, "{tint:?}");
    for (t, c) in tint.into_iter().zip([card.r(), card.g(), card.b()]) {
        assert!(t.abs_diff(c) <= 2, "{tint:?} is not {card:?}");
    }
}

/// Whether the header shows what changed ("Added") for the first file, in a narrow pane.
fn shows_the_badge(width: f32) -> bool {
    let mut h = Harness::new(width);
    let y = rows(&h)[1];
    h.click(Pos2::new(40.0, y));
    h.settle();
    let header = header_rect(area(&h));
    texts(&h).any(|(t, r)| t.galley.text() == "Added" && header.contains(r.center()))
}

#[test]
fn the_badge_shows_down_to_a_phones_width() {
    assert!(shows_the_badge(360.0));
    assert!(!shows_the_badge(300.0));
}

#[test]
fn the_scrollbar_runs_from_the_header_to_the_bottom() {
    let mut h = Harness::new(900.0);
    let column = area(&h);
    let thumb = |h: &Harness| {
        let at_edge = |r: &Rect| (r.right() - (column.right() - 3.0)).abs() < 0.5 && r.width() < 10.0;
        h.shapes.iter().rev().find_map(|(_, s)| if let Shape::Rect(r) = s { at_edge(&r.rect).then_some(r.rect) } else { None }).expect("a thumb")
    };
    h.wheel(column.center(), 0.0);
    (0..20).for_each(|_| h.frame(vec![]));
    assert!((thumb(&h).top() - (column.top() + FILE_HEADER_H + 4.0)).abs() < 0.5, "{:?}", thumb(&h));
    h.key(Key::End);
    h.settle();
    assert!((thumb(&h).bottom() - (HEIGHT - 4.0)).abs() < 0.5, "{:?}", thumb(&h));
}

#[test]
fn messages_are_centered_below_the_header() {
    let mut h = Harness::new(900.0);
    let below = area(&h).with_min_y(area(&h).top() + FILE_HEADER_H);
    let y = below.center().y - (below.height() * 0.06).min(30.0) + 6.0;
    let kinds = [
        (Ok(FileDiff { binary: true, ..Default::default() }), "Binary File"),
        (Ok(FileDiff::default()), "No Content Changes"),
        (Err("the index is locked".to_string()), "Couldn't Load the Diff"),
    ];
    for (diff, title) in kinds {
        h.show(diff);
        h.settle();
        let at = texts(&h).find(|(t, _)| t.galley.text() == title).expect(title).1.center();
        assert!((at.y - y).abs() < 1.0 && (at.x - below.center().x).abs() < 1.0, "{title}: {at:?}, not at {y}");
        assert_eq!(headers(&h).len(), 1, "{title}");
    }
}

#[test]
fn the_filters_glass_is_on_the_picked_segment() {
    let mut h = Harness::new(900.0);
    let pill = glass_at(&h, 1.0, true);
    assert_eq!(pill.len(), 1);
    assert!(pill[0].contains(label(&h, "All")));

    h.key(Key::Num2);
    h.settle();
    let pill = glass_at(&h, 1.0, true);
    assert_eq!(pill.len(), 1);
    assert!(pill[0].contains(label(&h, "Changes 9")));
    assert!(!pill[0].contains(label(&h, "All")));
}

#[test]
fn the_header_floats_over_the_scrolled_diff() {
    let mut h = Harness::new(900.0);
    let at = header_rect(area(&h));
    assert_eq!(headers(&h).len(), 1);
    assert!(close(headers(&h)[0], at));

    h.wheel(area(&h).center(), -300.0);
    h.settle();
    assert!(h.g.diff_scroll.pos > 0.0);
    assert_eq!(headers(&h).len(), 1);
    assert!(close(headers(&h)[0], at));

    let fill = opaque(h.theme.card);
    let header = h.shapes.iter().position(|(_, s)| matches!(s, Shape::Rect(r) if r.fill == fill)).unwrap();
    let last_line = h.shapes.iter().rposition(|(_, s)| is_line_tint(&h, s)).unwrap();
    assert!(header > last_line, "a diff line is painted over the header");
    let under = h.shapes.iter().any(|(clip, s)| is_line_tint(&h, s) && s.visual_bounding_rect().intersect(*clip).intersects(at));
    assert!(under, "no diff line runs under the header");
}

#[test]
fn hunks_start_under_the_header_and_n_puts_the_next_one_there() {
    let mut h = Harness::new(900.0);
    let top = area(&h).top() + FILE_HEADER_H + HUNK_GAP;
    assert!((cards(&h)[0].top() - top).abs() < 0.5);

    h.key(Key::N);
    h.settle();
    let second = cards(&h).into_iter().find(|r| (r.top() - top).abs() < 0.5);
    assert!(second.is_some(), "{:?}", cards(&h));
    // The first card is above it, under the header.
    assert!(cards(&h)[0].top() < top - 1.0);
}

#[test]
fn the_end_of_the_diff_is_at_the_panes_bottom() {
    let mut h = Harness::new(900.0);
    h.key(Key::End);
    h.settle();
    let bottom = cards(&h).last().unwrap().bottom();
    assert!((bottom - (HEIGHT - HUNK_GAP)).abs() < 0.5, "{bottom}");
}

/// Everything colored in the row at `y` but its name and folder: the badge, its letter, the
/// icon and the line counts.
fn inks(h: &Harness, y: f32) -> Vec<(String, Vec<Color32>)> {
    let row = row_rect(h, y);
    let mut out = Vec::new();
    for (_, s) in &h.shapes {
        match s {
            Shape::Rect(r) if r.rect.size() == Vec2::splat(16.0) && row.contains(r.rect.center()) => {
                out.push(("badge".to_string(), vec![r.fill]));
            }
            Shape::Text(t) if row.contains(text_rect(t).center()) => {
                let text = t.galley.text();
                if !text.starts_with("file") && text != "src" {
                    out.push((text.to_string(), t.galley.job.sections.iter().map(|s| s.format.color).collect()));
                }
            }
            _ => {}
        }
    }
    out
}

fn name_color(h: &Harness, y: f32) -> Color32 {
    let row = row_rect(h, y);
    let (t, _) = texts(h).find(|(t, r)| t.galley.text().starts_with("file") && row.contains(r.center())).expect("a name");
    t.galley.job.sections[0].format.color
}

#[test]
fn a_selected_row_keeps_its_inks() {
    let mut h = Harness::new(900.0);
    let ys = rows(&h);
    let selected = inks(&h, ys[0]);
    assert!(selected.len() >= 4, "badge, letter, icon and counts: {selected:?}");
    assert_eq!(name_color(&h, ys[0]), h.theme.text_bright);

    h.click(Pos2::new(40.0, ys[4]));
    h.settle();
    assert_eq!(inks(&h, ys[0]), selected);
    assert_eq!(name_color(&h, ys[0]), h.theme.text);
}

#[test]
fn only_the_header_is_glass_in_the_diff_column() {
    let h = Harness::new(900.0);
    let column = area(&h);
    for strength in [1.0, 0.4] {
        assert!(glass_at(&h, strength, false).iter().all(|r| r.right() < column.left()));
    }
    let headers = headers(&h);
    assert_eq!(headers.len(), 1);
    assert!(close(headers[0], header_rect(column)));
    for tint in [h.theme.green, h.theme.red] {
        assert!(!filled(&h, tint.gamma_multiply(0.11)).is_empty());
    }
    // Up to the last line, whatever is taller than a line or a caption is a plain hunk card,
    // and nothing has the soft shadow that glass and its flat look have.
    let last_line = h.shapes.iter().rposition(|(_, s)| is_line_tint(&h, s)).unwrap();
    for (_, s) in &h.shapes[..=last_line] {
        if let Shape::Rect(r) = s
            && r.rect.center().x > column.left()
            && r.rect.top() > TOOLBAR_H
        {
            assert_eq!(r.blur_width, 0.0, "a shadow behind the lines: {:?}", r.rect);
            let card = r.fill == white_alpha(5) || r.fill == Color32::TRANSPARENT;
            assert!(card || r.rect.height() <= HUNK_CAPTION_H, "{:?} is filled {:?}", r.rect, r.fill);
        }
    }
}

#[test]
fn the_narrow_headers_back_button_returns_to_the_list() {
    let mut h = Harness::new(420.0);
    let y = rows(&h)[1];
    h.click(Pos2::new(40.0, y));
    h.settle();
    assert!(h.g.show_detail);
    assert!(list_glass(&h).is_empty());

    let header = header_rect(area(&h));
    h.click(Pos2::new(header.left() + SIDE + 10.0, header.center().y));
    h.settle();
    assert!(!h.g.show_detail);
    assert!(headers(&h).is_empty());
    assert_eq!(list_glass(&h).len(), 1);
}

/// A small seeded generator (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

const KEYS: [Key; 18] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::J,
    Key::K,
    Key::N,
    Key::P,
    Key::Home,
    Key::End,
    Key::PageDown,
    Key::PageUp,
    Key::Tab,
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::ArrowDown,
    Key::N,
];

fn random_step(h: &mut Harness, rng: &mut Random) {
    match rng.below(12) {
        0..=3 => h.key(KEYS[rng.below(KEYS.len() as u64) as usize]),
        4 | 5 => {
            let column = area(h);
            let at = match rng.below(3) {
                0 => Pos2::new(40.0, 300.0),
                1 => column.center(),
                _ => header_rect(column).center(),
            };
            h.wheel(at, rng.below(4000) as f32 - 2000.0);
        }
        6 | 7 => {
            let ys = rows(h);
            if !ys.is_empty() {
                h.click(Pos2::new(40.0, ys[rng.below(ys.len() as u64) as usize]));
                // The list was drawn before it took the click.
                h.frame(vec![]);
            }
        }
        8 => {
            let name = ["STAGED", "CHANGES"][rng.below(2) as usize];
            let at = texts(h).find(|(t, r)| t.galley.text() == name && r.top() > TOOLBAR_H).map(|(_, r)| r.center());
            if let Some(at) = at {
                h.click(at);
                h.frame(vec![]);
            }
        }
        9 => h.show(match rng.below(6) {
            0 => Err("the index is locked".to_string()),
            1 => Ok(FileDiff { binary: true, ..Default::default() }),
            2 => Ok(FileDiff::default()),
            _ => Ok(super::diff()),
        }),
        10 => {
            h.width = 420.0 + rng.below(681) as f32;
            h.frame(vec![]);
        }
        _ => (0..=rng.below(4)).for_each(|_| h.frame(vec![])),
    }
}

/// What holds after any step, the pane's columns at rest.
fn check(h: &Harness, at: &str) {
    // The list has the glass whenever it shows the selected file (every row fits).
    let listed = h.g.selected.as_ref().is_some_and(|s| h.g.visible_files().contains(s));
    let marked = listed && !(narrow(h) && h.g.show_detail);
    assert_eq!(list_glass(h).len(), usize::from(marked), "{at}: {:?}", list_glass(h));
    let filter = usize::from(h.width >= 420.0);
    assert_eq!(glass_at(h, 1.0, true).len(), filter, "{at}: {:?}", glass_at(h, 1.0, true));

    let column = area(h);
    let showing = h.g.selected.is_some() && (!narrow(h) || h.g.show_detail);
    let found = headers(h);
    if showing {
        assert_eq!(found.len(), 1, "{at}: {found:?}");
        assert!(close(found[0], header_rect(column)), "{at}: {:?}", found[0]);
    } else {
        assert!(found.is_empty(), "{at}: {found:?}");
    }

    let card = HUNK_CAPTION_H + 30.0 * h.g.view.line_height + HUNK_PAD_BOTTOM;
    let content = FILE_HEADER_H + 5.0 * (HUNK_GAP + card) + HUNK_GAP;
    let max = (content - column.height()).max(0.0);
    let pos = h.g.diff_scroll.pos;
    assert!((0.0..=max + 0.01).contains(&pos), "{at}: scrolled to {pos} of {max}");
}

/// Settled, the glass is exactly on the selected file's row, if the list is showing.
fn check_glass_is_home(h: &Harness, at: &str) {
    let ys = rows(h);
    if ys.is_empty() {
        return;
    }
    let files = h.g.visible_files();
    assert_eq!(ys.len(), files.len(), "{at}");
    let Some(k) = h.g.selected.as_ref().and_then(|s: &Sel| files.iter().position(|f| f == s)) else {
        return;
    };
    let glass = glass_at(h, if h.g.focus == Column::List { 1.0 } else { 0.4 }, false);
    assert_eq!(glass.len(), 1, "{at}: {glass:?}");
    assert!(near(glass[0], row_rect(h, ys[k])), "{at}: {:?} is not on row {k}", glass[0]);
}

#[test]
fn random_input_keeps_one_glass_one_header_and_the_scroll_in_range() {
    for seed in 1..=8_u64 {
        let mut rng = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut h = Harness::new(900.0);
        for step in 0..150 {
            let before = (h.width, h.g.show_detail);
            random_step(&mut h, &mut rng);
            // A narrow pane slides between its columns: wait for that to end.
            if narrow(&h) && before != (h.width, h.g.show_detail) {
                h.settle();
            }
            let at = format!("seed {seed}, step {step}");
            check(&h, &at);
            if step % 10 == 9 {
                h.settle();
                check(&h, &at);
                check_glass_is_home(&h, &at);
            }
        }
    }
}
