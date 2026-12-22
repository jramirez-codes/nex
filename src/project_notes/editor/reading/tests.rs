//! The player: its clock, keys, pointer, scrolling and marks.

use egui::{Event, Key, Modifiers, MouseWheelUnit, Pos2, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::reading::ReadCommand;
use crate::project_notes::editor::tests::{CTRL, Rig};

const NONE: Modifiers = Modifiers::NONE;

/// `text` shown, all of it selected and a reading of it started.
fn started(text: &str) -> (Rig, Editor) {
    let mut rig = Rig::new();
    let mut e = Editor::new(text);
    e.select_all();
    rig.frame(&mut e, vec![]);
    assert!(e.start_reading());
    rig.frame(&mut e, vec![]);
    (rig, e)
}

/// The word lit up now.
fn lit(e: &Editor) -> String {
    let r = e.reading.as_ref().expect("a reading");
    let w = &r.script.words[r.current];
    e.lines[w.line].chars().skip(w.cols.start).take(w.cols.len()).collect()
}

/// The middle of the char at `col` of `line`, on screen.
fn spot(e: &Editor, line: usize, col: usize) -> Pos2 {
    let (_, lay) = e.view.as_ref().unwrap();
    let r = lay.caret_rect(line, col);
    Pos2::new(lay.left + r.min.x + 3.0, r.center().y - e.scroll.pos)
}

fn key(e: &mut Editor, k: Key) {
    assert_eq!(e.reading_key(k, NONE), Some(true), "{k:?}");
}

#[test]
fn the_words_that_matter_light_up_in_turn_and_play_starts_over_at_the_end() {
    let (mut rig, mut e) = started("The cat sat. It never ran.");
    let mut seen = vec![lit(&e)];
    for _ in 0..100 {
        rig.frame(&mut e, vec![]);
        if seen.last() != Some(&lit(&e)) {
            seen.push(lit(&e));
        }
    }
    assert_eq!(seen, ["cat", "sat.", "never", "ran."]);
    assert!(!e.reading().unwrap().playing, "it stops at the end, still open");
    key(&mut e, Key::Space);
    rig.frame(&mut e, vec![]);
    assert_eq!((lit(&e).as_str(), e.reading().unwrap().playing), ("cat", true));
}

#[test]
fn a_reading_takes_about_as_long_as_its_speed_says() {
    // 50 words of one length at 250 a minute: 12 seconds.
    let (mut rig, mut e) = started(&"planet ".repeat(50));
    let mut frames = 1;
    while e.reading().unwrap().playing {
        rig.frame(&mut e, vec![]);
        frames += 1;
        assert!(frames < 400, "it never ends");
    }
    let secs = f64::from(frames) * 0.05;
    assert!((11.8..12.4).contains(&secs), "{secs} s");
}

#[test]
fn paused_it_stays_on_its_word() {
    let (mut rig, mut e) = started("One horse gallops home");
    key(&mut e, Key::Space);
    let word = lit(&e);
    for _ in 0..60 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(lit(&e), word);
}

#[test]
fn left_and_right_go_by_sentence() {
    let (_rig, mut e) = started("Red fox. Blue whale swims north today. Green frog.");
    key(&mut e, Key::Space);
    key(&mut e, Key::ArrowRight);
    assert_eq!(lit(&e), "Blue");
    key(&mut e, Key::ArrowRight);
    key(&mut e, Key::ArrowRight);
    assert_eq!(lit(&e), "Green", "there is none after the last");
    key(&mut e, Key::ArrowLeft);
    assert_eq!(lit(&e), "Blue", "at a sentence's start: the one before");
    // Further in, back to its own start.
    e.reading.as_mut().unwrap().jump(6);
    assert_eq!(lit(&e), "today.");
    key(&mut e, Key::ArrowLeft);
    assert_eq!(lit(&e), "Blue");
    key(&mut e, Key::ArrowLeft);
    key(&mut e, Key::ArrowLeft);
    assert_eq!(lit(&e), "Red");
}

#[test]
fn up_and_down_change_the_speed_within_its_range() {
    let (_rig, mut e) = started("One horse");
    assert_eq!(e.reading().unwrap().wpm, 250);
    key(&mut e, Key::ArrowUp);
    assert_eq!(e.reading().unwrap().wpm, 300);
    for _ in 0..20 {
        key(&mut e, Key::ArrowUp);
    }
    assert_eq!(e.reading().unwrap().wpm, 700);
    for _ in 0..20 {
        key(&mut e, Key::ArrowDown);
    }
    assert_eq!(e.reading().unwrap().wpm, 150);
}

#[test]
fn no_key_edits_the_note_and_escape_stops() {
    let text = "Some horse\n- [ ] gallops";
    let (mut rig, mut e) = started(text);
    for k in [Key::Enter, Key::Backspace, Key::Delete, Key::Tab, Key::Home, Key::Space, Key::ArrowUp] {
        key(&mut e, k);
    }
    for k in [Key::Z, Key::Y, Key::A] {
        assert_eq!(e.reading_key(k, CTRL), Some(true), "{k:?}");
    }
    assert_eq!(e.reading_key(Key::T, CTRL), Some(false), "the app's own shortcuts still run");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), text);
    assert!(!e.take_changed());
    key(&mut e, Key::Escape);
    assert_eq!(e.reading(), None);
    assert!(!e.has_selection(), "typing now would replace what was read");
    assert_eq!(e.reading_key(Key::Space, NONE), None);
}

/// What each line shows besides its text: whether it is raw, and its marker in the margin.
fn syntax(e: &Editor) -> Vec<(bool, Option<String>)> {
    let (_, lay) = e.view.as_ref().unwrap();
    lay.lines.iter().map(|v| (v.raw, v.lead.as_ref().map(|g| g.text().to_owned()))).collect()
}

/// Where each line's text starts, and how tall the line is.
fn places(e: &Editor) -> Vec<(f32, f32, f32)> {
    let (_, lay) = e.view.as_ref().unwrap();
    lay.lines.iter().map(|v| (v.x, v.top, v.height)).collect()
}

/// Where each line is and what it shows.
fn drawn(e: &Editor) -> Vec<(f32, f32, String)> {
    let (_, lay) = e.view.as_ref().unwrap();
    lay.lines.iter().map(|v| (v.top, v.x, v.galley.as_ref().map(|g| g.text().to_owned()).unwrap_or_default())).collect()
}

/// A line of every kind that has syntax to show.
const MARKED: &str = "# The plan\n\nSome **bold** words, a [link](https://example.com) and `code`.\n- a bullet item\n    - one inside it\n- [ ] a task to do\n- [x] a task that is done\n1. a numbered item\n> a quote\n\n---\n\n```rust\nlet code = 1;\n```\n## Last heading\nThe **last words** here.";

/// A pane used by finger at a phone's width, and a desktop's.
const PANES: [(f32, bool); 2] = [(360.0, true), (800.0, false)];

fn pane((width, touch): (f32, bool)) -> Rig {
    let mut rig = Rig::new();
    (rig.width, rig.touch) = (width, touch);
    rig
}

/// Read `from..to` of [`MARKED`] to its end in `pane`: all the while every line is as it is with
/// no caret in the note, and no line moves, from before the reading to after it.
fn reads_rendered(size: (f32, bool), from: Pos, to: Pos) {
    let mut rig = pane(size);
    rig.focused = false;
    let mut plain = Editor::new(MARKED);
    rig.frame(&mut plain, vec![]);
    let rendered = (drawn(&plain), syntax(&plain));

    let mut rig = pane(size);
    let mut e = Editor::new(MARKED);
    (e.anchor, e.caret) = (Some(from), to);
    rig.frame(&mut e, vec![]);
    assert_ne!((drawn(&e), syntax(&e)), rendered, "selected, it shows syntax");
    let before = places(&e);

    assert!(e.start_reading());
    let (mut lines, mut frames) = (vec![], 0);
    while frames == 0 || e.reading().unwrap().playing {
        rig.frame(&mut e, vec![]);
        let line = {
            let r = e.reading.as_ref().unwrap();
            r.script.words[r.current].line
        };
        assert_eq!((drawn(&e), syntax(&e)), rendered, "reading line {line} at {size:?}");
        assert_eq!(places(&e), before, "reading line {line} at {size:?}");
        if lines.last() != Some(&line) {
            lines.push(line);
        }
        frames += 1;
        assert!(frames < 2000, "it never ended");
    }
    assert!(lines.len() > 3, "it went over the lines: {lines:?}");

    // Going back over it, and closing it: only the caret's line shows its syntax again.
    key(&mut e, Key::ArrowLeft);
    rig.frame(&mut e, vec![]);
    assert_eq!((drawn(&e), syntax(&e)), rendered);
    key(&mut e, Key::Escape);
    rig.frame(&mut e, vec![]);
    assert_eq!(places(&e), before, "closed at {size:?}");
    for (n, (now, plain)) in syntax(&e).iter().zip(&rendered.1).enumerate() {
        assert!(n == e.caret.line || now == plain, "line {n}: {now:?}");
    }
}

#[test]
fn the_whole_note_stays_rendered_and_still_while_it_is_read() {
    for size in PANES {
        reads_rendered(size, Pos::new(0, 0), Pos::new(16, 24));
    }
}

#[test]
fn a_heading_a_bullet_and_a_task_stay_rendered_and_still() {
    for size in PANES {
        // From inside the heading to inside the task, and the other way around.
        reads_rendered(size, Pos::new(0, 3), Pos::new(5, 12));
        reads_rendered(size, Pos::new(5, 12), Pos::new(0, 3));
    }
}

#[test]
fn bold_text_the_selection_ends_in_stays_rendered() {
    for size in PANES {
        reads_rendered(size, Pos::new(3, 0), Pos::new(16, 10));
    }
}

#[test]
fn the_current_word_and_the_next_are_marked_where_they_are() {
    let (mut rig, mut e) = started("The cat never sat");
    key(&mut e, Key::Space);
    rig.frame(&mut e, vec![]);
    let marked = |line: usize, col: usize| {
        let at = spot(&e, line, col);
        rig.rects.iter().any(|r| r.contains(at) && r.width() < 80.0)
    };
    assert!(marked(0, 4), "cat");
    assert!(marked(0, 8), "never, the next one");
    assert!(!marked(0, 0) && !marked(0, 14), "nothing else is");
}

#[test]
fn the_view_follows_but_not_right_after_the_user_scrolled() {
    let text: Vec<String> = (0..120).map(|n| format!("Horse{n} gallops.")).collect();
    let (mut rig, mut e) = started(&text.join("\n"));
    let on_screen = |e: &Editor| {
        let r = e.reading.as_ref().unwrap();
        let (_, lay) = e.view.as_ref().unwrap();
        let y = lay.caret_rect(r.script.words[r.current].line, 0).center().y - e.scroll.pos;
        (0.0..600.0).contains(&y)
    };
    assert_eq!(e.scroll.pos, 0.0);
    e.reading.as_mut().unwrap().jump(120);
    for _ in 0..30 {
        rig.frame(&mut e, vec![]);
    }
    assert!(e.scroll.pos > 0.0 && on_screen(&e), "it scrolled to the word");

    // The user scrolls back up: it stays there for 3 seconds, then follows again.
    let wheel = Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, 5000.0), modifiers: NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(400.0, 300.0)), wheel]);
    for _ in 0..40 {
        rig.frame(&mut e, vec![]);
    }
    assert!(!on_screen(&e), "it took the view back at once");
    for _ in 0..60 {
        rig.frame(&mut e, vec![]);
    }
    assert!(on_screen(&e), "it never followed again");
}

#[test]
fn going_somewhere_right_after_scrolling_shows_it_at_once() {
    let text: Vec<String> = (0..120).map(|n| format!("Horse{n} gallops.")).collect();
    let (mut rig, mut e) = started(&text.join("\n"));
    key(&mut e, Key::Space);
    rig.frame(&mut e, vec![]);
    for go in [Key::ArrowRight, Key::ArrowLeft, Key::Space] {
        let wheel = Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, -5000.0), modifiers: NONE };
        rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(400.0, 300.0)), wheel]);
        for _ in 0..10 {
            rig.frame(&mut e, vec![]);
        }
        assert!(e.scroll.pos > 500.0, "scrolled away");
        key(&mut e, go);
        for _ in 0..20 {
            rig.frame(&mut e, vec![]);
        }
        let line = {
            let r = e.reading.as_ref().unwrap();
            r.script.words[r.current].line
        };
        assert!((0.0..600.0).contains(&spot(&e, line, 0).y), "{go:?}: {:?}", spot(&e, line, 0));
    }
}

#[test]
fn the_end_of_a_note_scrolls_clear_of_the_bar() {
    let text: Vec<String> = (0..60).map(|n| format!("Horse{n} gallops.")).collect();
    let (mut rig, mut e) = started(&text.join("\n"));
    key(&mut e, Key::Space);
    let last = e.reading.as_ref().unwrap().script.words.len() - 1;
    e.reading.as_mut().unwrap().jump(last);
    for _ in 0..30 {
        rig.frame(&mut e, vec![]);
    }
    assert!(spot(&e, 59, 0).y < 600.0 - 120.0, "{:?}", spot(&e, 59, 0));
}

#[test]
fn a_click_goes_on_from_a_word_and_ticks_and_selects_nothing() {
    let (mut rig, mut e) = started("- [ ] first job\nsome horse gallops");
    key(&mut e, Key::Space);
    let selected = e.selection();
    let p = spot(&e, 1, 12);
    rig.click(&mut e, p);
    assert_eq!(lit(&e), "gallops");
    let p = spot(&e, 0, 3) - Vec2::new(4.0, 0.0);
    rig.click(&mut e, p);
    rig.click(&mut e, Pos2::new(500.0, 500.0));
    assert_eq!(e.text(), "- [ ] first job\nsome horse gallops");
    assert_eq!((lit(&e).as_str(), e.selection()), ("gallops", selected));
}

#[test]
fn it_ends_when_the_text_changes_on_disk() {
    let (mut rig, mut e) = started("One horse gallops");
    e.set_text("One horse gallops home");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.reading(), None);
    assert_eq!(e.selection(), None, "typing would replace what was read");
}

#[test]
fn folded_text_is_skipped_and_stays_folded() {
    let mut rig = Rig::new();
    let mut e = Editor::new("# Horses\nThey gallop.\n# Cats\nThey sleep.\n# Dogs\nThey bark.");
    rig.frame(&mut e, vec![]);
    e.toggle_fold(2);
    e.select_all();
    rig.frame(&mut e, vec![]);
    let before = drawn(&e);
    assert!(e.start_reading());
    let mut read = vec![];
    for _ in 0..400 {
        rig.frame(&mut e, vec![]);
        if read.last() != Some(&lit(&e)) {
            read.push(lit(&e));
        }
    }
    assert_eq!(read, ["Horses", "gallop.", "Cats", "Dogs", "bark."]);
    assert_eq!(drawn(&e), before);
    assert!(e.folds.is_folded(2));
}

#[test]
fn a_fold_arrow_does_nothing_until_the_reading_is_closed() {
    let mut rig = Rig::new();
    let mut e = Editor::new("# Horses\nThey gallop.\n# Cats\nThey sleep.");
    rig.frame(&mut e, vec![]);
    let arrow = |e: &Editor| {
        let (_, lay) = e.view.as_ref().unwrap();
        lay.fold_arrow(0).unwrap().center() + Vec2::new(lay.left, -e.scroll.pos)
    };
    let at = arrow(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.hover_line, Some(0));
    e.select_all();
    assert!(e.start_reading());
    rig.frame(&mut e, vec![]);
    assert_eq!(e.hover_line, None, "the arrow doesn't show");
    let at = arrow(&e);
    rig.click(&mut e, at);
    assert!(!e.folds.is_folded(0));
    key(&mut e, Key::Escape);
    rig.frame(&mut e, vec![]);
    let at = arrow(&e);
    rig.click(&mut e, at);
    assert!(e.folds.is_folded(0));
}

#[test]
fn there_must_be_something_to_read() {
    let mut e = Editor::new("```\nlet x = 1;\n```");
    assert!(!e.start_reading(), "nothing is selected");
    e.select_all();
    assert!(!e.start_reading(), "only code is");
    assert_eq!(e.reading(), None);
    e.reading_command(ReadCommand::PlayPause);
    assert_eq!(e.reading(), None);
}
