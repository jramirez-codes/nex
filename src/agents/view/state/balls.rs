//! The balls running along the connectors: one for each message between a parent and its
//! child, down the line to the child or up it to the parent.
//!
//! Start at [`Balls::paint`]. A ball keeps no place of its own: each frame its way is worked
//! out again from where the rows are drawn, so it is always on the line as drawn. What it looks
//! like is in `comet`.

use std::time::{Duration, Instant};

use egui::{Color32, Painter, Pos2, Vec2};

use crate::agents::model::{AgentKey, Event, Tone, Traffic};
use crate::agents::motion::Item;
use crate::agents::view::LaidOut;
use crate::agents::view::paint::connectors::line_starts;
use crate::agents::view::paint::{GREEN, ORANGE, PURPLE, RED};
use crate::agents::view::state::comet::{self, Comet};
use crate::agents::view::state::motion_state::{Drawn, Motion};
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
/// The tail reaches back to where the ball was this long ago (seconds).
const TAIL_TIME: f64 = 0.1;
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
    /// Its two ends are joined by a line.
    Line(Line),
    /// It gets no ball: they aren't joined, or their card is closed.
    Drop,
    /// An end isn't listed yet, or the line isn't drawn yet.
    Wait,
}

/// A line between two agents, and which way along it.
#[derive(Clone, Copy)]
struct Line {
    team: AgentKey,
    parent: AgentKey,
    child: AgentKey,
    /// The child sent it.
    up: bool,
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
    /// How long it takes: by how long the way is once the rows are where they are headed (a new
    /// row's starts out a few points long).
    duration: f64,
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
    /// Its centre on screen, and points down the middle of its tail, a point apart.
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
                Way::Line(line) => self.launch(s, w, line),
                Way::Drop => {}
                Way::Wait => self.waiting.push(w),
            }
        }
    }

    /// A ball for `w`, after the ones already going its way on its line.
    fn launch(&mut self, s: &Scene, w: Waiting, line: Line) {
        let Line { child, up, .. } = line;
        let same = || self.balls.iter().filter(|b| b.child == child && b.up == up);
        if same().filter(|b| b.start > s.now).count() >= QUEUED {
            return;
        }
        let start = same().map(|b| b.start + GAP).fold(s.now, f64::max);
        let duration = path(s, &line, Item::target_y).map_or(FASTEST, |p| duration(comet::length(&p)));
        self.balls.push(Ball { from: w.from, to: w.to, tone: w.tone, child, up, start, duration });
    }

    /// Draw `ball` where it is now. Whether it goes on: not once it has landed, nor when its
    /// line is gone.
    fn fly(&mut self, s: &Scene, ball: &mut Ball) -> bool {
        let Way::Line(line) = way(s, ball.from, ball.to) else { return false };
        if (line.child, line.up) != (ball.child, ball.up) || s.now >= ball.start + ball.duration {
            return false;
        }
        let Some(mut path) = path(s, &line, |row| row.y(s.now)) else { return false };
        if path.is_empty() || s.now < ball.start {
            return true;
        }
        if line.up {
            path.reverse();
        }
        let t = ((s.now - ball.start) / ball.duration) as f32;
        let row = s.motion.rows.get(&line.child).map_or(0.0, |r| r.opacity(s.now));
        let opacity = row * (t.min(1.0 - t) / RAMP).clamp(0.0, 1.0);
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
        let total = comet::length(&path);
        let gone = |time: f64| total * ease_in_out(((time - ball.start) / ball.duration).max(0.0) as f32);
        let comet = Comet {
            path: &path,
            head: gone(s.now),
            tail: gone(s.now - TAIL_TIME),
            radius: if s.narrow { NARROW_RADIUS } else { RADIUS },
            color: color.gamma_multiply(opacity),
        };
        comet.paint(s.painter);
        #[cfg(test)]
        self.painted.push(Painted {
            child: line.child,
            up: line.up,
            head: comet::along(&path, comet.head),
            trail: (0..=(comet.head - comet.tail) as usize).map(|i| comet::along(&path, comet.head - i as f32)).collect(),
            opacity,
            color,
        });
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
    if drawn { Way::Line(Line { team, parent, child, up }) } else { Way::Wait }
}

/// The way down `line` on screen, with each row's top at `y`. `None` when a row of it or the line
/// isn't there; empty when the child's arm isn't below where the line starts.
fn path(s: &Scene, line: &Line, y: impl Fn(&Item<AgentKey, Drawn>) -> f32) -> Option<Vec<Pos2>> {
    let connectors = &s.motion.connectors.get(&line.team)?.data;
    let y = |key: AgentKey| s.motion.rows.get(&key).map(&y);
    let starts = line_starts(connectors, y);
    let pieces = || connectors.chains.iter().zip(&starts).flat_map(|(chain, start)| chain.iter().map(move |p| (p, *start)));
    let (elbow, elbow_line) = pieces().find(|(p, _)| p.is_elbow() && p.owner == line.child)?;
    // The way starts at the lowest piece of the line in the parent's row: just below its avatar.
    let (first, first_line) = pieces()
        .filter(|(p, _)| p.owner == line.parent && (p.slot.left() - elbow.slot.left()).abs() < 0.01)
        .max_by(|(a, _), (b, _)| a.slot.top().total_cmp(&b.slot.top()))?;
    // Each piece goes with its row (see `connectors::place`).
    let slot = elbow.slot.translate(Vec2::new(0.0, y(line.child)? - elbow.owner_top));
    let top = if first.is_elbow() { first.slot.center().y } else { first.slot.top() };
    // Rows deeper than the levels go share one line down their column, from the first one's
    // parent: a parent whose own arm is above where that starts has none of it there.
    let top = (top + y(line.parent)? - first.owner_top).max(first_line?);
    // As `connectors::place` has it: an arm level with the line's start has no line to it,
    // though on the pixel grid it may sit just below.
    if slot.center().y <= top.max(elbow_line?) + 0.01 {
        return Some(Vec::new());
    }
    Some(branch_path(slot.translate(s.origin), top + s.origin.y, s.painter.pixels_per_point()))
}

/// How long a ball takes over a way `length` points long.
fn duration(length: f32) -> f64 {
    let t = ((length - SHORT) / (LONG - SHORT)).clamp(0.0, 1.0);
    FASTEST + (SLOWEST - FASTEST) * f64::from(t)
}
