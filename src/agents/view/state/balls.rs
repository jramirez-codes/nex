//! The balls running along the connectors: one for each message between a parent and its
//! child, down the line to the child or up it to the parent.
//!
//! Start at [`Balls::paint`]. A ball keeps no place of its own: each frame its way is worked
//! out again from where the rows are drawn, so it is always on the line as drawn.

use std::time::{Duration, Instant};

use egui::{Color32, Painter, Pos2, Rect, Vec2};

use crate::agents::model::{AgentKey, Event, Tone, Traffic};
use crate::agents::view::LaidOut;
use crate::agents::view::paint::{GREEN, ORANGE, PURPLE, RED};
use crate::agents::view::state::motion_state::Motion;
use crate::ui::icons::branch_path;
use crate::ui::motion::glide::ease_in_out;

/// An event older than this when first read gets no ball.
const STALE: Duration = Duration::from_secs(2);
/// How long an event waits for its agents to be listed and their line drawn (seconds).
const WAIT: f64 = 1.5;
/// The least time between the starts of two balls going the same way on a line (seconds).
const GAP: f64 = 0.12;
/// The most balls still to start, going the same way on a line.
const QUEUED: usize = 4;
/// A way this short or shorter takes [`FASTEST`], one [`LONG`] or longer [`SLOWEST`].
const SHORT: f32 = 60.0;
const LONG: f32 = 400.0;
const FASTEST: f64 = 0.5;
const SLOWEST: f64 = 1.1;
/// The part of its time a ball takes to fade in, and to fade out.
const RAMP: f32 = 0.1;
/// The trail: this many circles, at where the ball was over the last [`TRAIL_TIME`] seconds.
const TRAIL: usize = 8;
const TRAIL_TIME: f64 = 0.1;
/// The ball's radius, and in the narrow list.
const RADIUS: f32 = 3.0;
const NARROW_RADIUS: f32 = 3.75;

/// What the balls are painted with, this frame.
pub(in crate::agents::view) struct Scene<'a> {
    pub(in crate::agents::view) laid: &'a LaidOut,
    pub(in crate::agents::view) motion: &'a Motion,
    /// Clipped to the list.
    pub(in crate::agents::view) painter: &'a Painter,
    /// Where the list's content origin is on screen.
    pub(in crate::agents::view) origin: Vec2,
    /// The frame's time (seconds), and the instant events are aged against.
    pub(in crate::agents::view) now: f64,
    pub(in crate::agents::view) instant: Instant,
    pub(in crate::agents::view) accent: Color32,
    pub(in crate::agents::view) narrow: bool,
    pub(in crate::agents::view) animate: bool,
}

/// What an event is on the list as laid out.
enum Way {
    /// Its two ends are joined by a line: `child`'s, gone `up` when the child sent it.
    Line { team: AgentKey, parent: AgentKey, child: AgentKey, up: bool },
    /// It gets no ball: they aren't joined, or their card is closed.
    Drop,
    /// An end isn't listed yet, or the line isn't drawn yet.
    Wait,
}

/// A launched ball.
#[derive(Debug)]
struct Ball {
    from: AgentKey,
    to: AgentKey,
    tone: Tone,
    child: AgentKey,
    up: bool,
    /// When it sets off (frame time).
    start: f64,
    /// Fixed the first time its way is known.
    duration: Option<f64>,
}

/// An event waiting for its line.
#[derive(Debug)]
struct Waiting {
    from: AgentKey,
    to: AgentKey,
    tone: Tone,
    /// When it was first seen (frame time).
    seen: f64,
}

/// A ball as drawn this frame.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(in crate::agents::view) struct Painted {
    pub(in crate::agents::view) child: AgentKey,
    pub(in crate::agents::view) up: bool,
    /// Its centre on screen, and its trail's.
    pub(in crate::agents::view) head: Pos2,
    pub(in crate::agents::view) trail: Vec<Pos2>,
    pub(in crate::agents::view) opacity: f32,
    pub(in crate::agents::view) color: Color32,
}

/// The balls in flight.
#[derive(Debug, Default)]
pub(in crate::agents::view) struct Balls {
    /// The serial of the last event read.
    seen: u64,
    waiting: Vec<Waiting>,
    balls: Vec<Ball>,
    #[cfg(test)]
    pub(in crate::agents::view) painted: Vec<Painted>,
}

impl Balls {
    /// Whether a ball is launched and not landed (one still to start too).
    pub(in crate::agents::view) fn busy(&self) -> bool {
        !self.balls.is_empty()
    }

    /// Each launched ball's child, way and start.
    #[cfg(test)]
    pub(in crate::agents::view) fn flights(&self) -> Vec<(AgentKey, bool, f64)> {
        self.balls.iter().map(|b| (b.child, b.up, b.start)).collect()
    }

    /// Take in the new events, then draw each ball where it is now.
    pub(in crate::agents::view) fn paint(&mut self, s: &Scene, traffic: &Traffic) {
        #[cfg(test)]
        self.painted.clear();
        self.take_in(s, traffic);
        let mut balls = std::mem::take(&mut self.balls);
        balls.retain_mut(|ball| self.fly(s, ball));
        self.balls = balls;
    }

    /// Launch, keep waiting or forget what waits and what is new, oldest first.
    fn take_in(&mut self, s: &Scene, traffic: &Traffic) {
        let mut new: Vec<&Event> = traffic.events().rev().take_while(|e| e.serial > self.seen).collect();
        new.reverse();
        if let Some(last) = new.last() {
            self.seen = last.serial;
        }
        if !s.animate {
            self.waiting.clear();
            self.balls.clear();
            return;
        }
        let waited = std::mem::take(&mut self.waiting).into_iter().filter(|w| s.now - w.seen <= WAIT);
        let fresh = new.into_iter().filter(|e| s.instant.saturating_duration_since(e.at) <= STALE).map(|e| Waiting {
            from: e.from,
            to: e.to,
            tone: e.tone,
            seen: s.now,
        });
        for w in waited.chain(fresh).collect::<Vec<_>>() {
            match way(s, w.from, w.to) {
                Way::Line { child, up, .. } => self.launch(s.now, w, child, up),
                Way::Drop => {}
                Way::Wait => self.waiting.push(w),
            }
        }
    }

    /// A ball for `w`, after the ones already going its way on `child`'s line.
    fn launch(&mut self, now: f64, w: Waiting, child: AgentKey, up: bool) {
        let same = || self.balls.iter().filter(|b| b.child == child && b.up == up);
        if same().filter(|b| b.start > now).count() >= QUEUED {
            return;
        }
        let start = same().map(|b| b.start + GAP).fold(now, f64::max);
        self.balls.push(Ball { from: w.from, to: w.to, tone: w.tone, child, up, start, duration: None });
    }

    /// Draw `ball` where it is now. Whether it goes on: not once it has landed, nor when its
    /// line is gone.
    fn fly(&mut self, s: &Scene, ball: &mut Ball) -> bool {
        let Way::Line { team, parent, child, up } = way(s, ball.from, ball.to) else { return false };
        if (child, up) != (ball.child, ball.up) {
            return false;
        }
        let ppp = s.painter.pixels_per_point();
        let Some((mut path, opacity)) = path(s, team, parent, child, ppp) else { return false };
        if !path.is_empty() {
            ball.duration.get_or_insert_with(|| duration(length(&path)));
        }
        let duration = ball.duration.unwrap_or(FASTEST);
        if s.now >= ball.start + duration {
            return false;
        }
        if path.is_empty() || s.now < ball.start {
            return true;
        }
        if up {
            path.reverse();
        }
        let t = ((s.now - ball.start) / duration) as f32;
        let opacity = opacity * (t.min(1.0 - t) / RAMP).clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return true;
        }
        let color = match ball.tone {
            Tone::Plain => s.accent,
            Tone::Ask => ORANGE,
            Tone::Good => GREEN,
            Tone::Changes => PURPLE,
            Tone::Failed => RED,
        };
        let total = length(&path);
        let at = |time: f64| along(&path, total * ease_in_out(((time - ball.start) / duration) as f32));
        let radius = if s.narrow { NARROW_RADIUS } else { RADIUS };
        let head = at(s.now);
        let trail: Vec<Pos2> =
            (1..=TRAIL).map(|i| s.now - TRAIL_TIME * i as f64 / TRAIL as f64).take_while(|&time| time >= ball.start).map(at).collect();
        let circle = |centre: Pos2, r: f32, strength: f32| {
            s.painter.circle_filled(centre, r, color.gamma_multiply(opacity * strength));
        };
        for (size, strength) in [(2.5, 0.08), (1.9, 0.14), (1.4, 0.25)] {
            circle(head, radius * size, strength);
        }
        // The oldest first, so the newer are over them.
        for (i, &p) in trail.iter().enumerate().rev() {
            let left = 1.0 - (i + 1) as f32 / (TRAIL + 1) as f32;
            circle(p, radius * (0.35 + 0.55 * left), 0.6 * left);
        }
        circle(head, radius, 1.0);
        #[cfg(test)]
        self.painted.push(Painted { child, up, head, trail, opacity, color });
        true
    }
}

/// What a message from `from` to `to` is on the list now.
fn way(s: &Scene, from: AgentKey, to: AgentKey) -> Way {
    let rows = &s.laid.rows;
    let team = |i: usize| rows.teams[rows.rows[i].team].key;
    let open = |i: usize| s.laid.open.contains(&team(i));
    let (a, b) = match (rows.index.get(&from), rows.index.get(&to)) {
        (Some(&a), Some(&b)) => (a, b),
        (Some(&i), None) | (None, Some(&i)) => return if open(i) { Way::Wait } else { Way::Drop },
        (None, None) => return Way::Wait,
    };
    let hangs = |c: usize, p: usize| rows.rows[c].linked && rows.rows[c].parent == Some(p);
    let (child, parent, up) = if hangs(a, b) {
        (from, to, true)
    } else if hangs(b, a) {
        (to, from, false)
    } else {
        return Way::Drop;
    };
    let i = if up { a } else { b };
    if !open(i) {
        return Way::Drop;
    }
    let team = team(i);
    let drawn = s.motion.connectors.get(&team).is_some_and(|c| c.data.chains.iter().flatten().any(|p| p.is_elbow() && p.owner == child));
    if drawn { Way::Line { team, parent, child, up } } else { Way::Wait }
}

/// The way from `parent` down to `child` on screen where the rows are now, and how opaque the
/// child's row is. `None` when the line or a row of it isn't there; empty when the child's arm
/// isn't below where the line starts.
fn path(s: &Scene, team: AgentKey, parent: AgentKey, child: AgentKey, ppp: f32) -> Option<(Vec<Pos2>, f32)> {
    let pieces = || s.motion.connectors.get(&team).into_iter().flat_map(|c| c.data.chains.iter().flatten());
    let elbow = pieces().find(|p| p.is_elbow() && p.owner == child)?;
    // The line starts at the lowest piece of it in the parent's row: just below its avatar.
    let first = pieces()
        .filter(|p| p.owner == parent && (p.slot.left() - elbow.slot.left()).abs() < 0.01)
        .max_by(|a, b| a.slot.top().total_cmp(&b.slot.top()))?;
    let (c, p) = (s.motion.rows.get(&child)?, s.motion.rows.get(&parent)?);
    // Each piece goes with its row (see `connectors::place`).
    let slot: Rect = elbow.slot.translate(Vec2::new(0.0, c.y(s.now) - elbow.owner_top) + s.origin);
    let top = if first.is_elbow() { first.slot.center().y } else { first.slot.top() };
    let top = top + p.y(s.now) - first.owner_top + s.origin.y;
    // As `connectors::place` has it: an arm level with the line's start has no line to it,
    // though on the pixel grid it may sit just below.
    let way = if slot.center().y > top + 0.01 { branch_path(slot, top, ppp) } else { Vec::new() };
    Some((way, c.opacity(s.now)))
}

/// How long a ball takes over a way `length` points long.
fn duration(length: f32) -> f64 {
    let t = ((length - SHORT) / (LONG - SHORT)).clamp(0.0, 1.0);
    FASTEST + (SLOWEST - FASTEST) * f64::from(t)
}

fn length(path: &[Pos2]) -> f32 {
    path.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The point `distance` along `path` (which isn't empty).
fn along(path: &[Pos2], mut distance: f32) -> Pos2 {
    for w in path.windows(2) {
        let step = w[0].distance(w[1]);
        if distance <= step && step > 0.0 {
            return w[0] + (w[1] - w[0]) * (distance / step);
        }
        distance -= step;
    }
    path[path.len() - 1]
}
