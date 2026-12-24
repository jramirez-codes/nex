//! The lines an agent changed: highlighted until they have been read.

mod random;

use egui::{Color32, Event, Pos2, Vec2};
use nex_host::notes::{FreshLine, line_hash};

use crate::project_notes::editor::tests::{Rig, layout_of};
use crate::project_notes::editor::{Editor, model::Pos};

/// What the index would say of lines `at` of the editor's text.
fn fresh(e: &Editor, at: &[usize]) -> Vec<FreshLine> {
    let hash = |line: usize| line_hash(&e.lines[line]);
    at.iter().map(|&line| FreshLine { line, hash: hash(line), id: hash(line) }).collect()
}

/// The ids [`fresh`] gives lines `at`.
fn ids(e: &Editor, at: &[usize]) -> Vec<u64> {
    fresh(e, at).iter().map(|f| f.id).collect()
}

/// An editor on `text` with lines `at` marked, after two frames.
fn marked(rig: &mut Rig, text: &str, at: &[usize]) -> Editor {
    let mut e = Editor::new(text);
    e.set_fresh(&fresh(&e, at));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    e
}

/// The user is there for `seconds`: frames with the pointer stirring.
fn watch(rig: &mut Rig, e: &mut Editor, seconds: f64) {
    for i in 0..(seconds / 0.05).round() as usize {
        rig.frame(e, vec![Event::PointerMoved(Pos2::new(2.0 + (i % 2) as f32, 590.0))]);
    }
}

/// The last frame's fills as wide as the text column.
fn fills(rig: &Rig, e: &Editor) -> Vec<(egui::Rect, Color32)> {
    let width = layout_of(e).width;
    rig.filled.iter().copied().filter(|(r, c)| (r.width() - width).abs() < 0.1 && *c != Color32::TRANSPARENT).collect()
}

/// The lines the last frame highlighted in full.
fn highlighted(rig: &Rig, e: &Editor) -> Vec<usize> {
    let full = rig.theme.green.gamma_multiply(0.12);
    let fills = fills(rig, e);
    let lines = layout_of(e).lines.iter().enumerate().filter(|(_, l)| !l.hidden);
    lines
        .filter(|(_, l)| {
            let y = l.top + l.height / 2.0 - e.scroll.pos;
            fills.iter().any(|(r, c)| *c == full && r.y_range().contains(y))
        })
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn marked_lines_are_highlighted_and_the_text_is_left_alone() {
    let mut rig = Rig::new();
    let text = "# Title\n\none\ntwo\nthree";
    let mut e = Editor::new(text);
    e.set_caret(3, 1);
    let mut lines = fresh(&e, &[2, 4]);
    lines.push(FreshLine { line: 3, hash: line_hash("something else"), id: 1 });
    lines.push(FreshLine { line: 99, hash: line_hash("two"), id: 2 });
    e.set_fresh(&lines);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [2, 4]);
    assert_eq!(e.text(), text);
    assert!(!e.take_changed());
    assert_eq!(e.caret(), (3, 1));
}

#[test]
fn neighbouring_marked_lines_make_one_block_over_blank_lines() {
    let mut rig = Rig::new();
    let e = marked(&mut rig, "one\ntwo\n\nfour\nfive\nsix", &[0, 1, 3, 5]);
    assert_eq!(fills(&rig, &e).len(), 2);
    assert_eq!(highlighted(&rig, &e), [0, 1, 2, 3, 5]);
}

#[test]
fn a_line_read_in_a_focused_pane_goes_and_is_reported_once() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "# Title\none two", &[1]);
    watch(&mut rig, &mut e, 3.0);
    assert_eq!(highlighted(&rig, &e), [1]);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    watch(&mut rig, &mut e, 1.0);
    assert_eq!(highlighted(&rig, &e), [] as [usize; 0]);
    assert_eq!(e.take_read(), ids(&e, &[1]));
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
}

#[test]
fn nothing_is_read_in_an_unfocused_pane() {
    let mut rig = Rig::new();
    rig.focused = false;
    let mut e = marked(&mut rig, "one", &[0]);
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    assert_eq!(highlighted(&rig, &e), [0]);
}

#[test]
fn a_line_scrolled_out_of_view_is_read_once_scrolled_to() {
    let mut rig = Rig::new();
    let text: Vec<String> = (0..80).map(|i| format!("line {i}")).collect();
    let mut e = marked(&mut rig, &text.join("\n"), &[70]);
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    e.set_caret(70, 0);
    watch(&mut rig, &mut e, 6.0);
    assert_eq!(e.take_read(), ids(&e, &[70]));
}

#[test]
fn a_folded_away_line_is_not_read() {
    let mut rig = Rig::new();
    let mut e = Editor::new("# One\nhidden\n# Two");
    e.toggle_fold(0);
    e.set_fresh(&fresh(&e, &[1]));
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    e.toggle_fold(0);
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn someone_who_walked_away_reads_nothing_until_they_are_back() {
    let mut rig = Rig::new();
    let mut e = Editor::new("one");
    rig.frame(&mut e, vec![]);
    rig.time += 61.0;
    e.set_fresh(&fresh(&e, &[0]));
    for _ in 0..200 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.take_read(), [] as [u64; 0]);
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), ids(&e, &[0]));
}

#[test]
fn typing_on_a_marked_line_makes_it_the_users_even_after_undo() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    let was = ids(&e, &[1]);
    e.set_caret(1, 3);
    e.insert_text("!");
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "one\ntwo");
    assert_eq!(highlighted(&rig, &e), [] as [usize; 0]);
    watch(&mut rig, &mut e, 10.0);
    // With nothing left to save, only this tells the index.
    assert_eq!(e.take_read_and_mine(), (vec![], was));
}

#[test]
fn ticking_a_marked_task_ends_its_highlight() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\n- [ ] task", &[1]);
    let lay = layout_of(&e);
    let at = lay.lines[1].checkbox().expect("a checkbox").center() + Vec2::new(lay.left, -e.scroll.pos);
    let was = ids(&e, &[1]);
    rig.click(&mut e, at);
    assert_eq!(e.text(), "one\n- [x] task");
    assert_eq!(highlighted(&rig, &e), [] as [usize; 0]);
    watch(&mut rig, &mut e, 1.0);
    rig.click(&mut e, at);
    assert_eq!(e.text(), "one\n- [ ] task");
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read_and_mine(), (vec![], was));
}

#[test]
fn edits_elsewhere_leave_the_highlight_on_its_line() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    e.set_caret(0, 3);
    e.insert_text("!");
    e.enter();
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "one!\n\ntwo");
    assert_eq!(highlighted(&rig, &e), [2]);
}

#[test]
fn a_re_read_keeps_the_time_already_read() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one two", &[0]);
    watch(&mut rig, &mut e, 2.5);
    e.set_text("above\none two");
    e.set_fresh(&fresh(&e, &[1]));
    watch(&mut rig, &mut e, 1.2);
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn a_long_block_takes_longer_but_thirty_seconds_at_most() {
    for (words, before, after) in [(40, 12.5, 1.0), (500, 29.5, 1.0)] {
        let mut rig = Rig::new();
        let mut e = marked(&mut rig, &vec!["a"; words].join(" "), &[0]);
        watch(&mut rig, &mut e, before);
        assert_eq!(e.take_read(), [] as [u64; 0], "{words} words");
        watch(&mut rig, &mut e, after);
        assert_eq!(e.take_read().len(), 1, "{words} words");
    }
}

#[test]
fn a_read_line_fades_with_animations_on() {
    let mut rig = Rig::new();
    rig.animate = true;
    let mut e = marked(&mut rig, "one", &[0]);
    let full = rig.theme.green.gamma_multiply(0.12);
    let mut read = Vec::new();
    while read.is_empty() {
        watch(&mut rig, &mut e, 0.05);
        read = e.take_read();
        assert!(rig.time < 10.0);
    }
    watch(&mut rig, &mut e, 0.2);
    let fading = fills(&rig, &e);
    assert_eq!(fading.len(), 1);
    assert!(fading[0].1.a() < full.a());
    watch(&mut rig, &mut e, 0.4);
    assert_eq!(fills(&rig, &e), []);
}

#[test]
fn a_reload_that_drops_a_line_says_nothing_of_it() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    e.set_text("one");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.take_read_and_mine(), (vec![], vec![]));
}

#[test]
fn a_line_taller_than_the_pane_is_read_once_all_of_it_was_on_screen() {
    let mut rig = Rig::new();
    rig.width = 400.0;
    let mut e = marked(&mut rig, &"word ".repeat(1500), &[0]);
    let height = layout_of(&e).lines[0].height;
    assert!(height > 1800.0, "{height}");
    watch(&mut rig, &mut e, 40.0);
    assert_eq!(e.take_read(), [] as [u64; 0], "its first screen");
    // Its end, with the middle passed over.
    e.scroll.set(height);
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    assert_eq!(fills(&rig, &e).len(), 1, "still highlighted");
    for i in 1.. {
        let at = i as f32 * 500.0;
        if at > height {
            break;
        }
        e.scroll.set(at);
        watch(&mut rig, &mut e, 0.2);
    }
    assert_eq!(e.take_read(), ids(&e, &[0]));
}

#[test]
fn a_tall_line_peeking_in_isnt_being_read_and_slows_nothing() {
    let mut rig = Rig::new();
    rig.width = 400.0;
    let short = "short\n".repeat(20);
    let mut e = marked(&mut rig, &format!("{short}{}", "word ".repeat(1500)), &[0, 20]);
    let (top, height) = (layout_of(&e).lines[20].top, layout_of(&e).lines[20].height);
    // Its first rows, at the bottom.
    e.scroll.set(top - 570.0);
    watch(&mut rig, &mut e, 40.0);
    e.take_read();
    for i in 0..=(height / 500.0) as usize + 1 {
        e.scroll.set(top + i as f32 * 500.0);
        watch(&mut rig, &mut e, 0.2);
    }
    assert_eq!(e.take_read(), [] as [u64; 0], "skimmed in seconds");
}

#[test]
fn a_short_line_above_a_peeking_tall_one_takes_its_own_time() {
    let mut rig = Rig::new();
    rig.width = 400.0;
    let mut e = Editor::new(&format!("{}short\n{}", "\n".repeat(60), "word ".repeat(1500)));
    rig.frame(&mut e, vec![]);
    let tall = layout_of(&e).lines[61].top;
    e.set_fresh(&fresh(&e, &[60, 61]));
    e.scroll.set(tall - 580.0);
    watch(&mut rig, &mut e, 4.0);
    assert_eq!(e.take_read(), ids(&e, &[60]));
}

#[test]
fn nothing_is_read_behind_a_dialog() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    rig.dialog = true;
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    rig.dialog = false;
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn a_slip_and_an_undo_leave_every_highlight() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo\nthree\ntwo", &[0, 1]);
    e.select_all();
    e.insert_text("x");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.fresh_marks(), [] as [String; 0]);
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [0, 1], "of two equal lines the same one");
    e.redo();
    rig.frame(&mut e, vec![]);
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [0, 1]);
    assert_eq!(e.take_read_and_mine(), (vec![], vec![]));
}

#[test]
fn a_line_taken_out_without_its_newline_isnt_the_users() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "mine\nagent\nend\n", &[1]);
    let whole = |e: &mut Editor| {
        e.set_caret(1, 0);
        e.move_to(Pos::new(1, 5), true);
    };
    // Typed over, and undone.
    whole(&mut e);
    e.insert_text("x");
    e.insert_text("y");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.fresh_marks(), [] as [String; 0]);
    e.undo();
    assert_eq!(e.text(), "mine\nagent\nend\n");
    assert_eq!(e.fresh_marks(), ["agent"]);
    e.redo();
    e.undo();
    assert_eq!(e.fresh_marks(), ["agent"]);
    // Cut, and pasted on the empty last line; and all of that undone.
    whole(&mut e);
    let cut = e.cut().unwrap();
    e.set_caret(3, 0);
    e.paste(&cut);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.text().as_str(), highlighted(&rig, &e)), ("mine\n\nend\nagent", vec![3]));
    e.undo();
    assert_eq!(e.fresh_marks(), [] as [String; 0]);
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [1]);
    assert_eq!(e.take_read_and_mine(), (vec![], vec![]));
    // Part of it is a change of the line itself.
    let was = ids(&e, &[1]);
    e.set_caret(1, 1);
    e.move_to(Pos::new(1, 5), true);
    e.cut();
    e.undo();
    assert_eq!(e.take_read_and_mine(), (vec![], was));
}

#[test]
fn moving_lines_moves_the_highlight_and_formatting_one_makes_it_the_users() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "mine\nagent\nend\n", &[1]);
    e.set_caret(1, 0);
    e.move_lines(true);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.text().as_str(), highlighted(&rig, &e)), ("mine\nend\nagent\n", vec![2]));
    e.undo();
    // A line of the user's moved past it.
    e.set_caret(0, 0);
    e.move_lines(true);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.text().as_str(), highlighted(&rig, &e)), ("agent\nmine\nend\n", vec![0]));
    assert_eq!(e.take_read_and_mine(), (vec![], vec![]));
    let was = ids(&e, &[0]);
    e.set_caret(0, 0);
    e.move_to(Pos::new(0, 5), true);
    assert!(e.key(egui::Key::B, crate::project_notes::editor::tests::CTRL));
    assert_eq!(e.text(), "**agent**\nmine\nend\n");
    assert_eq!(e.take_read_and_mine(), (vec![], was));
}

#[test]
fn an_undo_never_puts_a_highlight_on_an_equal_line_of_the_users() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "same\nmid\nsame", &[0]);
    let delete = |e: &mut Editor, from: Pos, to: Pos| {
        e.set_caret(from.line, from.col);
        e.move_to(to, true);
        e.cut();
    };
    delete(&mut e, Pos::new(0, 0), Pos::new(1, 0));
    delete(&mut e, Pos::new(0, 3), Pos::new(1, 4));
    assert_eq!(e.text(), "mid");
    e.undo();
    assert_eq!((e.text().as_str(), e.fresh_marks().len()), ("mid\nsame", 0));
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [0]);
}

#[test]
fn a_marked_line_keeps_its_highlight_where_it_is_moved() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "mine\nagent\nend", &[1]);
    e.set_caret(1, 0);
    e.move_to(Pos::new(2, 0), true);
    let cut = e.cut().unwrap();
    rig.frame(&mut e, vec![]);
    assert_eq!(e.fresh_marks(), [] as [String; 0]);
    e.set_caret(0, 0);
    e.paste(&cut);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.text().as_str(), highlighted(&rig, &e)), ("agent\nmine\nend", vec![0]));
    // An empty line put in above it pushes it down.
    e.set_caret(0, 0);
    e.enter();
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [1]);
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [0]);
    assert_eq!(e.take_read_and_mine(), (vec![], vec![]));
    // Pasted twice, one of them is the user's.
    e.undo();
    e.set_caret(0, 0);
    e.paste(&cut.repeat(2));
    assert_eq!(e.fresh_marks(), [] as [String; 0]);
}

#[test]
fn typing_without_input_events_is_attention() {
    let mut rig = Rig::new();
    let mut e = Editor::new("mine\ntwo");
    rig.frame(&mut e, vec![]);
    rig.time += 61.0;
    e.set_fresh(&fresh(&e, &[1]));
    e.set_caret(0, 4);
    e.insert_text("x");
    for _ in 0..100 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn a_reload_is_not_attention() {
    let mut rig = Rig::new();
    let mut e = Editor::new("mine\ntwo");
    rig.frame(&mut e, vec![]);
    rig.time += 61.0;
    e.set_text("mine\ntwo\nthree");
    e.set_fresh(&fresh(&e, &[2]));
    for _ in 0..200 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.take_read(), [] as [u64; 0]);
}

#[test]
fn following_the_reading_aid_is_attention() {
    let mut rig = Rig::new();
    let line = "several longer words about nothing worth remembering afterwards anyway";
    let mut e = Editor::new(&vec![line; 150].join("\n"));
    rig.frame(&mut e, vec![]);
    e.select_all();
    assert!(e.start_reading());
    let hands_off = |rig: &mut Rig, e: &mut Editor, frames: usize| {
        for _ in 0..frames {
            rig.time += 0.2;
            rig.frame(e, vec![]);
        }
    };
    hands_off(&mut rig, &mut e, 300);
    assert!(e.reading().is_some_and(|r| r.playing), "75 seconds on");
    e.set_fresh(&fresh(&e, &(0..150).collect::<Vec<_>>()));
    hands_off(&mut rig, &mut e, 160);
    assert!(!e.take_read().is_empty());
}

#[test]
fn the_bar_keeps_clear_of_the_text_the_fold_arrows_and_the_markers() {
    for (width, zoom) in [(800.0, 1.0), (360.0, 1.0), (360.0, 2.0)] {
        let mut rig = Rig::new();
        (rig.width, rig.zoom, rig.touch) = (width, zoom, true);
        let mut e = Editor::new("# One\ntext\n- a\n  - b");
        e.set_caret(1, 0);
        e.set_fresh(&fresh(&e, &[0, 1, 2, 3]));
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let color = rig.theme.green.gamma_multiply(0.7);
        let bars: Vec<egui::Rect> = rig.filled.iter().filter(|(_, c)| *c == color).map(|(r, _)| *r).collect();
        assert_eq!(bars.len(), 1);
        let lay = layout_of(&e);
        assert!(lay.fold_arrow(0).is_some());
        assert!(bars[0].left() >= lay.left + lay.width && bars[0].right() <= width, "{bars:?} at {width}, zoom {zoom}");
    }
}

#[test]
fn the_bar_leaves_room_for_the_dots_of_a_folded_line() {
    for width in [360.0, 800.0] {
        for chars in 20..120 {
            let mut rig = Rig::new();
            rig.width = width;
            let mut e = Editor::new(&format!("# {}\nbody\n# Next", "w".repeat(chars)));
            e.set_caret(2, 0);
            e.set_fresh(&fresh(&e, &[0]));
            rig.frame(&mut e, vec![]);
            e.toggle_fold(0);
            rig.frame(&mut e, vec![]);
            let lay = layout_of(&e);
            let dots = lay.fold_dots(0).expect("dots").translate(Vec2::new(lay.left, -e.scroll.pos));
            let color = rig.theme.green.gamma_multiply(0.7);
            let bars = rig.filled.iter().filter(|(_, c)| *c == color).map(|(r, _)| *r);
            assert!(bars.clone().count() > 0);
            assert!(bars.clone().all(|b| !b.shrink(0.01).intersects(dots)), "{dots:?} {:?}", bars.collect::<Vec<_>>());
        }
    }
}
