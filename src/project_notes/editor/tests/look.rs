//! How lines look: fonts, line heights, indents, guides and backgrounds, at any zoom.

use egui::Key;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::{Rig, SHIFT, laid_out, layout_of, places, typed};
use crate::project_notes::editor::view::heading_weight;
use crate::ui::theme::Theme;

mod faces;
mod level;

#[test]
fn headings_are_sized_like_obsidians() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "# a\n## a\n### a\n#### a\n##### a\n###### a\nbody", 6);
    let lay = layout_of(&e);
    let sizes = [(1.618_f32, 1.2), (1.462, 1.2), (1.318, 1.3), (1.188, 1.4), (1.076, 1.5), (1.0, 1.5)];
    for (k, (scale, line)) in sizes.into_iter().enumerate() {
        let v = &lay.lines[k];
        assert!((v.pitch - 16.0 * scale * line).abs() < 1e-3, "H{} line height {}", k + 1, v.pitch);
        let galley = v.galley.as_ref().expect("text");
        let font = &galley.job.sections[0].format.font_id;
        assert!((font.size - 16.0 * scale).abs() < 1e-3, "H{} font {}", k + 1, font.size);
        assert_eq!(font.family, crate::ui::surfaces::paint::bold(1.0).family, "H{} is in the bold face", k + 1);
    }
    assert!((lay.lines[6].pitch - 24.0).abs() < 1e-3, "body line height");

    // 16 points above a heading, but the first line's and one a blank line after another
    // heading; nothing below one.
    let (e, _) = laid_out(&mut rig, "# a\nbody\n## b\n\n### c\n\ntext\n\n# d", 1);
    let lay = layout_of(&e);
    let above = |n: usize| lay.lines[n].top - (lay.lines[n - 1].top + lay.lines[n - 1].height);
    assert!((lay.lines[0].top - 8.0).abs() < 1e-3, "none on the first line");
    for (n, want) in [(1, 0.0), (2, 16.0), (3, 0.0), (4, 0.0), (5, 0.0), (8, 16.0)] {
        assert!((above(n) - want).abs() < 1e-3, "line {n}: {} above, not {want}", above(n));
    }
}

#[test]
fn heading_weights_are_700_then_600() {
    assert_eq!(heading_weight(1), 700);
    for n in 2..=6 {
        assert_eq!(heading_weight(n), 600);
    }
}

#[test]
fn a_task_is_dimmed_and_struck_when_checked() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "- [x] done\n- [ ] todo\nend", 2);
    let theme = Theme::from_config(&crate::config::Config::default());
    let lay = layout_of(&e);
    let fmt = |n: usize| lay.lines[n].galley.as_ref().expect("text").job.sections[0].format.clone();
    assert_eq!(fmt(0).color, theme.text_dim);
    assert!(fmt(0).strikethrough.width > 0.0);
    assert_eq!(fmt(1).color, theme.text);
    assert_eq!(fmt(1).strikethrough.width, 0.0);
}

#[test]
fn zoom_scales_every_size() {
    let note = "# Title\n\n- item\n  - nested\n> quote\n```\ncode\n```\nbody\n  - [ ] task";
    let mut rig = Rig::new();
    let (e1, _) = laid_out(&mut rig, note, 8);
    let h1 = layout_of(&e1).height;
    rig.zoom = 2.0;
    let (e2, _) = laid_out(&mut rig, note, 8);
    let lay = layout_of(&e2);
    assert!((lay.lines[8].pitch / 1.5 - 32.0).abs() < 1e-3, "the body font is 32");
    assert!((lay.height / h1 - 2.0).abs() < 0.01, "{} vs {h1}", lay.height);
    for (a, b) in layout_of(&e1).lines.iter().zip(&lay.lines) {
        assert!((b.x - 2.0 * a.x).abs() < 1.5, "x {} vs {}", b.x, a.x);
        assert!((b.top - 2.0 * a.top).abs() < 1.0, "top {} vs {}", b.top, a.top);
        assert!((b.space - 2.0 * a.space).abs() < 1e-3);
    }
    let boxed = |e: &Editor| layout_of(e).lines[9].checkbox().expect("a box");
    assert!((boxed(&e2).width() - 32.0).abs() < 1e-3);
    assert!((boxed(&e2).left() - 2.0 * boxed(&e1).left()).abs() < 1e-3);
}

/// The width of `text` in the body font, trailing spaces included.
fn body_width(rig: &Rig, text: &str) -> f32 {
    let font = egui::FontId::proportional(16.0);
    let galley = rig.ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE));
    galley.pos_from_cursor(egui::text::CCursor::new(text.chars().count())).min.x
}

#[test]
fn list_text_boxes_and_guides_sit_at_their_levels() {
    let mut rig = Rig::new();
    // The same three levels of bullets, numbers and tasks, nested by 2 and by 4 spaces.
    let nested = |pad: &str| {
        let line = |level: usize, marker: &str| format!("{}{marker}x", pad.repeat(level));
        let lines: Vec<String> = ["- ", "1. ", "- [ ] "].iter().flat_map(|m| (0..3).map(move |k| line(k, m))).collect();
        format!("{}\nend", lines.join("\n"))
    };
    let mut drawn = Vec::new();
    for pad in ["  ", "    "] {
        let (e, _) = laid_out(&mut rig, &nested(pad), 9);
        let lay = layout_of(&e);
        for k in 0..3 {
            let base = 36.0 * k as f32;
            for (n, want) in [(k, 12.0 + body_width(&rig, "- ")), (3 + k, 12.0 + body_width(&rig, "1. ")), (6 + k, 33.6 + body_width(&rig, " "))] {
                let v = &lay.lines[n];
                assert!((v.x - base - want).abs() < 1e-3, "line {n}: x {}, not {}", v.x, base + want);
                assert!((v.space - 1.2).abs() < 1e-3);
                let (top, bottom) = (v.top - v.space, v.top + v.height + v.space);
                let guides =
                    rig.rects.iter().filter(|r| (r.width() - 1.0).abs() < 0.01 && (r.top() - top).abs() < 0.1 && (r.bottom() - bottom).abs() < 0.1);
                let xs: Vec<f32> = guides.map(|r| r.center().x - lay.left).collect();
                assert_eq!(xs.len(), k, "line {n}: {xs:?}");
                for (j, x) in xs.iter().enumerate() {
                    assert!((x - 36.0 * j as f32 - 13.6).abs() < 0.1, "line {n}: {xs:?}");
                }
            }
            let boxed = lay.lines[6 + k].checkbox().expect("a box");
            assert!((boxed.left() - base - 13.6).abs() < 1e-3 && (boxed.width() - 16.0).abs() < 1e-3, "{boxed:?}");
        }
        drawn.push(places(&e));
    }
    assert_eq!(drawn[0], drawn[1], "2 and 4 spaces draw the same");
}

#[test]
fn a_heading_takes_its_size_as_it_is_typed() {
    let sizes = [(1.618_f32, 1.2), (1.462, 1.2), (1.318, 1.3)];
    for n in 1..=3 {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, "", 0);
        for (k, key) in "#".repeat(n).chars().chain([' ']).enumerate() {
            typed(&mut e, &key.to_string());
            rig.frame(&mut e, vec![]);
            let (scale, line) = sizes[k.min(n - 1)];
            let want = 16.0 * scale * line;
            let lay = layout_of(&e);
            let (line, col) = e.caret();
            assert!((lay.lines[0].pitch - want).abs() < 1e-3, "{n} #, key {k}: pitch {}", lay.lines[0].pitch);
            let caret = lay.caret_rect(line, col).height();
            assert!((caret - want).abs() < 0.5, "{n} #, key {k}: caret {caret}, not {want}");
        }
    }
}

#[test]
fn a_wide_marker_is_scaled_into_the_pane() {
    let mut rig = Rig::new();
    rig.width = 300.0;
    let (e, _) = laid_out(&mut rig, "###### a", 0);
    let lay = layout_of(&e);
    let start = lay.left + lay.caret_rect(0, 0).min.x;
    assert!(start >= 0.0, "the marker starts at {start}");
    assert!((lay.caret_rect(0, 7).min.x - lay.lines[0].x).abs() < 1e-3);
}

#[test]
fn an_empty_line_is_as_tall_as_a_body_line() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "text\n\nmore", 1);
    let lay = layout_of(&e);
    let (body, blank) = ((lay.lines[0].pitch, lay.lines[0].height), (lay.lines[1].pitch, lay.lines[1].height));
    assert_eq!(body, blank, "the same line height");
    let (caret_empty, caret_text) = (lay.caret_rect(1, 0), lay.caret_rect(0, 2));
    assert!((caret_empty.height() - caret_text.height()).abs() < 1e-3, "{caret_empty:?} {caret_text:?}");
    assert!((caret_empty.height() - blank.1).abs() < 1e-3);
    let (before, top) = (lay.height, lay.lines[1].top);
    typed(&mut e, "x");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    assert_eq!(lay.height, before, "typing on an empty line moves nothing");
    assert_eq!(lay.lines[1].top, top);
}

#[test]
fn a_list_line_keeps_its_indent_guides_with_its_marker_shown() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "- a\n  - nested\nend", 2);
    let guide = |rig: &Rig, e: &Editor| {
        let lay = layout_of(e);
        let (x, y) = (lay.left + 13.6, lay.lines[1].top + lay.lines[1].height / 2.0);
        rig.rects.iter().any(|r| r.width() < 1.2 && (r.center().x - x).abs() < 0.5 && (r.center().y - y).abs() < 0.5)
    };
    assert!(guide(&rig, &e), "a nested line has its guide");
    e.set_caret(1, 1);
    rig.frame(&mut e, vec![]);
    assert!(layout_of(&e).lines[1].lead.is_some());
    assert!(guide(&rig, &e), "and keeps it while its marker shows");
}

#[test]
fn selected_text_takes_the_selection_foreground() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "hello world", 0);
    for _ in 0..5 {
        e.key(Key::ArrowRight, SHIFT);
    }
    rig.frame(&mut e, vec![]);
    assert!(rig.tinted.is_empty(), "unset: the text keeps its colour");
    let color = egui::Color32::from_rgb(1, 2, 3);
    rig.theme.selection_text = Some(color);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let [(c, clip)] = rig.tinted[..] else { panic!("one recoloured run: {:?}", rig.tinted) };
    assert_eq!(c, color);
    let selected = lay.selection_rects(Pos::new(0, 0), Pos::new(0, 5))[0];
    assert!((clip.width() - selected.width()).abs() < 1.0, "only the selected chars: {clip:?} {selected:?}");
}

#[test]
fn inline_code_sits_on_the_bodys_baseline() {
    let note = "body `code` x\n## head `code` x\n- item `code` x\n> quote `code` x\nend";
    for zoom in [1.0, 2.0] {
        let mut rig = Rig::new();
        rig.zoom = zoom;
        let (e, _) = laid_out(&mut rig, note, 4);
        let lay = layout_of(&e);
        for v in &lay.lines[..4] {
            let galley = v.galley.as_ref().expect("text");
            let row = &galley.rows[0];
            let text = galley.text();
            let at = |i: usize| &row.glyphs[i];
            let (body, code) = (at(0), at(text.find("code").expect("code")));
            assert!((body.pos.y - code.pos.y).abs() <= 0.5, "{text} at {zoom}: {} vs {}", body.pos.y, code.pos.y);
            // The drawn glyphs moved too: the `x` in the body and the code's `c` end alike.
            let bottom = |g: &egui::epaint::text::Glyph| {
                let first = g.first_vertex as usize;
                row.visuals.mesh.vertices[first..first + 4].iter().map(|v| v.pos.y).fold(f32::MIN, f32::max)
            };
            let x = at(text.chars().count() - 1);
            assert!((bottom(x) - bottom(code)).abs() <= 1.5, "{text} at {zoom}: {} vs {}", bottom(x), bottom(code));
            // The pill is the code's own font box, padded the same above and below.
            let top = v.text_at(egui::Pos2::ZERO, 1.0).y + row.min_y() + code.pos.y - code.font_impl_ascent;
            let middle = top + code.font_impl_height / 2.0;
            let pill = rig.rects.iter().any(|r| (r.center().y - middle).abs() < 0.1 && (r.height() - code.font_impl_height - 2.0 * zoom).abs() < 0.1);
            assert!(pill, "{text} at {zoom}: no pill around {middle}");
        }
    }
}

#[test]
fn a_deep_list_item_keeps_room_for_its_text_at_any_zoom() {
    for marker in ["- ", "1. ", "- [ ] "] {
        for zoom in [1.0, 2.0, 3.0] {
            let mut rig = Rig::new();
            (rig.width, rig.zoom, rig.touch) = (360.0, zoom, true);
            let deep: Vec<String> = (0..8).map(|k| format!("{}{marker}item", "  ".repeat(k))).collect();
            let (mut e, _) = laid_out(&mut rig, &format!("{}\nend", deep.join("\n")), 8);
            let lay = layout_of(&e);
            for k in 0..8 {
                let v = &lay.lines[k];
                assert!(lay.width - v.x >= 0.25 * lay.width, "{marker:?} level {k}, zoom {zoom}: text from {} of {}", v.x, lay.width);
                assert!(k == 0 || v.x > lay.lines[k - 1].x, "each level is further in");
                if let Some(b) = v.checkbox() {
                    assert!(b.right() < v.x && (k == 0 || b.left() > lay.lines[k - 1].checkbox().expect("a box").left()));
                }
            }
            // What is typed in the deepest is painted in the pane.
            e.set_caret(7, deep[7].len());
            typed(&mut e, "Q");
            rig.frame(&mut e, vec![]);
            let caret = layout_of(&e).caret_rect(7, deep[7].len() + 1).left() + layout_of(&e).left;
            assert!(caret < rig.width, "{marker:?} zoom {zoom}: the caret is at {caret}");
        }
    }
}

/// A link's underline sits just under its letters, at any zoom, not at the bottom of the note's
/// tall line, where egui's own underline went (a third of a line below the text).
#[test]
fn a_links_underline_sits_just_under_its_letters() {
    for zoom in [1.0, 2.0] {
        let mut rig = Rig::new();
        rig.zoom = zoom;
        let accent = rig.theme.accent;
        let (_e, _) = laid_out(&mut rig, "# Plan\n\n[docs](https://a.example)\n\nfar", 4);
        let (pos, g) = rig.painted.iter().find(|(_, g)| g.text() == "docs").expect("the link is painted");
        let row = &g.rows[0];
        let baseline = pos.y + row.min_y() + row.glyphs[0].pos.y;
        let bars: Vec<_> = rig.filled.iter().filter(|(r, c)| *c == accent && r.height() <= 2.0 * zoom && r.width() > 5.0).map(|(r, _)| *r).collect();
        assert_eq!(bars.len(), 1, "zoom {zoom}: one underline, {bars:?}");
        let bar = bars[0];
        let gap = bar.top() - baseline;
        assert!((0.0..=3.0 * zoom).contains(&gap), "zoom {zoom}: {gap} below the baseline");
        assert!(bar.bottom() < pos.y + g.size().y - 2.0 * zoom, "zoom {zoom}: above the line's bottom");
        assert!((bar.left() - pos.x - row.pos.x).abs() < 1.0 && (bar.width() - row.size.x).abs() < 1.5, "zoom {zoom}: under the word, {bar:?}");
    }
}
