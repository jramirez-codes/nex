//! A property test: random notes, pointer, keys and changes, and after every frame the things
//! that must hold of the Run and Copy buttons.

use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Layout;

use super::{Button, CALM, button_at};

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
            out.push(
                rng.pick(&["ls", "make test", "make build", "echo \"open", "echo a long line that has to wrap in a narrow pane, and then some more"])
                    .to_owned(),
            );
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

/// The rows code blocks give their buttons: on screen, with the block's first code line.
fn own_rows(e: &Editor) -> Vec<(Rect, usize)> {
    let lay = layout(e);
    (0..lay.blocks.len())
        .filter(|&i| lay.has_buttons(i))
        .filter_map(|i| {
            let (block, code) = (lay.blocks[i], lay.block_code[i].start);
            let row = block.with_max_y(lay.lines[code - 1].top);
            (row.height() > 1.0).then(|| (row.translate(origin(e)), code))
        })
        .collect()
}

/// Every Run button on screen, with what it runs.
type Runs = Vec<(Rect, String)>;

fn runs(e: &Editor) -> Runs {
    let lay = layout(e);
    (0..lay.blocks.len())
        .filter(|&i| lay.has_buttons(i))
        .filter_map(|i| Some((lay.run_button(i)?.translate(origin(e)), lay.block_run[i].clone()?)))
        .collect()
}

/// What each frame painted, and when.
type Seen = Vec<(f64, Runs)>;

fn frame(rig: &mut Rig, e: &mut Editor, seen: &mut Seen, events: Vec<Event>) {
    rig.frame(e, events);
    note_seen(rig, e, seen);
}

/// Remember the Run buttons of the frame just drawn that nothing was on top of.
fn note_seen(rig: &Rig, e: &Editor, seen: &mut Seen) {
    let mut shown = runs(e);
    shown.retain(|(r, _)| rig.cover.is_none_or(|c| !c.intersects(r.shrink(2.0))));
    seen.push((rig.time, shown));
}

/// A finger taps a Run button with the edit menu's selection in sight: the tap closes it.
fn close_menu(rng: &mut Rng, rig: &mut Rig, e: &mut Editor, seen: &mut Seen, say: &str) -> bool {
    rig.touch = true;
    e.select_all();
    for _ in 0..80 {
        frame(rig, e, seen, vec![]);
    }
    let on_screen: Vec<Rect> = runs(e).into_iter().map(|(r, _)| r).filter(|r| pane(rig).contains_rect(*r)).collect();
    if e.selection_rect().is_none() || on_screen.is_empty() {
        return false;
    }
    let at = rng.pick(&on_screen).center();
    let (ran, copied) = (rig.ran.len(), rig.copied.len());
    for phase in [TouchPhase::Start, TouchPhase::End] {
        rig.touch(e, phase, at);
        note_seen(rig, e, seen);
    }
    assert_eq!((rig.ran.len(), rig.copied.len()), (ran, copied), "a tap that closes the menu. {say}");
    true
}

/// Whether every frame of the calm time before `at` painted this Run button where it is.
fn was_calm(seen: &Seen, at: f64, rect: Rect, run: &str) -> bool {
    let there = |r: &Runs| r.iter().any(|(q, t)| t == run && (q.min - rect.min).length() < 0.5 && (q.max - rect.max).length() < 0.5);
    let Some(from) = seen.iter().rposition(|(t, _)| *t <= at - CALM + 1e-6) else { return false };
    seen[from..].iter().all(|(_, r)| there(r))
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
    let rows = own_rows(e);
    if !rows.is_empty() && rng.below(5) == 0 {
        let (row, _) = rng.pick(&rows.iter().map(|(r, l)| (*r, *l)).collect::<Vec<_>>());
        return Pos2::new(row.left() + rng.below(row.width() as usize) as f32, row.top() + rng.below(row.height() as usize) as f32);
    }
    if !buttons.is_empty() && rng.below(4) > 0 {
        // Run as often as Copy, though fewer blocks have it.
        let runs: Vec<Rect> = runs(e).into_iter().map(|(r, _)| r).filter(|r| pane(rig).contains_rect(*r)).collect();
        let r = if !runs.is_empty() && rng.below(2) == 0 { rng.pick(&runs) } else { rng.pick(&buttons) };
        return r.center() + Vec2::new(rng.below(7) as f32 - 3.0, rng.below(7) as f32 - 3.0);
    }
    // (Not on the scrollbar, which scrolls after the frame is drawn.)
    Pos2::new(rng.below(rig.width as usize - 16) as f32, rng.below(600) as f32)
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

/// Shell blocks are all laid out alike, whether or not their code can be followed.
fn check_alike(e: &Editor, say: &str) {
    let lay = layout(e);
    let mut first = None;
    for i in (0..lay.blocks.len()).filter(|&i| lay.has_buttons(i)) {
        let line = lay.block_code[i].start;
        let Some(galley) = &lay.lines[line].galley else { continue };
        if e.lines[line - 1] != "```sh" || lay.lines[line].hidden {
            continue;
        }
        let shape = (lay.lines[line - 1].top > lay.blocks[i].top(), galley.job.wrap.max_width);
        assert_eq!(*first.get_or_insert(shape), shape, "block {i} is laid out by its code. {say}");
    }
}

/// A press on a button, as it was when it went down.
struct Down {
    on: (usize, Button),
    run: Option<String>,
    /// The note was scrolling then.
    moving: bool,
    /// The button had been there, with nothing on top, for the calm time.
    calm: bool,
    /// No press for something else came within it.
    free: bool,
}

/// Start the note scrolling: by a key's easing, a wheel, or a finger's fling.
fn scroll(rng: &mut Rng, rig: &mut Rig, e: &mut Editor, seen: &mut Seen, pointer: Pos2) {
    let up = rng.below(2) == 0;
    match rng.below(3) {
        0 => e.scroll.ease_to(if up { e.scroll.pos + 400.0 } else { e.scroll.pos - 400.0 }),
        1 => {
            let delta = Vec2::new(0.0, if up { -4.0 } else { 4.0 });
            let wheel = Event::MouseWheel { unit: MouseWheelUnit::Line, delta, modifiers: Modifiers::NONE };
            frame(rig, e, seen, vec![Event::PointerMoved(pointer), wheel]);
        }
        _ => {
            let (was, mut at) = (rig.touch, Pos2::new(rig.width / 2.0, if up { 500.0 } else { 100.0 }));
            rig.touch = true;
            rig.touch(e, TouchPhase::Start, at);
            note_seen(rig, e, seen);
            for _ in 0..4 {
                at.y += if up { -75.0 } else { 75.0 };
                rig.touch(e, TouchPhase::Move, at);
                note_seen(rig, e, seen);
            }
            rig.touch(e, TouchPhase::End, at);
            note_seen(rig, e, seen);
            rig.touch = was;
        }
    }
}

/// One seed; how many times Run and Copy did something.
fn run(seed: u64) -> (usize, usize) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut rig = Rig::new();
    let mut e = Editor::new(&note(&mut rng));
    let mut seen = Seen::new();
    frame(&mut rig, &mut e, &mut seen, vec![]);
    // `Some` while the primary button is down; inside, what it went down on.
    let mut down: Option<Option<Down>> = None;
    let mut pointer = Pos2::new(1.0, 1.0);
    // When the last press for something else was down, and whether it still is.
    let (mut other, mut other_down) = (f64::NEG_INFINITY, false);
    for step in 0..STEPS {
        let say = format!("seed {seed}, step {step}");
        // With the button down, half the time nothing changes before the release.
        let choice = if down.is_some() && rng.below(2) == 0 { rng.below(4) } else { rng.below(20) };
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
            // An edit from outside, above the blocks.
            14 => {
                let text = e.text();
                let text = if rng.below(2) == 0 { format!("new\n\n{text}") } else { text.replacen("start\n", "", 1) };
                e.set_text(&text);
            }
            // Typing in a block's code, which makes and breaks what can be followed.
            15 => {
                let code: Vec<usize> =
                    layout(&e).block_code.iter().filter(|c| !c.is_empty()).map(|c| c.start).filter(|&l| l < e.lines.len()).collect();
                if !code.is_empty() {
                    let line = rng.pick(&code);
                    e.set_caret(line, e.lines[line].len());
                    e.insert_text(rng.pick(&["\"", "'", "$(", " ", ")"]));
                }
            }
            // Something comes over the note, or goes.
            16 | 17 => {
                let at = spot(&mut rng, &rig, &e);
                let size = Vec2::new(20.0 + rng.below(100) as f32, 20.0 + rng.below(40) as f32);
                let at = at.clamp(Pos2::ZERO + size / 2.0, Pos2::new(rig.width, 600.0) - size / 2.0);
                rig.cover = if rig.cover.is_some() { None } else { Some(Rect::from_center_size(at, size)) };
            }
            18 if down.is_none() => {
                if close_menu(&mut rng, &mut rig, &mut e, &mut seen, &say) {
                    other = rig.time;
                }
            }
            _ => {}
        }
        // Lay out what changed, so that what is under the pointer is known.
        frame(&mut rig, &mut e, &mut seen, vec![]);
        check_drawn(&rig, &e, &say);
        check_alike(&e, &say);
        if choice == 12 && down.is_none() {
            // A double click: at most one run.
            pointer = spot(&mut rng, &rig, &e);
            let ran = rig.ran.len();
            let click = |pressed| Event::PointerButton { pos: pointer, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            for _ in 0..8 {
                frame(&mut rig, &mut e, &mut seen, vec![]);
            }
            for event in [Event::PointerMoved(pointer), click(true), click(false), click(true), click(false)] {
                frame(&mut rig, &mut e, &mut seen, vec![event]);
            }
            assert!(rig.ran.len() - ran <= 1, "a double click ran twice. {say}");
            check_drawn(&rig, &e, &say);
            continue;
        }
        if choice == 13 {
            scroll(&mut rng, &mut rig, &mut e, &mut seen, pointer);
        }
        // (A press soon after a change, or after scrolling, is one of the things tried.)
        let press = down.is_none() && (choice <= 4 || choice >= 13);
        let release = down.is_some() && choice <= 3;
        let mut landed = None;
        let mut row = None;
        if press {
            if choice <= 4 && rng.below(3) > 0 {
                for _ in 0..8 {
                    frame(&mut rig, &mut e, &mut seen, vec![]);
                }
            }
            pointer = spot(&mut rng, &rig, &e);
            let was = e.scroll.pos;
            frame(&mut rig, &mut e, &mut seen, vec![Event::PointerMoved(pointer)]);
            let moving = e.scroll.pos != was || (e.scroll.target - e.scroll.pos).abs() >= 0.5 || e.scroll.pan.flinging(&rig.ctx);
            // (The scroll may have taken the button from under the pointer picked before it.)
            if moving {
                pointer = spot(&mut rng, &rig, &e);
            }
            landed = under(&rig, &e, pointer).map(|on| {
                let run = layout(&e).block_run[on.0].clone();
                let calm =
                    run.as_ref().zip(layout(&e).run_button(on.0)).is_some_and(|(t, r)| was_calm(&seen, rig.time + 0.05, r.translate(origin(&e)), t));
                let free = rig.time + 0.05 - other >= CALM - 1e-6;
                Down { on, run, moving, calm, free }
            });
            // (The scrollbar has the pane's right edge.)
            if landed.is_none() && pane(&rig).shrink2(Vec2::new(16.0, 0.0)).contains(pointer) {
                row = own_rows(&e).into_iter().find(|(r, _)| r.shrink(0.5).contains(pointer)).map(|(_, line)| line);
            }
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
        if press && rig.cover.is_some_and(|c| c.contains(pointer)) {
            other_down = true;
        }
        if other_down {
            other = rig.time + 0.05;
            other_down = !release;
        }
        let row = row.filter(|_| rig.cover.is_none_or(|c| !c.contains(pointer)));
        let now = release.then(|| (under(&rig, &e, pointer), layout(&e).block_run.clone()));
        let (ran, copied, caret) = (rig.ran.len(), rig.copied.len(), e.caret());
        frame(&mut rig, &mut e, &mut seen, vec![event]);
        if let Some(line) = row {
            assert_eq!(e.caret().0, line, "a click in the buttons' row. {say}");
        }
        assert!(rig.ran.len() - ran + rig.copied.len() - copied <= 1, "{say}");
        if rig.ran.len() > ran {
            let (on, runs) = now.as_ref().expect("Run without a release");
            let was = down.as_ref().and_then(Option::as_ref).expect("Run without a press on a button");
            assert_eq!(was.on.1, Button::Run, "{say}");
            assert!(!was.moving, "Run from a press on a scrolling note. {say}");
            assert!(was.calm, "Run from a button that had just come there, or out from under. {say}");
            assert!(was.free, "Run just after a press for something else. {say}");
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
