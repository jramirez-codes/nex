//! Tests of the tracker, its snapshots and the plugin, through whole frames.

use std::sync::{Arc, Mutex};

use egui::epaint::{ClippedShape, Mesh, PaintCallback, TessellationOptions};
use egui::{Color32, Context, CornerRadius, Pos2, Rect, Shape, Stroke, TextureId, vec2};

use crate::Material;
use crate::backdrop::{Plugin, Snapshot, Tracker};
use crate::restyle::{self, Call};

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
}

fn cs(shape: Shape) -> ClippedShape {
    ClippedShape { clip_rect: screen(), shape }
}

fn glass(rect: Rect) -> Shape {
    let mat = Material::REGULAR;
    let call = Call { rect, draw: crate::geometry::draw_rect(rect, &mat), radius: 8.0, mat, planned: None, serial: 0 };
    restyle::callback(call, None)
}

fn serial_of(shape: &Shape) -> u64 {
    let Shape::Callback(cb) = shape else { panic!("not a callback") };
    restyle::find(cb).expect("glass").0.serial
}

fn rect_at(x: f32, y: f32) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), vec2(100.0, 100.0))
}

fn fill(rect: Rect, color: Color32) -> Shape {
    Shape::rect_filled(rect, CornerRadius::ZERO, color)
}

fn area() -> Rect {
    rect_at(200.0, 200.0).expand(30.0)
}

/// Runs `frame1` then `frame2` (each: the shapes before the glass, the glass, the shapes
/// after) through one tracker and returns the snapshots of each frame's glass.
fn two(frame1: impl FnOnce(&mut Tracker) -> Vec<Shape>, frame2: impl FnOnce(&mut Tracker) -> Vec<Shape>) -> (Option<Snapshot>, Option<Snapshot>) {
    let mut t = Tracker::default();
    let run = |f: &mut dyn FnMut(&mut Tracker) -> Vec<Shape>, t: &mut Tracker| {
        let shapes = f(t);
        t.set_output(&shapes.iter().cloned().map(cs).collect::<Vec<_>>(), false);
        let serial = shapes.iter().rev().find_map(|s| matches!(s, Shape::Callback(cb) if restyle::find(cb).is_some()).then(|| serial_of(s))).unwrap();
        t.snapshot(serial, area())
    };
    let mut f1 = Some(frame1);
    let mut f2 = Some(frame2);
    let a = run(&mut |t| (f1.take().unwrap())(t), &mut t);
    let b = run(&mut |t| (f2.take().unwrap())(t), &mut t);
    (a, b)
}

fn standard(color: Color32) -> Vec<Shape> {
    vec![fill(rect_at(210.0, 210.0), color), Shape::circle_filled(Pos2::new(250.0, 250.0), 20.0, Color32::BLUE), glass(rect_at(200.0, 200.0))]
}

#[test]
fn unchanged_backdrop_snapshots_equal() {
    let (a, b) = two(|_| standard(Color32::RED), |_| standard(Color32::RED));
    let (a, b) = (a.expect("first"), b.expect("second"));
    assert_eq!(a, b);
}

#[test]
fn a_change_under_the_glass_is_seen() {
    let (a, b) = two(|_| standard(Color32::RED), |_| standard(Color32::GREEN));
    assert_ne!(a.unwrap(), b.unwrap());
}

#[test]
fn changes_elsewhere_are_ignored() {
    let with = |color| {
        let mut v = vec![fill(rect_at(600.0, 450.0), color)];
        v.extend(standard(Color32::RED));
        v
    };
    let (a, b) = two(|_| with(Color32::RED), |_| with(Color32::GREEN));
    assert_eq!(a.unwrap(), b.unwrap());
}

#[test]
fn shapes_after_the_glass_are_ignored() {
    let with = |color| {
        let mut v = standard(Color32::RED);
        v.push(fill(rect_at(210.0, 210.0), color));
        v
    };
    let (a, b) = two(|_| with(Color32::RED), |_| with(Color32::GREEN));
    assert_eq!(a.unwrap(), b.unwrap());
}

#[test]
fn clipped_away_shapes_are_ignored() {
    let frame = |color| {
        let far = Rect::from_min_size(Pos2::new(600.0, 400.0), vec2(50.0, 50.0));
        let mut t = Tracker::default();
        let g = glass(rect_at(200.0, 200.0));
        let shapes = vec![ClippedShape { clip_rect: far, shape: fill(rect_at(210.0, 210.0), color) }, cs(g.clone())];
        t.set_output(&shapes, false);
        t.snapshot(serial_of(&g), area()).unwrap()
    };
    assert_eq!(frame(Color32::RED), frame(Color32::GREEN));
}

#[test]
fn foreign_callbacks_and_user_textures_cant_be_vouched_for() {
    let foreign = |r: Rect| Shape::Callback(PaintCallback { rect: r, callback: Arc::new(()) });
    let snap = |under: Shape| {
        let mut t = Tracker::default();
        let g = glass(rect_at(200.0, 200.0));
        t.set_output(&[cs(under), cs(g.clone())], false);
        t.snapshot(serial_of(&g), area())
    };
    assert!(snap(foreign(rect_at(210.0, 210.0))).is_none(), "a foreign callback under the glass");
    assert!(snap(foreign(rect_at(600.0, 450.0))).is_some(), "a foreign callback outside the area");
    let mut mesh = Mesh::with_texture(TextureId::User(1));
    mesh.add_rect_with_uv(rect_at(210.0, 210.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    assert!(snap(Shape::mesh(mesh)).is_none(), "a user texture under the glass");
}

#[test]
fn epoch_bumps_make_snapshots_unequal() {
    let opts = TessellationOptions::default();
    let run = |between: &dyn Fn(&mut Tracker), textures_changed: bool| {
        let mut t = Tracker::default();
        t.note_pass(1.0, &opts);
        let shapes = standard(Color32::RED);
        let g = shapes[2].clone();
        t.set_output(&shapes.iter().cloned().map(cs).collect::<Vec<_>>(), false);
        let a = t.snapshot(serial_of(&g), area()).unwrap();
        between(&mut t);
        let shapes = standard(Color32::RED);
        let g = shapes[2].clone();
        t.set_output(&shapes.iter().cloned().map(cs).collect::<Vec<_>>(), textures_changed);
        (a, t.snapshot(serial_of(&g), area()).unwrap())
    };
    let (a, b) = run(&|_| {}, true);
    assert_ne!(a, b, "textures changed");
    let (a, b) = run(&|t| t.invalidate(), false);
    assert_ne!(a, b, "invalidate");
    let (a, b) = run(&|t| t.note_pass(2.0, &opts), false);
    assert_ne!(a, b, "ppp changed");
    let (a, b) = run(&|t| t.note_pass(1.0, &opts), false);
    assert_eq!(a, b, "same ppp and options");
}

#[test]
fn glass_behind_glass_counts_by_its_version() {
    let run = |v1: Option<u64>, v2: Option<u64>| {
        let mut t = Tracker::default();
        let mut snaps = Vec::new();
        for v in [v1, v2] {
            let (back, front) = (glass(rect_at(200.0, 200.0)), glass(rect_at(220.0, 220.0)));
            t.set_output(&[cs(back.clone()), cs(front.clone())], false);
            if let Some(v) = v {
                t.painted(serial_of(&back), v);
            }
            snaps.push(t.snapshot(serial_of(&front), area()).unwrap());
        }
        snaps[0] == snaps[1]
    };
    assert!(run(Some(7), Some(7)), "same version");
    assert!(!run(Some(7), Some(8)), "new version");
    assert!(run(None, None), "never painted: 0 both");
}

#[test]
fn glass_not_in_the_frame_has_no_snapshot() {
    let mut t = Tracker::default();
    let old = glass(rect_at(200.0, 200.0));
    t.set_output(&[cs(old.clone())], false);
    assert!(t.snapshot(serial_of(&old), area()).is_some());
    let new = glass(rect_at(200.0, 200.0));
    t.set_output(&[cs(new)], false);
    assert!(t.snapshot(serial_of(&old), area()).is_none(), "glass of an older frame");
    assert!(t.snapshot(u64::MAX, area()).is_none(), "unknown serial");
}

#[test]
fn same_galley_is_equal_without_walking_it() {
    let ctx = Context::default();
    let (mut one, mut other) = (None, None);
    let _ = ctx.run(Default::default(), |ctx| {
        ctx.fonts_mut(|f| {
            let font = egui::FontId::proportional(14.0);
            one = Some(f.layout_no_wrap("hello".into(), font.clone(), Color32::WHITE));
            other = Some(f.layout_no_wrap("goodbye".into(), font, Color32::WHITE));
        });
    });
    let (one, other) = (one.unwrap(), other.unwrap());
    let text =
        |galley: &Arc<egui::Galley>| vec![Shape::galley(Pos2::new(210.0, 210.0), galley.clone(), Color32::WHITE), glass(rect_at(200.0, 200.0))];
    let run = |a: &Arc<egui::Galley>, b: &Arc<egui::Galley>| {
        let (x, y) = two(|_| text(a), |_| text(b));
        x.unwrap() == y.unwrap()
    };
    assert!(run(&one, &one), "the same galley");
    assert!(!run(&one, &other), "different text");
}

#[test]
fn no_glass_keeps_nothing() {
    let mut t = Tracker::default();
    t.set_output(
        &[cs(fill(rect_at(0.0, 0.0), Color32::RED)), cs(Shape::LineSegment { points: [Pos2::ZERO, Pos2::new(5.0, 5.0)], stroke: Stroke::NONE })],
        false,
    );
    assert!(t.items.is_empty());
    assert!(t.glass.is_empty());
    t.painted(0, 1);
    t.set_output(&[], false);
    assert_eq!(t.frame(), 1, "a painted frame still counts");
}

#[test]
fn plugin_reads_outputs_only_while_glass_is_on() {
    let ctx = Context::default();
    let t = Plugin::tracker(&ctx);
    assert!(Arc::ptr_eq(&t, &Plugin::tracker(&ctx)), "one tracker per context");
    let pass = || {
        ctx.run(Default::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            restyle::testing::paint(&p, rect_at(200.0, 200.0), 8.0, &Material::REGULAR);
        })
    };
    let out = pass();
    let serial = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Callback(cb) => restyle::find(cb).map(|(c, _)| c.serial),
            _ => None,
        })
        .expect("a glass in the output");
    assert!(t.lock().unwrap().snapshot(serial, area()).is_some());
    t.lock().unwrap().painted(serial, 1);
    pass();
    assert_eq!(t.lock().unwrap().frame(), 1, "the first output is read");
    t.lock().unwrap().painted(serial, 1);
    crate::set_enabled(&ctx, false);
    pass();
    assert_eq!(t.lock().unwrap().frame(), 1, "glass off: output not read");
}

#[test]
fn a_discarded_pass_does_not_count_a_frame() {
    let mut t = Tracker::default();
    let g = glass(rect_at(200.0, 200.0));
    t.set_output(&[cs(g.clone())], false);
    t.painted(serial_of(&g), 1);
    t.set_output(&[cs(g)], false);
    assert_eq!(t.frame(), 1, "one painted frame");
    t.set_output(&[], false);
    assert_eq!(t.frame(), 1, "nothing painted since: not a frame");
}

fn scene_snapshot(ctx: &Context, t: &Mutex<Tracker>) -> Snapshot {
    let out = ctx.run(Default::default(), |ctx| {
        let p = ctx.layer_painter(egui::LayerId::background());
        p.add(fill(rect_at(210.0, 210.0), Color32::RED));
        restyle::testing::paint(&p, rect_at(200.0, 200.0), 8.0, &Material::REGULAR);
    });
    let serial = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Callback(cb) => restyle::find(cb).map(|(c, _)| c.serial),
            _ => None,
        })
        .expect("a glass in the output");
    t.lock().unwrap().snapshot(serial, area()).expect("snapshot")
}

#[test]
fn turning_glass_back_on_invalidates() {
    let ctx = Context::default();
    let t = Plugin::tracker(&ctx);
    let first = scene_snapshot(&ctx, &t);
    assert_eq!(first, scene_snapshot(&ctx, &t), "no off pass: equal");
    crate::set_enabled(&ctx, false);
    let _ = ctx.run(Default::default(), |_| {});
    crate::set_enabled(&ctx, true);
    assert_ne!(first, scene_snapshot(&ctx, &t), "an output went unread in between");
}

#[test]
fn underlined_text_area_covers_its_underline() {
    let ctx = Context::default();
    let mut galley = None;
    let _ = ctx.run(Default::default(), |ctx| {
        ctx.fonts_mut(|f| galley = Some(f.layout_no_wrap("hello".into(), egui::FontId::proportional(14.0), Color32::WHITE)));
    });
    let galley = galley.unwrap();
    let pos = Pos2::new(210.0, 210.0);
    let text_bottom = Shape::galley(pos, galley.clone(), Color32::WHITE).visual_bounding_rect().max.y;
    // Only the underline (4 wide, along the row's bottom) reaches this far down.
    let area = Rect::from_min_size(Pos2::new(215.0, text_bottom + 0.5), vec2(5.0, 0.5));
    let frame = |color| {
        let mut text = egui::epaint::TextShape::new(pos, galley.clone(), Color32::WHITE);
        text.underline = Stroke::new(4.0, color);
        let mut t = Tracker::default();
        let g = glass(rect_at(200.0, 300.0));
        t.set_output(&[cs(Shape::Text(text)), cs(g.clone())], false);
        t.snapshot(serial_of(&g), area).expect("snapshot")
    };
    assert_ne!(frame(Color32::RED), frame(Color32::GREEN), "the underline is under the glass's area");
}
