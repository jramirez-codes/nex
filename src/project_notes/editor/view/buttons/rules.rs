//! A property test: random notes, pointer, keys and changes, and after every frame the things
//! that must hold of the Run and Copy buttons.

use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Layout;

use super::{Button, button_at};

const SEEDS: u64 = 60;
const STEPS: usize = 60;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// A note of a few blocks (shell, rust, unnamed, empty) with text between.
fn note(rng: &mut Rng) -> String {
    let mut out = vec!["start".to_owned()];
    // Sometimes long enough to scroll.
    let blocks = if rng.below(3) == 0 { 12 } else { 1 + rng.below(4) };
    for _ in 0..blocks {
        out.push(format!("```{}", rng.pick(&["sh", "sh", "rust", ""])));
        for _ in 0..rng.below(4) {
            out.push(rng.pick(&["ls", "make test", "echo a long line that has to wrap in a narrow pane, and then some more"]).to_owned());
        }
        out.push("```".to_owned());
        if rng.below(2) == 0 {
            out.push(rng.pick(&["text", "", "- item"]).to_owned());
        }
    }
    out.join("\n")
}

fn layout(e: &Editor) -> &Layout {
    &e.view.as_ref().expect("laid out").1
}

/// Where the column's origin is on screen.
fn origin(e: &Editor) -> Vec2 {
    Vec2::new(layout(e).left, -e.scroll.pos)
}

fn pane(rig: &Rig) -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(rig.width, 600.0))
}

/// The button a press at `at` would be on.
fn under(rig: &Rig, e: &Editor, at: Pos2) -> Option<(usize, Button)> {
    pane(rig).contains(at).then(|| button_at(layout(e), at - origin(e), rig.touch)).flatten()
}

/// Anywhere in the pane, often on a button.
fn spot(rng: &mut Rng, rig: &Rig, e: &Editor) -> Pos2 {
    let lay = layout(e);
    let buttons: Vec<Rect> = (0..lay.blocks.len())
        .filter(|&i| lay.has_buttons(i))
        .flat_map(|i| [Some(lay.copy_button(i)), lay.run_button(i)])
        .flatten()
        .map(|r| r.translate(origin(e)))
        .filter(|r| pane(rig).contains_rect(*r))
        .collect();
    if !buttons.is_empty() && rng.below(4) > 0 {
        let r = rng.pick(&buttons);
        return r.center() + Vec2::new(rng.below(7) as f32 - 3.0, rng.below(7) as f32 - 3.0);
    }
    Pos2::new(rng.below(rig.width as usize) as f32, rng.below(600) as f32)
}

/// What holds of the buttons as drawn.
fn check_drawn(rig: &Rig, e: &Editor, say: &str) {
    let lay = layout(e);
    // (Copy's pill reaches further left while it says "Copied".)
    let painted =
        |want: Rect| rig.rects.iter().any(|r| r.min.x < want.min.x + 0.5 && (r.min.y - want.min.y).abs() < 0.5 && (r.max - want.max).length() < 0.5);
    for i in 0..lay.blocks.len() {
        assert_eq!(lay.run_button(i).is_some(), lay.block_run[i].is_some(), "{say}");
        if !lay.has_buttons(i) {
            assert!(lay.block_code[i].is_empty(), "block {i} has code and no buttons. {say}");
            continue;
        }
        let (copy, run) = (lay.copy_button(i), lay.run_button(i));
        for r in [Some(copy), run].into_iter().flatten() {
            assert!(lay.blocks[i].contains_rect(r), "block {i}: a button outside it. {say}");
            assert!(!lay.covers_text(i, r), "block {i}: a button over text. {say}");
            let r = r.translate(origin(e));
            if pane(rig).contains_rect(r) {
                assert!(painted(r), "block {i}: {r} not painted. {say}");
            }
        }
        if let Some(run) = run {
            assert!(run.right() < copy.left(), "{say}");
            let (run, copy) = (lay.run_hit(i, rig.touch).expect("Run"), lay.copy_hit(i, rig.touch));
            assert!(run.right() <= copy.left() + 0.01, "{say}");
        }
    }
}

/// A press on a button, as it was when it went down.
struct Down {
    on: (usize, Button),
    run: Option<String>,
    /// The note was scrolling then.
    moving: bool,
}

/// Start the note scrolling: by a key's easing, a wheel, or a finger's fling.
fn scroll(rng: &mut Rng, rig: &mut Rig, e: &mut Editor, pointer: Pos2) {
    let up = rng.below(2) == 0;
    match rng.below(3) {
        0 => e.scroll.ease_to(if up { e.scroll.pos + 400.0 } else { e.scroll.pos - 400.0 }),
        1 => {
            let delta = Vec2::new(0.0, if up { -4.0 } else { 4.0 });
            let wheel = Event::MouseWheel { unit: MouseWheelUnit::Line, delta, modifiers: Modifiers::NONE };
            rig.frame(e, vec![Event::PointerMoved(pointer), wheel]);
        }
        _ => {
            let (was, mut at) = (rig.touch, Pos2::new(rig.width / 2.0, if up { 500.0 } else { 100.0 }));
            rig.touch = true;
            rig.touch(e, TouchPhase::Start, at);
            for _ in 0..4 {
                at.y += if up { -75.0 } else { 75.0 };
                rig.touch(e, TouchPhase::Move, at);
            }
            rig.touch(e, TouchPhase::End, at);
            rig.touch = was;
        }
    }
}

/// One seed; how many times Run and Copy did something.
fn run(seed: u64) -> (usize, usize) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut rig = Rig::new();
    let mut e = Editor::new(&note(&mut rng));
    rig.frame(&mut e, vec![]);
    // `Some` while the primary button is down; inside, what it went down on.
    let mut down: Option<Option<Down>> = None;
    let mut pointer = Pos2::new(1.0, 1.0);
    for step in 0..STEPS {
        let say = format!("seed {seed}, step {step}");
        let choice = rng.below(14);
        match choice {
            5 => {
                let key = rng.pick(&[Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Enter, Key::Backspace]);
                e.key(key, Modifiers::NONE);
            }
            6 => e.insert_text(rng.pick(&["a", " ", "`", "\n"])),
            7 => e.set_text(&note(&mut rng)),
            8 => rig.zoom = rng.pick(&[0.7, 1.0, 1.5, 2.0, 3.0]),
            9 => rig.width = rng.pick(&[200.0, 300.0, 360.0, 500.0, 800.0]),
            10 => rig.touch = !rig.touch,
            _ => {}
        }
        // Lay out what changed, so that what is under the pointer is known.
        rig.frame(&mut e, vec![]);
        check_drawn(&rig, &e, &say);
        if choice == 12 && down.is_none() {
            // A double click: at most one run.
            pointer = spot(&mut rng, &rig, &e);
            let ran = rig.ran.len();
            rig.click(&mut e, pointer);
            rig.click(&mut e, pointer);
            assert!(rig.ran.len() - ran <= 1, "a double click ran twice. {say}");
            check_drawn(&rig, &e, &say);
            continue;
        }
        if choice == 13 {
            scroll(&mut rng, &mut rig, &mut e, pointer);
        }
        let press = down.is_none() && (choice <= 4 || choice == 13);
        let release = down.is_some() && choice <= 3;
        let mut landed = None;
        if press {
            pointer = spot(&mut rng, &rig, &e);
            let was = e.scroll.pos;
            rig.frame(&mut e, vec![Event::PointerMoved(pointer)]);
            let moving = e.scroll.pos != was || (e.scroll.target - e.scroll.pos).abs() >= 0.5 || e.scroll.pan.flinging(&rig.ctx);
            // (The scroll may have taken the button from under the pointer picked before it.)
            if moving {
                pointer = spot(&mut rng, &rig, &e);
            }
            landed = under(&rig, &e, pointer).map(|on| Down { on, run: layout(&e).block_run[on.0].clone(), moving });
        } else if release && rng.below(4) == 0 {
            pointer = spot(&mut rng, &rig, &e);
        } else if choice == 4 || choice == 11 {
            // A drag, mostly a small one.
            pointer += if rng.below(3) == 0 { Vec2::new(0.0, -40.0) } else { Vec2::new(rng.below(5) as f32 - 2.0, 1.0) };
        }
        let event = if press || release {
            Event::PointerButton { pos: pointer, button: PointerButton::Primary, pressed: press, modifiers: Modifiers::NONE }
        } else {
            Event::PointerMoved(pointer)
        };
        let now = release.then(|| (under(&rig, &e, pointer), layout(&e).block_run.clone()));
        let (ran, copied, caret) = (rig.ran.len(), rig.copied.len(), e.caret());
        rig.frame(&mut e, vec![event]);
        assert!(rig.ran.len() - ran + rig.copied.len() - copied <= 1, "{say}");
        if rig.ran.len() > ran {
            let (on, runs) = now.as_ref().expect("Run without a release");
            let was = down.as_ref().and_then(Option::as_ref).expect("Run without a press on a button");
            assert_eq!(was.on.1, Button::Run, "{say}");
            assert!(!was.moving, "Run from a press on a scrolling note. {say}");
            assert_eq!(*on, Some(was.on), "{say}");
            assert_eq!(rig.ran.last(), was.run.as_ref(), "{say}");
            assert_eq!(rig.ran.last(), runs[was.on.0].as_ref(), "{say}");
        }
        if press {
            if landed.is_some() {
                assert_eq!(e.caret(), caret, "a press on a button moved the caret. {say}");
            }
            down = Some(landed);
        } else if release {
            down = None;
        }
        check_drawn(&rig, &e, &say);
    }
    (rig.ran.len(), rig.copied.len())
}

/// Every fourth seed, so the test binaries' runner can do the quarters side by side.
fn quarter(q: u64) {
    let (mut ran, mut copied) = (0, 0);
    for seed in (1..=SEEDS).filter(|s| s % 4 == q) {
        let (r, c) = run(seed);
        ran += r;
        copied += c;
    }
    assert!(ran > 5 && copied > 5, "too few clicks to prove anything: {ran} runs, {copied} copies");
}

#[test]
fn the_buttons_rules_hold_1() {
    quarter(0);
}

#[test]
fn the_buttons_rules_hold_2() {
    quarter(1);
}

#[test]
fn the_buttons_rules_hold_3() {
    quarter(2);
}

#[test]
fn the_buttons_rules_hold_4() {
    quarter(3);
}
