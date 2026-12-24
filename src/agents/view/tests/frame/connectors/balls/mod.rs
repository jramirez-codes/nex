//! The balls that run along the connectors, one for each message.

use std::time::{Duration, Instant};

use egui::epaint::{ClippedShape, ColorMode};

use super::*;
use crate::agents::model::{Tone, Traffic};
use crate::agents::view::paint::{GREEN, ORANGE, PURPLE, RED};
use crate::agents::view::state::balls::Painted;

mod siblings;

/// The time between two frames, unless a test says otherwise (seconds).
const STEP: f64 = 0.02;

/// A pane showing `agents` and the messages between them, a frame at a time.
struct Stage {
    ctx: egui::Context,
    pane: AgentsPane,
    agents: Agents,
    traffic: Traffic,
    time: f64,
    width: f32,
    /// How far off the painted line `watch` lets a ball be.
    off: f32,
}

/// What a frame painted, and how soon it asked for the next.
struct Shot {
    shapes: Vec<ClippedShape>,
    repaint_delay: Duration,
}

impl Stage {
    fn new(ctx: egui::Context, agents: Agents) -> Self {
        Self { ctx, pane: AgentsPane::new(), agents, traffic: Traffic::default(), time: 0.0, width: 800.0, off: 1.0 }
    }

    /// `agents` with the cards of `open` open, everything at rest.
    fn opened(agents: Agents, open: &[u64]) -> Self {
        let mut stage = Self::new(context(true), agents);
        for &k in open {
            stage.pane.toggle_team(key(k));
        }
        stage.run(1.5);
        stage
    }

    fn frame_after(&mut self, step: f64) -> Shot {
        self.time += step;
        let theme = Theme::from_config(&crate::config::Config::default());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 1400.0))),
            time: Some(self.time),
            ..Default::default()
        };
        let viewing = Viewing::default();
        let Self { ctx, pane, agents, traffic, .. } = self;
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                pane.paint(
                    ui,
                    ui.painter(),
                    rect,
                    PaintArgs {
                        pane: 1,
                        focused: true,
                        c: &theme,
                        agents,
                        traffic,
                        notes: &[],
                        viewing: &viewing,
                        project_notes: &crate::project_notes::Library::new(),
                        open_note: None,
                    },
                );
            });
        });
        Shot { repaint_delay: out.viewport_output[&egui::ViewportId::ROOT].repaint_delay, shapes: out.shapes }
    }

    fn frame(&mut self) -> Shot {
        self.frame_after(STEP)
    }

    fn run(&mut self, seconds: f64) {
        let end = self.time + seconds;
        while self.time < end {
            self.frame_after(0.05);
        }
    }

    fn send(&mut self, from: u64, to: u64, tone: Tone) {
        self.traffic.push(key(from), key(to), tone, Instant::now());
    }

    fn painted(&self) -> &[Painted] {
        &self.pane.view.balls.painted
    }

    /// Frames for `seconds`, each drawn ball checked to be on the line. The balls drawn.
    fn watch(&mut self, seconds: f64, what: &str) -> Vec<Painted> {
        let end = self.time + seconds;
        let mut all = Vec::new();
        while self.time < end {
            let shot = self.frame();
            assert_on_line(self.painted(), &shot.shapes, self.off, what);
            all.extend_from_slice(self.painted());
        }
        all
    }
}

/// The painted connector lines: the stems and the elbows' own points.
#[derive(Default)]
struct Lines {
    stems: Vec<Rect>,
    elbows: Vec<Vec<Pos2>>,
}

fn lines(shapes: &[ClippedShape]) -> Lines {
    fn walk(s: &egui::Shape, out: &mut Lines) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Path(p) if matches!(p.stroke.color, ColorMode::Solid(c) if is_ink(c)) => out.elbows.push(p.points.clone()),
            _ => {}
        }
    }
    let mut out = Lines { stems: ink(shapes).stems, ..Lines::default() };
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

impl Lines {
    /// Whether `p` is within `off` points of a stem or an elbow.
    fn has(&self, p: Pos2, off: f32) -> bool {
        let near = |a: Pos2, b: Pos2| {
            let t = ((p - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t) <= off
        };
        self.stems.iter().any(|r| r.distance_to_pos(p) <= off) || self.elbows.iter().any(|e| e.windows(2).any(|w| near(w[0], w[1])))
    }
}

fn assert_on_line(balls: &[Painted], shapes: &[ClippedShape], off: f32, what: &str) {
    let lines = lines(shapes);
    for ball in balls {
        for &p in std::iter::once(&ball.head).chain(&ball.trail) {
            assert!(lines.has(p, off), "{what}: {p:?} of the ball at {:?} (from {:?} to {:?}) is off the line", ball.head, ball.from, ball.to);
        }
    }
}

#[test]
fn a_ball_goes_down_to_the_child_and_up_to_the_parent() {
    for up in [false, true] {
        let mut stage = Stage::opened(team(), &[1]);
        let shot = stage.frame();
        let off = offset(&stage.pane, 1);
        let x = placed(&stage.pane, 1).avatar.center().x + off.x;
        let column = lines(&shot.shapes);
        let top = column.stems.iter().filter(|r| (r.center().x - x).abs() < 1.5).map(|r| r.top()).fold(f32::INFINITY, f32::min);
        let centre = placed(&stage.pane, 3).rect.center().y + off.y;
        let arm = column.elbows.iter().filter_map(|e| e.last()).find(|p| (p.y - centre).abs() < 1.0).copied().expect("a3's arm");
        let (from, to) = if up { (3, 1) } else { (1, 3) };
        stage.send(from, to, Tone::Plain);
        let balls = stage.watch(1.5, "one message");
        let heads: Vec<Pos2> = balls.iter().map(|b| b.head).collect();
        assert!(heads.len() > 10, "drawn over its flight: {}", heads.len());
        assert!(balls.iter().all(|b| b.from == key(from) && b.to == key(to)));
        let (mut first, mut last) = (heads[0], *heads.last().unwrap());
        if up {
            std::mem::swap(&mut first, &mut last);
        }
        assert!((first.x - x).abs() < 1.0 && (first.y - top).abs() < 12.0, "up {up}: near the parent: {first:?}, line from {top}");
        assert!(last.distance(arm) < 12.0, "up {up}: at the arm's end: {last:?}, {arm:?}");
        for w in heads.windows(2) {
            let (a, b) = if up { (w[1], w[0]) } else { (w[0], w[1]) };
            assert!(b.x >= a.x - 0.01 && b.y >= a.y - 0.01, "up {up}: only down and right (or back): {a:?} {b:?}");
        }
        assert!(!stage.pane.view.balls.busy(), "landed");
    }
}

#[test]
fn each_tone_has_its_color() {
    let mut stage = Stage::opened(team(), &[1]);
    let accent = Theme::from_config(&crate::config::Config::default()).accent;
    for (tone, color) in [(Tone::Plain, accent), (Tone::Ask, ORANGE), (Tone::Good, GREEN), (Tone::Changes, PURPLE), (Tone::Failed, RED)] {
        stage.send(1, 2, tone);
        stage.frame();
        let shot = stage.frame_after(0.2);
        let [ball] = stage.painted() else { panic!("{tone:?}: one ball: {:?}", stage.painted()) };
        assert_eq!(ball.color, color, "{tone:?}");
        let fill = color.gamma_multiply(ball.opacity);
        let drawn = meshes(&shot.shapes).iter().any(|m| m.vertices.iter().any(|v| v.pos == ball.head && v.color == fill));
        assert!(drawn, "{tone:?}: its head is painted");
        stage.run(1.5);
    }
}

#[test]
fn every_ball_is_on_the_painted_line() {
    let mut stage = Stage::opened(team(), &[1]);
    for k in [2, 3, 4] {
        for (from, to) in [(1, k), (k, 1)] {
            stage.send(from, to, Tone::Plain);
            assert!(!stage.watch(1.5, "a team").is_empty(), "{from} to {to}");
        }
    }
    for width in [800.0, 380.0] {
        let mut stage = Stage::opened(nested(), &[1]);
        stage.width = width;
        stage.run(0.5);
        for (from, to) in [(1, 4), (4, 1), (2, 3), (3, 2), (2, 5)] {
            stage.send(from, to, Tone::Ask);
            assert!(!stage.watch(1.5, "nested").is_empty(), "{from} to {to} at {width}");
        }
    }
    // Sent as the card starts to open, its rows still sliding out.
    let mut stage = Stage::opened(team(), &[]);
    stage.pane.toggle_team(key(1));
    for k in [2, 3, 4] {
        stage.send(1, k, Tone::Good);
        stage.send(k, 1, Tone::Good);
    }
    assert!(!stage.watch(1.5, "opening").is_empty());
}

#[test]
fn no_ball_where_no_line_joins_the_two() {
    let none = |stage: &mut Stage, what: &str| {
        assert!(stage.watch(2.0, what).is_empty(), "{what}");
        assert!(!stage.pane.view.balls.busy(), "{what}");
    };
    let mut stage = Stage::opened(Agents::new(chain(1, 3)), &[1]);
    stage.send(1, 3, Tone::Plain);
    stage.send(3, 1, Tone::Plain);
    none(&mut stage, "between an agent and its grandchild");

    let mut stage = Stage::opened(Agents::new(crowd()), &[5]);
    stage.send(6, 9, Tone::Plain);
    stage.send(9, 6, Tone::Plain);
    none(&mut stage, "between a run and its sibling, which it isn't linked like");
    stage.send(7, 9, Tone::Plain);
    none(&mut stage, "between cousins");

    let mut stage = Stage::opened(nested(), &[1]);
    stage.send(1, 2, Tone::Plain);
    stage.send(2, 1, Tone::Plain);
    none(&mut stage, "between the agent and the run it started");

    let mut stage = Stage::opened(team(), &[]);
    stage.send(1, 2, Tone::Plain);
    none(&mut stage, "in a closed card");
    stage.pane.toggle_team(key(1));
    none(&mut stage, "opening the card afterwards");

    let mut stage = Stage::new(context(false), team());
    stage.pane.toggle_team(key(1));
    stage.run(0.5);
    stage.send(1, 2, Tone::Plain);
    none(&mut stage, "with animations off");
    crate::ui::motion::glide::set_animations(&stage.ctx, true);
    none(&mut stage, "with animations back on");
}

#[test]
fn closing_a_card_ends_the_balls_in_it() {
    let mut stage = Stage::opened(team(), &[1]);
    stage.send(1, 4, Tone::Plain);
    assert!(!stage.watch(0.2, "before closing").is_empty());
    stage.pane.toggle_team(key(1));
    assert!(stage.watch(1.0, "closing").is_empty());
    assert!(!stage.pane.view.balls.busy());
    stage.pane.toggle_team(key(1));
    assert!(stage.watch(1.0, "open again").is_empty(), "nothing is replayed");
}

#[test]
fn an_old_event_draws_nothing() {
    let mut stage = Stage::opened(team(), &[1]);
    let at = Instant::now().checked_sub(Duration::from_secs(3)).expect("up for 3 s");
    stage.traffic.push(key(1), key(2), Tone::Plain, at);
    assert!(stage.watch(1.0, "old").is_empty());
}

#[test]
fn messages_at_once_on_a_line_queue_up() {
    let mut stage = Stage::opened(team(), &[1]);
    for _ in 0..6 {
        stage.send(1, 2, Tone::Plain);
    }
    stage.frame();
    let flights = stage.pane.view.balls.flights();
    assert_eq!(flights.len(), 5, "one started, four waiting: {flights:?}");
    assert!((flights[0].2 - stage.time).abs() < 1e-9);
    assert!(flights.windows(2).all(|w| (w[1].2 - w[0].2 - 0.12).abs() < 1e-9), "{flights:?}");
    for _ in 0..6 {
        stage.send(2, 1, Tone::Plain);
    }
    stage.frame();
    let flights = stage.pane.view.balls.flights();
    assert_eq!(flights.iter().filter(|f| (f.0, f.1) == (key(2), key(1))).count(), 5, "the way up has its own: {flights:?}");
    assert_eq!(flights.len(), 10);
}

#[test]
fn an_event_waits_a_while_for_its_child() {
    let before = || Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    for (after, runs) in [(1.0, true), (2.0, false)] {
        let mut stage = Stage::opened(before(), &[1]);
        stage.send(1, 4, Tone::Plain);
        assert!(stage.watch(after, "waiting").is_empty());
        stage.agents = team();
        assert_eq!(!stage.watch(1.5, "joined").is_empty(), runs, "joining {after} s later");
    }
}

#[test]
fn frames_are_asked_for_only_while_a_ball_flies() {
    let mut stage = Stage::opened(team(), &[1]);
    assert!(stage.frame().repaint_delay > Duration::ZERO, "at rest");
    stage.send(1, 2, Tone::Plain);
    stage.frame();
    while stage.pane.view.balls.busy() {
        assert_eq!(stage.frame().repaint_delay, Duration::ZERO, "in flight");
    }
    stage.frame();
    stage.frame();
    assert!(stage.frame().repaint_delay > Duration::ZERO, "landed");
    // Its child isn't listed: it only waits.
    stage.send(1, 7, Tone::Plain);
    for _ in 0..5 {
        assert!(stage.frame().repaint_delay > Duration::ZERO, "waiting");
    }
}

fn meshes(shapes: &[ClippedShape]) -> Vec<std::sync::Arc<egui::Mesh>> {
    let of = |s: &ClippedShape| if let egui::Shape::Mesh(m) = &s.shape { Some(m.clone()) } else { None };
    shapes.iter().filter_map(of).collect()
}

/// How many triangles of `m` have `p` in them, at least `inside` points from their edges (less
/// than none: up to that far outside).
fn covering(m: &egui::Mesh, p: Pos2, inside: f32) -> usize {
    let at = |i: u32| m.vertices[i as usize].pos;
    let side = |a: Pos2, b: Pos2, p: Pos2| (b - a).rot90().dot(p - a) / a.distance(b);
    let holds = |t: &&[u32]| {
        let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
        // One with no area covers nothing.
        let height = side(a, b, c);
        if !height.is_finite() || height.abs() < 1e-3 {
            return false;
        }
        [(a, b), (b, c), (c, a)].iter().all(|&(a, b)| side(a, b, p) * height.signum() >= inside)
    };
    m.indices.chunks(3).filter(holds).count()
}

/// At its fastest on the longest line, and round the elbow, a ball's tail is one unbroken
/// shape: every point down its middle is in it, and no part of it is over another.
#[test]
fn a_tail_has_no_gaps_and_no_overlaps() {
    assert_tails_are_whole([(1, 25), (25, 1)]);
}

/// Balls between each of `pairs`, in a team of one with two dozen helpers: each tail is one
/// unbroken shape, long enough to matter and seen going round an elbow.
fn assert_tails_are_whole(pairs: [(u64, u64); 2]) {
    let many = (2..26).map(|k| helper(k, "build", None, k));
    for width in [800.0, 380.0] {
        let mut stage = Stage::opened(Agents::new(std::iter::once(agent(1, None)).chain(many.clone()).collect()), &[1]);
        stage.width = width;
        stage.run(0.5);
        let (mut longest, mut round) = (0, 0);
        for (from, to) in pairs {
            stage.send(from, to, Tone::Plain);
            stage.frame();
            while stage.pane.view.balls.busy() {
                let shot = stage.frame_after(1.0 / 60.0);
                let [ball] = stage.painted() else { continue };
                // The glow has no point of the shape's own color but its middle.
                let fill = ball.color.gamma_multiply(ball.opacity);
                let meshes = meshes(&shot.shapes);
                let body = meshes.iter().find(|m| m.vertices.iter().filter(|v| v.color == fill).count() > 2).expect("the ball");
                longest = longest.max(ball.trail.len());
                let xs = || ball.trail.iter().map(|p| p.x);
                round += usize::from(xs().fold(f32::MIN, f32::max) - xs().fold(f32::MAX, f32::min) > 3.0 && ball.trail.len() > 10);
                for &p in ball.trail.iter().take(ball.trail.len() - 1) {
                    assert!(covering(body, p, -0.01) > 0, "{from} to {to} at {width}: {p:?} of {:?}", ball.head);
                }
                let r = body.calc_bounds();
                for i in 0..400 {
                    let p = Pos2::new(r.left() + r.width() * (i % 20) as f32 / 20.0 + 0.011, r.top() + r.height() * (i / 20) as f32 / 20.0 + 0.007);
                    assert!(covering(body, p, 0.01) <= 1, "{from} to {to} at {width}: {p:?} is in two pieces");
                }
            }
        }
        assert!(longest > 150, "fast enough to matter: {longest}");
        assert!(round > 2, "and round the elbow: {round}");
    }
}

/// A ball's time is by how far it has to go, also to a child that has only just appeared, or
/// one in a card that is only opening.
#[test]
fn a_ball_to_a_new_row_takes_as_long_as_the_next_one() {
    let flight = |stage: &mut Stage| {
        stage.send(1, 14, Tone::Plain);
        stage.frame();
        let start = stage.time;
        while stage.pane.view.balls.busy() {
            stage.frame();
        }
        stage.time - start
    };
    let list = |last: u64| Agents::new(std::iter::once(agent(1, None)).chain((2..=last).map(|k| helper(k, "build", None, k))).collect());
    let mut stage = Stage::opened(list(13), &[1]);
    stage.agents = list(14);
    let new = flight(&mut stage);
    let next = flight(&mut stage);
    assert!(new > 1.0 && (new - next).abs() < 0.05, "to the new row {new}, then {next}");
    let mut stage = Stage::opened(list(14), &[]);
    stage.pane.toggle_team(key(1));
    let opening = flight(&mut stage);
    assert!((opening - next).abs() < 0.05, "as its card opens {opening}, at rest {next}");
}

/// Rows nested deeper than the levels go share one line, which a card just opening has only
/// some of.
#[test]
fn balls_between_deeply_nested_agents_stay_on_the_line_as_the_card_opens() {
    for width in [800.0, 380.0] {
        let mut stage = Stage::opened(Agents::new(chain(1, 9)), &[]);
        stage.width = width;
        stage.run(0.5);
        stage.pane.toggle_team(key(1));
        for k in 1..9 {
            stage.send(k, k + 1, Tone::Plain);
            stage.send(k + 1, k, Tone::Plain);
        }
        let drawn = stage.watch(1.5, "a chain").len();
        assert!(drawn > 300, "at {width}: {drawn}");
    }
}

/// `n` agents from `first`, each started by the one before it.
fn chain(first: u64, n: u64) -> Vec<Agent> {
    let link = |k: u64| {
        let mut a = agent(k, (k > first).then(|| k - 1));
        a.session = Some(format!("step-{k}"));
        a
    };
    (first..first + n).map(link).collect()
}

/// A small seeded generator (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// The lines of [`crowd`], as parent and child, the first few of them; the rest are its chain's.
const JOINED: [(u64, u64); 6] = [(1, 2), (1, 3), (1, 4), (5, 9), (6, 7), (6, 8)];
/// Its chain, nested deeper than the levels go at any width: the first agent, and how many.
const CHAIN: (u64, u64) = (20, 9);

/// An agent with three helpers; one with a helper and a run it started, the run with two
/// stages; one alone; and a chain, each started by the one before.
fn crowd() -> Vec<Agent> {
    let child = |pane: u64, parent: u64, session: &str| {
        let mut a = agent(pane, Some(parent));
        a.session = Some(session.into());
        a
    };
    let mut run = pipeline(6, Status::Idle);
    run.team.parent = Some(key(5));
    let mut all = vec![
        agent(1, None),
        helper(2, "build", None, 2),
        helper(3, "test", None, 3),
        helper(4, "lint", None, 4),
        agent(5, None),
        run,
        child(7, 6, "build"),
        child(8, 6, "test"),
        child(9, 5, "demo-helper"),
        agent(10, None),
    ];
    all.extend(chain(CHAIN.0, CHAIN.1));
    all
}

/// Whatever moves the rows while messages go both ways, every ball drawn is on its line.
#[test]
fn balls_stay_on_the_line_however_the_rows_move() {
    let ctx = context(true);
    let mut time = 0.0;
    let mut drawn = 0;
    for seed in 0..40 {
        let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ (seed + 1));
        let mut list = crowd();
        let mut stage = Stage::new(ctx.clone(), Agents::new(list.clone()));
        stage.time = time;
        stage.width = if seed % 3 == 0 { 380.0 } else { 800.0 };
        stage.pane.toggle_team(key(1));
        stage.pane.toggle_team(key(5));
        stage.pane.toggle_team(key(CHAIN.0));
        stage.run(1.0);
        for frame in 0..60 {
            if random.below(20) == 0 {
                stage.pane.toggle_team(key([1, 5, CHAIN.0][random.below(3) as usize]));
            }
            if random.below(6) == 0 {
                let a = &mut list[random.below(19) as usize];
                if random.below(2) == 0 {
                    a.status = [Status::Idle, Status::Working, Status::NeedsYou, Status::Done][random.below(4) as usize];
                } else {
                    a.team.started = random.below(20);
                }
                stage.agents = Agents::new(list.clone());
            }
            if random.below(3) == 0 {
                let n = random.below(14);
                let (parent, child) = JOINED.get(n as usize).copied().unwrap_or((CHAIN.0 + n - 6, CHAIN.0 + n - 5));
                let (from, to) = if random.below(2) == 0 { (parent, child) } else { (child, parent) };
                stage.send(from, to, Tone::Plain);
            }
            let shot = stage.frame_after(0.02 + random.below(60) as f64 / 1000.0);
            assert_on_line(stage.painted(), &shot.shapes, stage.off, &format!("seed {seed} frame {frame}"));
            drawn += stage.painted().len();
        }
        time = stage.time;
    }
    assert!(drawn > 1500, "plenty of balls: {drawn}");
}
