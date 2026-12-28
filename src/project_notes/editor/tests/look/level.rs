//! What is level with what, measured on what is painted: a list line's marker with its text, and
//! letters with their row. The middle of a text is the middle of the ink of a capital H.

use std::sync::Arc;

use egui::{Galley, Pos2, Rect, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::{Rig, layout_of};

const SCALES: [f32; 6] = [1.0, 1.25, 1.5, 2.0, 2.625, 3.0];
const ZOOMS: [f32; 5] = [0.8, 1.0, 1.1, 1.5, 2.0];
const WIDTHS: [f32; 2] = [800.0, 340.0];

/// A rig at a display scale, a zoom and a width. The scale holds from the frame after it is set,
/// so one is run here.
fn rig_at(scale: f32, zoom: f32, width: f32) -> Rig {
    let mut rig = Rig::new();
    rig.zoom = zoom;
    rig.width = width;
    rig.ctx.set_pixels_per_point(scale);
    rig.frame(&mut Editor::new(""), vec![]);
    rig.frame(&mut Editor::new(""), vec![]);
    assert_eq!(rig.ctx.pixels_per_point(), scale);
    rig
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

/// The last `ch` of the first row (or of row `r`) of a galley painted at `pos`.
fn ink_at(rig: &Rig, pos: Pos2, g: &Galley, r: usize, ch: char) -> Ink {
    let row = &g.rows[r];
    let glyph = row.glyphs.iter().rfind(|g| g.chr == ch).unwrap_or_else(|| panic!("no {ch} in {:?}", g.text()));
    let baseline = round_px(rig, pos.y) + row.pos.y + glyph.pos.y;
    let top = baseline + glyph.uv_rect.offset.y;
    Ink { top, bottom: top + glyph.uv_rect.size.y, baseline }
}

/// Where this very galley was painted.
fn place(rig: &Rig, g: &Arc<Galley>) -> Pos2 {
    rig.painted.iter().find(|(_, p)| Arc::ptr_eq(p, g)).unwrap_or_else(|| panic!("{:?} isn't painted", g.text())).0
}

/// The last `ch` in the first row of a line's text.
fn ink(rig: &Rig, e: &Editor, line: usize, ch: char) -> Ink {
    let v = &layout_of(e).lines[line];
    let g = v.galley.as_ref().expect("text");
    ink_at(rig, place(rig, g), g, 0, ch)
}

/// The top and bottom of the line's first row on screen.
fn first_row(e: &Editor, line: usize) -> (f32, f32) {
    let v = &layout_of(e).lines[line];
    let top = origin(e).y + v.top;
    (top, top + v.pitch)
}

/// The one of `found` in the line's first row that is nearest to `y`.
fn nearest<T>(e: &Editor, line: usize, y: f32, found: impl Iterator<Item = (f32, T)>, case: &str) -> (f32, T) {
    let (top, bottom) = first_row(e, line);
    found
        .filter(|(m, _)| (top..=bottom).contains(m))
        .min_by(|a, b| (a.0 - y).abs().total_cmp(&(b.0 - y).abs()))
        .unwrap_or_else(|| panic!("{case}: no marker between {top} and {bottom}"))
}

/// The task boxes painted, as egui draws them: their edges on whole pixels.
fn boxes(rig: &Rig) -> impl Iterator<Item = Rect> + '_ {
    let side = round_px(rig, 16.0 * rig.zoom);
    rig.rects.iter().filter(move |r| (r.width() - side).abs() < 0.01 && (r.height() - side).abs() < 0.01).copied()
}

/// The marker of `v` is level with its text: a bullet's or box's middle with the middle of the
/// `H`, a number's baseline with the `H`'s.
fn assert_level(rig: &Rig, e: &Editor, line: usize, marker: &str, case: &str) {
    let h = ink(rig, e, line, 'H');
    let near = 0.5 / rig.ctx.pixels_per_point() + 0.01;
    if marker.starts_with("- [") {
        let found = boxes(rig).map(|r| ((round_px(rig, r.top()) + round_px(rig, r.bottom())) / 2.0, ()));
        let (middle, ()) = nearest(e, line, h.middle(), found, case);
        assert!((middle - h.middle()).abs() <= near, "{case}: box at {middle}, H at {} ({h:?})", h.middle());
    } else if marker.starts_with("- ") {
        let radius = 2.4 * rig.zoom;
        let found = rig.circles.iter().filter(|c| (c.1 - radius).abs() < 0.01).map(|c| (c.0.y, ()));
        let (middle, ()) = nearest(e, line, h.middle(), found, case);
        assert!((middle - h.middle()).abs() <= near, "{case}: bullet at {middle}, H at {} ({h:?})", h.middle());
    } else {
        let digit = marker.chars().next().expect("a number");
        let found = rig.painted.iter().filter(|(_, g)| g.text() == marker.trim_end()).map(|(pos, g)| {
            let d = ink_at(rig, *pos, g, 0, digit);
            (d.middle(), d.baseline)
        });
        let (_, baseline) = nearest(e, line, h.middle(), found, case);
        assert!((baseline - h.baseline).abs() <= 0.01, "{case}: number on {baseline}, H on {}", h.baseline);
    }
}

#[test]
fn a_marker_is_level_with_its_text() {
    let notes: [&[&str]; 2] = [&["- ", "1. "], &["- [ ] ", "- [x] "]];
    for scale in SCALES {
        for zoom in ZOOMS {
            for width in WIDTHS {
                for markers in notes {
                    let items: Vec<(&str, usize)> = markers.iter().flat_map(|&m| (0..3).map(move |level| (m, level))).collect();
                    let lines: Vec<String> = items.iter().map(|(m, level)| format!("{}{m}Hold", "  ".repeat(*level))).collect();
                    let mut rig = rig_at(scale, zoom, width);
                    let e = painted(&mut rig, &format!("{}\nend", lines.join("\n")), lines.len());
                    let lay = layout_of(&e);
                    for (line, (marker, level)) in items.iter().enumerate() {
                        assert_eq!(lay.lines[line].level, *level);
                        let case = format!("{marker:?} level {level}, scale {scale}, zoom {zoom}, width {width}");
                        assert_level(&rig, &e, line, marker, &case);
                    }
                }
            }
        }
    }
}

#[test]
fn a_marker_goes_with_the_first_row_of_a_wrapped_item() {
    let long = "Hold on to the line while it goes on and on, well past the edge of a narrow pane, and then past it once more";
    for scale in SCALES {
        for zoom in ZOOMS {
            for marker in ["- ", "- [ ] "] {
                let mut rig = rig_at(scale, zoom, 340.0);
                let e = painted(&mut rig, &format!("{marker}{long}\nend"), 1);
                let v = &layout_of(&e).lines[0];
                let case = format!("{marker:?}, scale {scale}, zoom {zoom}");
                let rows = v.galley.as_ref().expect("text").rows.len();
                assert!(rows >= 3, "{case}: {rows} rows");
                assert_level(&rig, &e, 0, marker, &case);
            }
        }
    }
}

#[test]
fn a_marker_is_level_with_styled_text() {
    let styled = ["**Hold**", "*Hold*", "[Hold](https://a.example)", "`Hold` then H"];
    for scale in SCALES {
        for zoom in ZOOMS {
            for marker in ["- ", "- [ ] "] {
                let lines: Vec<String> = styled.iter().map(|s| format!("{marker}{s}")).collect();
                let mut rig = rig_at(scale, zoom, 800.0);
                let e = painted(&mut rig, &format!("{}\nend", lines.join("\n")), lines.len());
                for (line, text) in styled.iter().enumerate() {
                    let case = format!("{marker:?} {text}, scale {scale}, zoom {zoom}");
                    assert_level(&rig, &e, line, marker, &case);
                }
            }
        }
    }
}

#[test]
fn text_stays_where_it_is_when_its_marker_shows() {
    for scale in SCALES {
        for zoom in ZOOMS {
            for marker in ["- ", "- [ ] ", "1. ", "# ", "> "] {
                let case = format!("{marker:?}, scale {scale}, zoom {zoom}");
                let mut rig = rig_at(scale, zoom, 800.0);
                let mut e = painted(&mut rig, &format!("{marker}Hold\nend"), 1);
                let before = ink(&rig, &e, 0, 'H');
                assert!(layout_of(&e).lines[0].lead.is_none(), "{case}: the marker is hidden");
                e.set_caret(0, 0);
                settle(&mut rig, &mut e);
                let v = &layout_of(&e).lines[0];
                let after = ink(&rig, &e, 0, 'H');
                assert!((after.top - before.top).abs() <= 0.01, "{case}: the H went from {} to {}", before.top, after.top);
                let lead = v.lead.as_ref().unwrap_or_else(|| panic!("{case}: the marker shows"));
                let first = marker.chars().next().expect("a marker");
                let shown = ink_at(&rig, place(&rig, lead), lead, 0, first);
                assert!((shown.baseline - after.baseline).abs() <= 0.01, "{case}: marker on {}, text on {}", shown.baseline, after.baseline);
            }
        }
    }
}

#[test]
fn a_click_on_a_box_where_it_is_drawn_ticks_it() {
    for scale in SCALES {
        for zoom in [1.0, 2.0] {
            for corner in [0, 1] {
                let case = format!("corner {corner}, scale {scale}, zoom {zoom}");
                let mut rig = rig_at(scale, zoom, 800.0);
                let mut e = painted(&mut rig, "- [ ] Hold\nend", 1);
                let drawn: Vec<Rect> = boxes(&rig).collect();
                assert_eq!(drawn.len(), 1, "{case}: {drawn:?}");
                let inside = [drawn[0].min + Vec2::splat(0.5), drawn[0].max - Vec2::splat(0.5)];
                rig.click(&mut e, inside[corner]);
                assert_eq!(e.text(), "- [x] Hold\nend", "{case}: {drawn:?}");
            }
        }
    }
}

/// The `H` is in the middle of the row from `top`, `height` high, to within a pixel.
fn assert_centred(rig: &Rig, h: Ink, top: f32, height: f32, case: &str) {
    let middle = top + height / 2.0;
    let off = h.middle() - middle;
    assert!(off.abs() <= 1.0 / rig.ctx.pixels_per_point() + 0.001, "{case}: H {off} off the middle of its row ({h:?}, {middle})");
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
    for scale in SCALES {
        for zoom in ZOOMS {
            for (note, line) in notes {
                let mut rig = rig_at(scale, zoom, 800.0);
                let e = painted(&mut rig, note, note.lines().count() - 1);
                let v = &layout_of(&e).lines[line];
                let case = format!("{note:?} line {line}, scale {scale}, zoom {zoom}");
                let (g, at) = match &v.table {
                    Some(table) => (&table.cells[0].galley, Vec2::new(v.x, v.top) + table.cells[0].at),
                    None => (v.galley.as_ref().expect("text"), Vec2::new(v.x, v.top)),
                };
                let row = &g.rows[0];
                let h = ink_at(&rig, place(&rig, g), g, 0, 'H');
                assert_centred(&rig, h, (origin(&e) + at).y + row.pos.y, row.size.y, &case);
            }
        }
    }
}
