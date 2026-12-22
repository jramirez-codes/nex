//! `--bench`: times a repaint of each scene with unchanged glass.

use std::time::Instant;

use egui::{Painter, Rect};

use crate::Result;
use crate::scenes::{FROZEN, SCENES};
use crate::session::{DEVICES, Session};

/// Times a repaint of each scene with unchanged glass.
pub(crate) fn bench(frames: usize) -> Result<()> {
    println!("{:<14} {:<8} {:>10} {:>8} {:>15} {:>13}", "scene", "device", "median_ms", "p90_ms", "captures/frame", "reuses/frame");
    for scene in SCENES {
        for device in &DEVICES {
            let mut session = Session::new(device)?;
            let draw = |p: &Painter, r: Rect| (scene.draw)(p, r, FROZEN);
            session.pass(draw);
            for _ in 0..3 {
                session.paint(draw)?;
            }
            let before = session.stats();
            let mut millis = Vec::with_capacity(frames);
            for _ in 0..frames {
                let start = Instant::now();
                session.paint(draw)?;
                millis.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            let after = session.stats();
            millis.sort_by(f64::total_cmp);
            let at = |q: f64| millis.get(((millis.len() as f64 * q) as usize).min(millis.len().saturating_sub(1))).copied().unwrap_or(0.0);
            let per_frame = |a: u64, b: u64| (a - b) as f64 / frames.max(1) as f64;
            println!(
                "{:<14} {:<8} {:>10.3} {:>8.3} {:>15.2} {:>13.2}",
                scene.name,
                device.name,
                at(0.5),
                at(0.9),
                per_frame(after.captures, before.captures),
                per_frame(after.reuses, before.reuses)
            );
        }
    }
    Ok(())
}
