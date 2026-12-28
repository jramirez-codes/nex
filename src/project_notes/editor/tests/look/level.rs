//! What is level with what, measured on what is painted: a list line's marker with its text, and
//! letters with their row and with each other. The middle of a text is the middle of the ink of a
//! capital H.

use std::sync::Arc;

use egui::{Galley, Pos2, Rect, Vec2};

use super::faces::faces;
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::{Rig, layout_of};

const SCALES: [f32; 6] = [1.0, 1.25, 1.5, 2.0, 2.625, 3.0];
const ZOOMS: [f32; 5] = [0.8, 1.0, 1.1, 1.5, 2.0];

/// What was found off, each with its case.
type Off = Vec<String>;

/// Run `check` in every font, at every display scale and zoom, and fail with all it finds off.
fn everywhere(check: impl Fn(&mut Rig, &mut Off)) {
    let mut off = Off::new();
    let mut cases = 0;
    for (name, fonts) in faces() {
        let mut rig = Rig::new();
        if let Some(fonts) = fonts {
            rig.ctx.set_fonts(fonts);
        }
        for scale in SCALES {
            for zoom in ZOOMS {
                rig.zoom = zoom;
                rig.width = 800.0;
                // (Long enough that no click makes a double one with the last case's.)
                rig.time += 2.0;
                // The scale holds from the frame after it is set.
                rig.ctx.set_pixels_per_point(scale);
                rig.frame(&mut Editor::new(""), vec![]);
                rig.frame(&mut Editor::new(""), vec![]);
                assert_eq!(rig.ctx.pixels_per_point(), scale);
                let mut found = Off::new();
                check(&mut rig, &mut found);
                off.extend(found.into_iter().map(|what| format!("{name}, scale {scale}, zoom {zoom}: {what}")));
                cases += 1;
            }
        }
    }
    assert!(off.is_empty(), "{} off in {cases} cases:\n{}", off.len(), off[..off.len().min(60)].join("\n"));
}

/// Enough frames for a note to be laid out and painted as it stays.
fn settle(rig: &mut Rig, e: &mut Editor) {
    for _ in 0..3 {
        rig.frame(e, vec![]);
    }
}

/// An editor on `text`, painted, its caret at the start of `line`.
fn painted(rig: &mut Rig, text: &str, line: usize) -> Editor {
    let mut e = Editor::new(text);
    e.set_caret(line, 0);
    settle(rig, &mut e);
    e
}

fn round_px(rig: &Rig, y: f32) -> f32 {
    let scale = rig.ctx.pixels_per_point();
    (y * scale).round() / scale
}

/// Where the column's own coordinates start on screen.
fn origin(e: &Editor) -> Vec2 {
    Vec2::new(layout_of(e).left, -e.scroll.pos)
}

/// A glyph as it is on screen.
#[derive(Clone, Copy, Debug)]
struct Ink {
    top: f32,
    bottom: f32,
    baseline: f32,
}

impl Ink {
    fn middle(self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

/// Every `ch` of the first row of a galley painted at `pos`: where its drawn corners are.
fn inks(rig: &Rig, pos: Pos2, g: &Galley, ch: char) -> Vec<Ink> {
    let row = &g.rows[0];
    let y = round_px(rig, pos.y) + row.pos.y;
    let ink = |glyph: &egui::epaint::text::Glyph| {
        let first = glyph.first_vertex as usize;
        let ys = row.visuals.mesh.vertices[first..first + 4].iter().map(|v| v.pos.y);
        Ink { top: y + ys.clone().fold(f32::MAX, f32::min), bottom: y + ys.fold(f32::MIN, f32::max), baseline: y + glyph.pos.y }
    };
    row.glyphs.iter().filter(|g| g.chr == ch).map(ink).collect()
}

/// The last of [`inks`].
fn ink_at(rig: &Rig, pos: Pos2, g: &Galley, ch: char) -> Ink {
    *inks(rig, pos, g, ch).last().unwrap_or_else(|| panic!("no {ch} in {:?}", g.text()))
}

/// Where this very galley was painted.
fn place(rig: &Rig, g: &Arc<Galley>) -> Pos2 {
    rig.painted.iter().find(|(_, p)| Arc::ptr_eq(p, g)).unwrap_or_else(|| panic!("{:?} isn't painted", g.text())).0
}

/// The last `ch` in the first row of a line's text.
fn ink(rig: &Rig, e: &Editor, line: usize, ch: char) -> Ink {
    let v = &layout_of(e).lines[line];
    let g = v.galley.as_ref().expect("text");
    ink_at(rig, place(rig, g), g, ch)
}

/// The one of `found` in the line's first row that is nearest to `y`.
fn nearest(e: &Editor, line: usize, y: f32, found: impl Iterator<Item = (f32, f32)>) -> (f32, f32) {
    let v = &layout_of(e).lines[line];
    let top = origin(e).y + v.top;
    found
        .filter(|(m, _)| (top..=top + v.pitch).contains(m))
        .min_by(|a, b| (a.0 - y).abs().total_cmp(&(b.0 - y).abs()))
        .unwrap_or_else(|| panic!("no marker on line {line}"))
}

/// The task boxes painted, as egui draws them: their edges on whole pixels.
fn boxes(rig: &Rig) -> impl Iterator<Item = Rect> + '_ {
    let side = round_px(rig, 16.0 * rig.zoom);
    rig.rects.iter().filter(move |r| (r.width() - side).abs() < 0.01 && (r.height() - side).abs() < 0.01).copied()
}

/// The marker of `line` is level with its text: a bullet's or box's middle with the middle of the
/// `H`, to within half a pixel, and a number's baseline with the `H`'s.
fn check_level(rig: &Rig, e: &Editor, line: usize, marker: &str, off: &mut Off) {
    let h = ink(rig, e, line, 'H');
    let near = 0.5 / rig.ctx.pixels_per_point() + 0.01;
    let (at, want, near) = if marker.starts_with("- [") {
        let found = boxes(rig).map(|r| ((round_px(rig, r.top()) + round_px(rig, r.bottom())) / 2.0, 0.0));
        (nearest(e, line, h.middle(), found).0, h.middle(), near)
    } else if marker.starts_with("- ") {
        let radius = 2.4 * rig.zoom;
        let found = rig.circles.iter().filter(|c| (c.1 - radius).abs() < 0.01).map(|c| (c.0.y, 0.0));
        (nearest(e, line, h.middle(), found).0, h.middle(), near)
    } else {
        let digit = marker.chars().next().expect("a number");
        let found = rig.painted.iter().filter(|(_, g)| g.text() == marker.trim_end()).map(|(pos, g)| {
            let d = ink_at(rig, *pos, g, digit);
            (d.middle(), d.baseline)
        });
        (nearest(e, line, h.middle(), found).1, h.baseline, 0.01)
    };
    if (at - want).abs() > near {
        off.push(format!("line {line}, {marker:?} at {at}, its text at {want} ({h:?})"));
    }
}

#[test]
fn a_marker_is_level_with_its_text() {
    let notes: [&[&str]; 2] = [&["- ", "1. "], &["- [ ] ", "- [x] "]];
    everywhere(|rig, off| {
        for width in [800.0, 340.0] {
            rig.width = width;
            for markers in notes {
                let items: Vec<(&str, usize)> = markers.iter().flat_map(|&m| (0..3).map(move |level| (m, level))).collect();
                let lines: Vec<String> = items.iter().map(|(m, level)| format!("{}{m}Hold", "  ".repeat(*level))).collect();
                let e = painted(rig, &format!("{}\nend", lines.join("\n")), lines.len());
                for (line, (marker, level)) in items.iter().enumerate() {
                    assert_eq!(layout_of(&e).lines[line].level, *level);
                    check_level(rig, &e, line, marker, off);
                }
            }
        }
    });
}

#[test]
fn a_marker_goes_with_the_first_row_of_a_wrapped_item() {
    let long = "Hold on to the line while it goes on and on, well past the edge of a narrow pane, and then past it once more";
    everywhere(|rig, off| {
        rig.width = 340.0;
        for marker in ["- ", "- [ ] "] {
            let e = painted(rig, &format!("{marker}{long}\nend"), 1);
            let rows = layout_of(&e).lines[0].galley.as_ref().expect("text").rows.len();
            assert!(rows >= 3, "{marker:?}: {rows} rows");
            check_level(rig, &e, 0, marker, off);
        }
    });
}

#[test]
fn a_marker_is_level_with_styled_text() {
    let styled = ["**Hold**", "*Hold*", "[Hold](https://a.example)", "`Hold` then H"];
    everywhere(|rig, off| {
        for marker in ["- ", "- [ ] "] {
            let lines: Vec<String> = styled.iter().map(|s| format!("{marker}{s}")).collect();
            let e = painted(rig, &format!("{}\nend", lines.join("\n")), lines.len());
            for line in 0..styled.len() {
                check_level(rig, &e, line, marker, off);
            }
        }
    });
}

/// Bold, code and regular letters on one line share a baseline, whatever their fonts' ascents.
#[test]
fn letters_of_every_style_share_a_baseline() {
    let text = "H **H** `H` *H* **`H`** H";
    // Two notes, so that each is in view as a whole at any zoom; and how many of its lines have text.
    let notes =
        [(format!("{text}\n- {text}\n- [x] {text}\n> {text}\n# {text}\nend"), 5), (format!("| {text} | b |\n|---|---|\n| {text} | c |\nend"), 2)];
    everywhere(|rig, off| {
        for (note, count) in &notes {
            let e = painted(rig, note, note.lines().count() - 1);
            let mut seen = 0;
            for (line, v) in layout_of(&e).lines.iter().enumerate() {
                let cell = v.table.as_ref().and_then(|t| t.cells.first()).map(|c| &c.galley);
                let Some(g) = v.galley.as_ref().or(cell).filter(|g| g.text().contains('H')) else { continue };
                let all = inks(rig, place(rig, g), g, 'H');
                assert_eq!(all.len(), 6, "line {line} is one row");
                seen += 1;
                // An H stands on its baseline, so its ink ends there too: what is drawn moved along.
                let level = |i: &Ink| (i.baseline - all[0].baseline).abs() <= 0.01 && (i.bottom - all[0].baseline).abs() <= 0.01;
                if !all.iter().all(level) {
                    off.push(format!("line {line} of {note:?}: {all:?}"));
                }
            }
            assert_eq!(seen, *count);
        }
    });
}

#[test]
fn text_stays_where_it_is_when_its_marker_shows() {
    everywhere(|rig, off| {
        for marker in ["- ", "- [ ] ", "1. ", "# ", "> "] {
            let mut e = painted(rig, &format!("{marker}Hold\nend"), 1);
            let before = ink(rig, &e, 0, 'H');
            assert!(layout_of(&e).lines[0].lead.is_none(), "{marker:?} is hidden");
            e.set_caret(0, 0);
            settle(rig, &mut e);
            let after = ink(rig, &e, 0, 'H');
            if (after.top - before.top).abs() > 0.01 {
                off.push(format!("{marker:?}: the H went from {} to {}", before.top, after.top));
            }
            let lead = layout_of(&e).lines[0].lead.as_ref().unwrap_or_else(|| panic!("{marker:?} shows"));
            let shown = ink_at(rig, place(rig, lead), lead, marker.chars().next().expect("a marker"));
            if (shown.baseline - after.baseline).abs() > 0.01 {
                off.push(format!("{marker:?} on {}, its text on {}", shown.baseline, after.baseline));
            }
        }
    });
}

#[test]
fn a_click_on_a_box_where_it_is_drawn_ticks_it() {
    everywhere(|rig, off| {
        for corner in [0, 1] {
            rig.time += 2.0;
            let mut e = painted(rig, "- [ ] Hold\nend", 1);
            let drawn: Vec<Rect> = boxes(rig).collect();
            assert_eq!(drawn.len(), 1, "{drawn:?}");
            let inside = [drawn[0].min + Vec2::splat(0.5), drawn[0].max - Vec2::splat(0.5)];
            rig.click(&mut e, inside[corner]);
            if e.text() != "- [x] Hold\nend" {
                off.push(format!("a click in corner {corner} of {drawn:?} missed"));
            }
        }
    });
}

#[test]
fn letters_are_in_the_middle_of_their_row() {
    // Each note and the line of it that is looked at.
    let notes = [
        ("Hold\nend", 0),
        ("# Hold\nend", 0),
        ("## Hold\nend", 0),
        ("### Hold\nend", 0),
        ("#### Hold\nend", 0),
        ("##### Hold\nend", 0),
        ("###### Hold\nend", 0),
        ("> Hold\nend", 0),
        ("```\nHold\n```\nend", 1),
        ("| Head | b |\n|---|---|\n| Hold | c |\nend", 0),
        ("| Head | b |\n|---|---|\n| Hold | c |\nend", 2),
    ];
    everywhere(|rig, off| {
        // Two roundings to a pixel, each half of one at worst: the letters' way down in the row,
        // and the line's top, which the row's own place isn't rounded to. The rest is for floats.
        let near = 1.0 / rig.ctx.pixels_per_point() + 0.001;
        for (note, line) in notes {
            let e = painted(rig, note, note.lines().count() - 1);
            let v = &layout_of(&e).lines[line];
            let (g, at) = match &v.table {
                Some(table) => (&table.cells[0].galley, v.top + table.cells[0].at.y),
                None => (v.galley.as_ref().expect("text"), v.top),
            };
            let row = &g.rows[0];
            let middle = origin(&e).y + at + row.pos.y + row.size.y / 2.0;
            let h = ink_at(rig, place(rig, g), g, 'H');
            if (h.middle() - middle).abs() > near {
                off.push(format!("{note:?}: H {} off the middle of its row ({h:?}, {middle})", h.middle() - middle));
            }
        }
    });
}
