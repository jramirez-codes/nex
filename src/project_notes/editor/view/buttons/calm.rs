//! Tests of what keeps the buttons where they are while the note is typed in, of clicks in their
//! own row, and that a button which has just moved under the pointer takes no press.

use egui::{Event, Pos2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;

use super::guards::{layout, on_screen, own_row, press, still};

/// Two shell blocks under some text.
const TWO: &str = "intro\n```sh\necho one\n```\n```sh\necho two\n```\nafter";

/// The editor on `text` in a pane `width` wide at `zoom`, the caret on the last line, still.
fn settled(text: &str, width: f32, zoom: f32) -> (Rig, Editor) {
    let mut rig = Rig::new();
    (rig.width, rig.zoom) = (width, zoom);
    let mut e = Editor::new(text);
    e.set_caret(text.lines().count() - 1, 0);
    still(&mut rig, &mut e);
    (rig, e)
}

/// The centre of block `block`'s Run button, on screen.
fn run_of(e: &Editor, block: usize) -> Pos2 {
    on_screen(e, layout(e).run_button(block).expect("Run")).center()
}

/// Where the first block's Run is in a note of `like`'s text, pane and zoom: where a changed
/// editor draws it next.
fn next_run(rig: &Rig, e: &Editor) -> Pos2 {
    let mut probe = Editor::new(&e.text());
    probe.set_caret(e.caret().0, e.caret().1);
    let mut other = Rig::new();
    (other.width, other.zoom) = (rig.width, rig.zoom);
    other.frame(&mut probe, vec![]);
    run_of(&probe, 0)
}

fn tops(e: &Editor) -> Vec<(f32, f32)> {
    layout(e).lines.iter().map(|v| (v.top, v.height)).collect()
}

#[test]
fn an_unclosed_quote_moves_nothing() {
    for lang in ["sh", "bash", "zsh", "console", "SH"] {
        let line = if lang == "console" { "$ echo hi" } else { "echo hi" };
        for (zoom, widths) in [(1.0, 220..310), (1.5, 300..420)] {
            for width in widths.step_by(3) {
                let (mut rig, mut e) = settled(&format!("intro\n```{lang}\n{line}\n```\nafter"), width as f32, zoom);
                e.set_caret(2, line.len());
                rig.frame(&mut e, vec![]);
                let (before, runs) = (tops(&e), layout(&e).block_run[0].is_some());
                for typed in [" ", "\""] {
                    e.insert_text(typed);
                    rig.frame(&mut e, vec![]);
                    assert_eq!(tops(&e), before, "{lang}, width {width}, zoom {zoom}, after {typed:?}");
                }
                assert!(!runs || layout(&e).block_run[0].is_none(), "the quote hides Run");
                e.insert_text("\"");
                rig.frame(&mut e, vec![]);
                assert_eq!(tops(&e), before, "{lang}, width {width}, zoom {zoom}, closed");
            }
        }
    }
}

#[test]
fn a_click_in_the_buttons_own_row_goes_to_the_first_code_line() {
    for touch in [false, true] {
        for y in [0.5, 6.0, 11.0, 20.0, 31.0] {
            for x in [-10.0, 2.0, 40.0, 150.0] {
                let (mut rig, mut e) = settled("intro\n```sh\nls\n```\nafter", 300.0, 1.5);
                rig.touch = touch;
                assert!(own_row(&e), "no own row");
                let block = on_screen(&e, layout(&e).blocks[0]);
                let at = Pos2::new(block.left() + x, block.top() + y);
                let on_button =
                    [Some(layout(&e).copy_hit(0, touch)), layout(&e).run_hit(0, touch)].into_iter().flatten().any(|r| on_screen(&e, r).contains(at));
                if !on_button {
                    rig.click(&mut e, at);
                    assert_eq!(e.caret().0, 2, "touch {touch}, at {x}, {y}");
                }
            }
        }
    }
}

#[test]
fn a_block_that_an_outside_edit_just_put_under_the_pointer_runs_nothing() {
    let (mut rig, mut e) = settled(TWO, 800.0, 1.0);
    let other = run_of(&e, 1);
    rig.frame(&mut e, vec![Event::PointerMoved(other)]);
    // The first block goes: the second's Run is where the first's was.
    e.set_text(&TWO.replace("```sh\necho one\n```\n", ""));
    rig.frame(&mut e, vec![]);
    let now = run_of(&e, 0);
    rig.click(&mut e, now);
    assert!(rig.ran.is_empty(), "moved up: {:?}", rig.ran);
    still(&mut rig, &mut e);
    rig.click(&mut e, now);
    assert_eq!(rig.ran, ["echo two"], "once still it runs");
}

#[test]
fn a_block_that_just_moved_for_any_reason_runs_nothing() {
    type Change = fn(&mut Rig, &mut Editor);
    let changes: [(&str, Change); 5] = [
        ("an edit from outside, the press in the same frame", |_, e| e.set_text(&format!("new\n\n{TWO}"))),
        ("an edit above, painted", |rig, e| {
            e.set_text(&format!("new\n\n{TWO}"));
            rig.frame(e, vec![]);
        }),
        ("a zoom", |rig, e| {
            rig.zoom = 1.5;
            rig.frame(e, vec![]);
        }),
        ("a resize", |rig, e| {
            rig.width = 500.0;
            rig.frame(e, vec![]);
        }),
        ("the pane coming back into view", |rig, e| {
            let _ = rig.ctx.run(Default::default(), |_| {});
            let _ = rig.ctx.run(Default::default(), |_| {});
            rig.frame(e, vec![]);
        }),
    ];
    for (name, change) in changes {
        let (mut rig, mut e) = settled(TWO, 800.0, 1.0);
        change(&mut rig, &mut e);
        let at = next_run(&rig, &e);
        rig.frame(&mut e, vec![Event::PointerMoved(at), press(true, at)]);
        rig.frame(&mut e, vec![press(false, at)]);
        assert!(rig.ran.is_empty(), "{name}: {:?}", rig.ran);
        still(&mut rig, &mut e);
        let at = run_of(&e, 0);
        rig.click(&mut e, at);
        assert_eq!(rig.ran, ["echo one"], "{name}: once still it runs");
    }
}

#[test]
fn a_press_after_typing_works_once_the_note_is_calm() {
    let (mut rig, mut e) = settled(TWO, 800.0, 1.0);
    e.set_caret(0, 5);
    e.insert_text("\nmore\n");
    still(&mut rig, &mut e);
    let at = run_of(&e, 0);
    rig.click(&mut e, at);
    assert_eq!(rig.ran, ["echo one"]);
}

#[test]
fn a_command_that_just_changed_where_it_is_or_a_fold_that_moved_it_runs_nothing() {
    // The same place, another command.
    let (mut rig, mut e) = settled(TWO, 800.0, 1.0);
    let at = run_of(&e, 0);
    e.set_text(&TWO.replace("echo one", "echo 111"));
    rig.frame(&mut e, vec![]);
    rig.click(&mut e, at);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);

    // A section above folds away.
    let (mut rig, mut e) = settled(&format!("# h\nbody\nbody\n# i\n{TWO}"), 800.0, 1.0);
    e.toggle_fold(0);
    rig.frame(&mut e, vec![]);
    let at = run_of(&e, 0);
    rig.click(&mut e, at);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
    still(&mut rig, &mut e);
    rig.click(&mut e, at);
    assert_eq!(rig.ran, ["echo one"]);
}
