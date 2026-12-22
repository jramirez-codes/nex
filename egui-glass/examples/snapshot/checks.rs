//! `--check`: the cross-frame reuse of glass, checked on real GL.

use crate::Result;
use crate::image::Image;
use crate::scenes::{FROZEN, SCENES, blink_scene, glide_scene, pair_scene};
use crate::session::{DEVICES, Device, Session, render};

/// Collects the lines of `--check`.
#[derive(Default)]
struct Report {
    failed: usize,
}

impl Report {
    fn check(&mut self, device: &Device, name: &str, result: Result<String>) {
        match result {
            Ok(note) if note.is_empty() => println!("ok {} {name}", device.name),
            Ok(note) => println!("ok {} {name}: {note}", device.name),
            Err(why) => {
                self.failed += 1;
                println!("FAIL {} {name}: {why}", device.name);
            }
        }
    }
}

fn ensure(ok: bool, why: impl FnOnce() -> String) -> Result<()> {
    if ok { Ok(()) } else { Err(why().into()) }
}

fn same_pixels(what: &str, a: &Image, b: &Image) -> Result<()> {
    ensure(a.rgba == b.rgba, || {
        let differing = a.rgba.iter().zip(&b.rgba).filter(|(x, y)| x != y).count();
        format!("{what}: {differing} bytes differ")
    })
}

/// Glass turned off builds no GL programs; turned on again, it does.
fn check_lazy(device: &Device) -> Result<String> {
    let draw = SCENES[0].draw;
    let mut session = Session::new(device)?;
    egui_glass::set_enabled(&session.ctx, false);
    session.pass(|p, r| draw(p, r, FROZEN));
    for _ in 0..3 {
        session.paint(|p, r| draw(p, r, FROZEN))?;
    }
    let built_while_off = session.stats().built;
    egui_glass::set_enabled(&session.ctx, true);
    session.paint(|p, r| draw(p, r, FROZEN))?;
    let built_when_on = session.stats().built;
    ensure(!built_while_off, || "built == true after painting with glass off".into())?;
    ensure(built_when_on, || "built == false after painting with glass on".into())?;
    Ok(String::new())
}

/// Repainting unchanged glass captures nothing and draws the same pixels.
fn check_still(device: &Device) -> Result<String> {
    let draw = SCENES[0].draw;
    let mut session = Session::new(device)?;
    session.pass(|p, r| draw(p, r, FROZEN));
    let mut third = None;
    let mut problems = Vec::new();
    for i in 1..=6 {
        let before = session.stats();
        session.paint(|p, r| draw(p, r, FROZEN))?;
        let after = session.stats();
        if i == 3 {
            third = Some(session.read()?);
        }
        if i >= 4 {
            if after.captures != before.captures {
                problems.push(format!("paint {i} captured {} times", after.captures - before.captures));
            }
            if after.reuses == before.reuses {
                problems.push(format!("paint {i} reused nothing"));
            }
        }
    }
    let sixth = session.read()?;
    let third = third.expect("paint 3 ran");
    same_pixels("image 6 vs image 3", &sixth, &third)?;
    same_pixels("image 3 vs a fresh render", &third, &render(device, draw, FROZEN)?)?;
    ensure(problems.is_empty(), || problems.join("; "))?;
    Ok(String::new())
}

/// Bytes that differ between two images, and the largest difference.
fn difference(a: &Image, b: &Image) -> (usize, u8) {
    a.rgba.iter().zip(&b.rgba).filter(|(x, y)| x != y).fold((0, 0), |(count, max), (x, y)| (count + 1, max.max(x.abs_diff(*y))))
}

/// The `blink` scene: the cursor under the toast's glass comes and goes. A paint with another t
/// captures, one with the same t doesn't, and every image is what a fresh render draws.
fn check_blink(device: &Device) -> Result<String> {
    let scene = blink_scene;
    let mut session = Session::new(device)?;
    session.pass(|p, r| scene(p, r, 0.0));
    // Twice, so that the toast's glass is admitted to the cache.
    session.paint(|p, r| scene(p, r, 0.0))?;
    session.paint(|p, r| scene(p, r, 0.0))?;
    let mut previous = 0.0;
    let mut problems = Vec::new();
    for (i, t) in [0.0, 1.0, 1.0, 0.0, 0.0, 1.0].into_iter().enumerate() {
        let before = session.stats();
        session.paint(|p, r| scene(p, r, t))?;
        let captured = session.stats().captures - before.captures;
        let image = session.read()?;
        same_pixels(&format!("paint {} (t = {t}) vs a fresh render", i + 1), &image, &render(device, scene, t)?)?;
        if t != previous && captured == 0 {
            problems.push(format!("paint {} (t {previous} -> {t}) did not capture", i + 1));
        }
        if t == previous && captured != 0 {
            problems.push(format!("paint {} (t = {t} again) captured {captured} times", i + 1));
        }
        previous = t;
    }
    ensure(problems.is_empty(), || problems.join("; "))?;
    Ok(String::new())
}

/// The glide's times: 0.30 to 0.70 in steps of 0.05.
fn glide_times() -> Vec<f32> {
    (0..=8).map(|i| 0.30 + 0.05 * i as f32).collect()
}

/// How far a channel of glass drawn from the grown scratch chain may be from a fresh render's:
/// a grown texture samples at `uv * used / size`, whose bilinear weights round differently. Main
/// draws moving glass the same way; seen up to 2 on desktop GL 3.3 here.
const SCRATCH_TOLERANCE: u8 = 2;

/// A glide: moving glass captures into the scratch chain, whose textures only grow, so it may
/// differ from a fresh render by up to [`SCRATCH_TOLERANCE`] per channel. Once it holds still, the glass is admitted to the
/// cache and must draw exactly what a fresh render draws, with no captures.
fn check_glide(device: &Device) -> Result<String> {
    let scene = glide_scene;
    let times = glide_times();
    let mut session = Session::new(device)?;
    session.pass(|p, r| scene(p, r, times[0]));
    session.paint(|p, r| scene(p, r, times[0]))?;
    let mut problems = Vec::new();
    let (mut differing, mut largest) = (0, 0);
    let last = *times.last().expect("times");
    // The moving paints, then three held ones.
    let paints: Vec<f32> = times.iter().skip(1).copied().chain([last; 3]).collect();
    let moving = times.len() - 1;
    for (i, &t) in paints.iter().enumerate() {
        let before = session.stats();
        session.paint(|p, r| scene(p, r, t))?;
        let captured = session.stats().captures - before.captures;
        let image = session.read()?;
        let fresh = render(device, scene, t)?;
        let (count, max) = difference(&image, &fresh);
        let what = format!("paint {} (t = {t})", i + 1);
        if i <= moving {
            // Moving, or the first held paint (which may still capture).
            differing += count;
            largest = largest.max(max);
            ensure(max <= SCRATCH_TOLERANCE, || format!("{what}: {count} bytes differ by up to {max} from a fresh render"))?;
            if i < moving && captured == 0 {
                problems.push(format!("{what} did not capture"));
            }
        } else {
            ensure(count == 0, || format!("{what}: {count} bytes differ from a fresh render"))?;
            if captured != 0 {
                problems.push(format!("{what} (held) captured {captured} times"));
            }
        }
    }
    ensure(problems.is_empty(), || problems.join("; "))?;
    Ok(format!("moving paints: {differing} bytes differ, by at most {largest}"))
}

/// Moving glass captures every glass every frame and reuses nothing, like main.
fn check_moving(device: &Device) -> Result<String> {
    let times = glide_times();
    let mut session = Session::new(device)?;
    session.pass(|p, r| glide_scene(p, r, times[0]));
    session.paint(|p, r| glide_scene(p, r, times[0]))?;
    let mut problems = Vec::new();
    for &t in &times[1..] {
        let before = session.stats();
        session.paint(|p, r| glide_scene(p, r, t))?;
        let after = session.stats();
        if after.captures - before.captures != 2 {
            problems.push(format!("t = {t}: {} captures, not 2", after.captures - before.captures));
        }
        if after.reuses != before.reuses {
            problems.push(format!("t = {t}: reused glass while moving"));
        }
    }
    ensure(problems.is_empty(), || problems.join("; "))?;
    Ok(String::new())
}

/// Two glasses painted back to back (`pair_scene`), sliding and then held. Where captures are
/// shared (the phone) the pair makes one capture between them: sliding, the second glass draws
/// from the scratch chain the first captured into; held, from the first's cache entry. Elsewhere
/// each captures for itself. Sliding paints may differ from a fresh render by up to
/// [`SCRATCH_TOLERANCE`]; settled ones draw exactly its pixels, with no captures.
fn check_runs(device: &Device) -> Result<String> {
    /// The glasses of `pair_scene`.
    const PAIR: u64 = 2;
    let scene = pair_scene;
    let times = glide_times();
    let per_paint = if device.shares_captures() { 1 } else { PAIR };
    let mut session = Session::new(device)?;
    session.pass(|p, r| scene(p, r, times[0]));
    session.paint(|p, r| scene(p, r, times[0]))?;
    let mut problems = Vec::new();
    let last = *times.last().expect("times");
    // The sliding paints, then three held ones.
    let paints: Vec<f32> = times.iter().skip(1).copied().chain([last; 3]).collect();
    let sliding = times.len() - 1;
    for (i, &t) in paints.iter().enumerate() {
        let before = session.stats();
        session.paint(|p, r| scene(p, r, t))?;
        let after = session.stats();
        let (captured, reused) = (after.captures - before.captures, after.reuses - before.reuses);
        let (count, max) = difference(&session.read()?, &render(device, scene, t)?);
        let what = format!("paint {} (t = {t})", i + 1);
        if captured + reused != PAIR {
            problems.push(format!("{what}: {captured} captures and {reused} reuses for {PAIR} glasses"));
        }
        if i <= sliding {
            // Sliding, or the first held paint, which captures once more, into the cache.
            ensure(max <= SCRATCH_TOLERANCE, || format!("{what}: {count} bytes differ by up to {max} from a fresh render"))?;
            if captured != per_paint {
                problems.push(format!("{what}: {captured} captures, not {per_paint}"));
            }
        } else {
            ensure(count == 0, || format!("{what}: {count} bytes differ from a fresh render"))?;
            if captured != 0 {
                problems.push(format!("{what} (held) captured {captured} times"));
            }
        }
    }
    ensure(problems.is_empty(), || problems.join("; "))?;
    Ok(String::new())
}

pub(crate) fn check() -> Result<bool> {
    let mut report = Report::default();
    for device in &DEVICES {
        report.check(device, "lazy", check_lazy(device));
        report.check(device, "still", check_still(device));
        report.check(device, "blink", check_blink(device));
        report.check(device, "glide", check_glide(device));
        report.check(device, "moving", check_moving(device));
        report.check(device, "runs", check_runs(device));
    }
    Ok(report.failed == 0)
}
