//! What raw syntax shows, and that showing it moves nothing; arrows drawn for `->`.

use egui::{Pos2, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::{NOTE, Rig, laid_out, layout_of, places};

#[test]
fn only_the_carets_block_is_raw() {
    let mut rig = Rig::new();
    let mut e = Editor::new(NOTE);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "# ") && shown.iter().any(|t| t == "Title"), "the caret's heading shows its marker: {shown:?}");
    assert!(shown.iter().any(|t| t.contains("bold")));
    assert!(!shown.iter().any(|t| t.contains("**")), "the other lines render: {shown:?}");
    e.set_caret(2, 7);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "Some **bold** text"), "{shown:?}");
    assert!(!shown.iter().any(|t| t.contains("# ")), "the heading renders again: {shown:?}");
    rig.focused = false;
    let shown = rig.frame(&mut e, vec![]);
    assert!(!shown.iter().any(|t| t.contains("**")), "nothing is raw without the keyboard: {shown:?}");
}

#[test]
fn syntax_shows_on_the_caret_line_only() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "# H\n**bold** x\nplain", 2);
    assert!(!shown.iter().any(|t| t.contains('#') || t.contains("**")), "{shown:?}");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t.contains("**")), "{shown:?}");
    assert!(!shown.iter().any(|t| t.contains('#')), "{shown:?}");
    e.set_caret(0, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "# ") && shown.iter().any(|t| t == "H"), "{shown:?}");
}

#[test]
fn a_rule_is_drawn_and_raw_on_its_line() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "a\n---\nb", 0);
    assert!(!shown.iter().any(|t| t.contains("---")), "{shown:?}");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "---"), "{shown:?}");
}

/// The text of each line's galley, but code's.
fn texts(e: &Editor) -> Vec<Option<String>> {
    let lines = layout_of(e).lines.iter();
    lines.map(|v| v.galley.as_ref().filter(|_| !v.kind.is_code_block()).map(|g| g.text().to_owned())).collect()
}

#[test]
fn showing_syntax_never_moves_text() {
    let note = "# One\n\n## Two\n- a\n  - b\n1. c\n- [ ] d\n  - [x] e\n> q\n```\ncode\n```\nplain **text**";
    let mut rig = Rig::new();
    rig.focused = false;
    let (mut e, _) = laid_out(&mut rig, note, 0);
    let (want_places, want_texts) = (places(&e), texts(&e));
    let markers: Vec<usize> = layout_of(&e).lines.iter().map(|v| v.marker).collect();
    rig.focused = true;
    for (line, &marker) in markers.iter().enumerate() {
        for col in [marker, 0] {
            e.set_caret(line, col);
            rig.frame(&mut e, vec![]);
            assert_eq!(places(&e), want_places, "caret at {line}:{col}");
            assert_eq!(texts(&e), want_texts, "caret at {line}:{col}");
        }
    }
}

#[test]
fn inline_syntax_shows_only_with_the_caret_in_it() {
    let mut rig = Rig::new();
    rig.focused = false;
    let (mut e, _) = laid_out(&mut rig, "some **bold** and more text", 0);
    let carets = |e: &Editor| [0, 2, 20].map(|c| layout_of(e).caret_rect(0, c).min.x);
    let (want_places, want_texts, want_carets) = (places(&e), texts(&e), carets(&e));
    rig.focused = true;
    for col in [0, 2, 20] {
        e.set_caret(0, col);
        rig.frame(&mut e, vec![]);
        assert_eq!((places(&e), texts(&e), carets(&e)), (want_places.clone(), want_texts.clone(), want_carets), "col {col}");
    }
    e.set_caret(0, 9);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "some **bold** and more text"), "{shown:?}");
}

#[test]
fn an_arrow_shows_as_typed_only_with_the_caret_beside_it() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "go -> on\nplain", 1);
    assert!(shown.iter().any(|t| t.contains('→')), "{shown:?}");
    assert!(!shown.iter().any(|t| t.contains("->")), "{shown:?}");
    for (col, typed) in [(0, false), (2, false), (3, true), (4, true), (5, true), (6, false)] {
        e.set_caret(0, col);
        let shown = rig.frame(&mut e, vec![]);
        assert_eq!(shown.iter().any(|t| t.contains("->")), typed, "at {col}: {shown:?}");
        assert_eq!(shown.iter().any(|t| t.contains('→')), !typed, "at {col}: {shown:?}");
    }
    assert_eq!(e.text(), "go -> on\nplain");
}

#[test]
fn columns_after_an_arrow_shown_as_typed_are_right() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "go -> on\nplain", 1);
    e.set_caret(0, 5);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let xs: Vec<f32> = (0..=8).map(|col| lay.caret_rect(0, col).min.x).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "each char has its own place: {xs:?}");
    for (col, x) in xs.iter().enumerate() {
        assert_eq!(lay.col_at(0, Vec2::new(x + 0.5, lay.lines[0].top + 2.0)), col);
    }
    // A click past it: the arrow is drawn again, and the caret is where it was clicked.
    let at = Pos2::new(lay.left + xs[7] + 0.5, lay.lines[0].top + 5.0);
    rig.click(&mut e, at);
    assert_eq!(e.caret(), (0, 7));
}

#[test]
fn a_click_and_a_selection_map_across_an_arrow() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "go -> on\nplain", 1);
    let lay = layout_of(&e);
    assert!(!lay.lines[0].raw, "the line is rendered");
    for col in [0, 3, 5, 6, 8] {
        let at = Vec2::new(lay.caret_rect(0, col).min.x + 0.5, lay.lines[0].top + 2.0);
        assert_eq!(lay.col_at(0, at), col);
    }
    let (from, to) = (lay.caret_rect(0, 3).min.x, lay.caret_rect(0, 5).min.x);
    assert!(to > from, "{to} vs {from}");
    let rects = lay.selection_rects(Pos::new(0, 3), Pos::new(0, 5));
    assert_eq!(rects.len(), 1);
    assert!((rects[0].width() - (to - from)).abs() < 0.5, "{} vs {}", rects[0].width(), to - from);
}

#[test]
fn code_keeps_its_arrows() {
    let mut rig = Rig::new();
    let (_, shown) = laid_out(&mut rig, "`a->b`\n\n```\nx->y\n```\n\nplain", 6);
    assert!(!shown.iter().any(|t| t.contains('→')), "{shown:?}");
}

#[test]
fn the_fonts_have_the_arrow() {
    let mut rig = Rig::new();
    rig.frame(&mut Editor::new(""), vec![]);
    for font in [egui::FontId::proportional(16.0), crate::ui::surfaces::paint::bold(16.0)] {
        assert!(rig.ctx.fonts_mut(|f| f.has_glyph(&font, '→')), "{font:?}");
    }
}
