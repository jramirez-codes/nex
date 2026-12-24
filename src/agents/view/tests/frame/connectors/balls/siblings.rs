//! Balls between two children of one agent: out the sender's arm, along the line and out the
//! receiver's.

use super::*;

/// How far off what is drawn a ball between siblings may be: the turn is up to 0.38 of the
/// elbow's radius off it.
const TURN: f32 = 2.05;

/// `agents` with the cards of `open` open, watched with room for the turn.
fn stage(agents: Agents, open: &[u64]) -> Stage {
    let mut stage = Stage::opened(agents, open);
    stage.off = TURN;
    stage
}

/// Agent `k`, started by `parent`.
fn under(parent: u64, k: u64) -> Agent {
    let mut a = agent(k, Some(parent));
    a.session = Some(format!("extra-{k}"));
    a
}

/// Where the painted arm of the row of `k` ends.
fn arm(stage: &Stage, shapes: &[ClippedShape], team: u64, k: u64) -> Pos2 {
    let centre = placed(&stage.pane, k).rect.center().y + offset(&stage.pane, team).y;
    lines(shapes).elbows.iter().filter_map(|e| e.last()).find(|p| (p.y - centre).abs() < 1.0).copied().expect("the row's arm")
}

#[test]
fn a_ball_goes_from_the_senders_arm_to_the_receivers() {
    for (from, to) in [(2, 4), (4, 2)] {
        let mut stage = stage(team(), &[1]);
        let shot = stage.frame();
        let (start, end) = (arm(&stage, &shot.shapes, 1, from), arm(&stage, &shot.shapes, 1, to));
        let x = placed(&stage.pane, 1).avatar.center().x + offset(&stage.pane, 1).x;
        stage.send(from, to, Tone::Plain);
        let balls = stage.watch(1.5, "one message");
        let heads: Vec<Pos2> = balls.iter().map(|b| b.head).collect();
        assert!(heads.len() > 10, "drawn over its flight: {}", heads.len());
        assert!(balls.iter().all(|b| b.from == key(from) && b.to == key(to)));
        let (first, last) = (heads[0], *heads.last().unwrap());
        assert!(first.distance(start) < 12.0, "{from} to {to}: leaves the sender's arm: {first:?}, {start:?}");
        assert!(last.distance(end) < 12.0, "{from} to {to}: reaches the receiver's: {last:?}, {end:?}");
        let sign = (end.y - start.y).signum();
        assert!(heads.windows(2).all(|w| (w[1].y - w[0].y) * sign >= -0.01), "{from} to {to}: one way: {heads:?}");
        assert!(heads.iter().any(|p| (p.x - x).abs() < 1.0), "{from} to {to}: along the line at {x}: {heads:?}");
        let (top, bottom) = (start.y.min(end.y), start.y.max(end.y));
        assert!(heads.iter().all(|p| p.y >= top - 1.0 && p.y <= bottom + 1.0), "{from} to {to}: between the arms: {heads:?}");
        assert!(!stage.pane.view.balls.busy(), "landed");
    }
}

#[test]
fn each_tone_has_its_color_between_siblings_too() {
    let mut stage = stage(team(), &[1]);
    let accent = Theme::from_config(&crate::config::Config::default()).accent;
    for (tone, color) in [(Tone::Plain, accent), (Tone::Ask, ORANGE), (Tone::Good, GREEN), (Tone::Changes, PURPLE), (Tone::Failed, RED)] {
        stage.send(2, 3, tone);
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
fn neighbours_stages_and_rows_past_the_level_cap_are_joined() {
    // Agent 7 has the chain's 8 under it, and one more: both past the cap.
    let mut deep = chain(1, 9);
    deep.push(under(7, 30));
    for width in [800.0, 380.0] {
        for (agents, pairs) in [(team(), [(2, 3), (3, 4)].as_slice()), (nested(), &[(3, 5)]), (Agents::new(deep.clone()), &[(8, 30)])] {
            let mut stage = stage(agents, &[1]);
            stage.width = width;
            stage.run(0.5);
            for &(a, b) in pairs {
                for (from, to) in [(a, b), (b, a)] {
                    stage.send(from, to, Tone::Ask);
                    let balls = stage.watch(1.5, &format!("{from} to {to} at {width}"));
                    assert!(balls.len() > 10, "{from} to {to} at {width}: {}", balls.len());
                    assert!(balls.iter().all(|b| b.from == key(from) && b.to == key(to)));
                }
            }
        }
    }
}

#[test]
fn closing_the_card_ends_them_and_animations_off_draws_none() {
    let mut stage = stage(team(), &[1]);
    stage.send(2, 4, Tone::Plain);
    assert!(!stage.watch(0.2, "before closing").is_empty());
    stage.pane.toggle_team(key(1));
    assert!(stage.watch(1.0, "closing").is_empty());
    assert!(!stage.pane.view.balls.busy());
    stage.pane.toggle_team(key(1));
    assert!(stage.watch(1.0, "open again").is_empty(), "nothing is replayed");

    let mut stage = Stage::new(context(false), team());
    stage.pane.toggle_team(key(1));
    stage.run(0.5);
    stage.send(2, 4, Tone::Plain);
    assert!(stage.watch(1.0, "animations off").is_empty());
    assert!(!stage.pane.view.balls.busy());
}

#[test]
fn siblings_queue_each_way_on_their_own() {
    let mut stage = stage(team(), &[1]);
    let mut queued = 0;
    for (from, to) in [(2, 3), (3, 2), (1, 3)] {
        for _ in 0..6 {
            stage.send(from, to, Tone::Plain);
        }
        stage.frame();
        let flights = stage.pane.view.balls.flights();
        assert_eq!(flights.len(), queued + 5, "{from} to {to}: {flights:?}");
        let starts: Vec<f64> = flights.iter().filter(|f| (f.0, f.1) == (key(from), key(to))).map(|f| f.2).collect();
        assert_eq!(starts.len(), 5, "{from} to {to}: {flights:?}");
        assert!((starts[0] - stage.time).abs() < 1e-9, "its own queue: {flights:?}");
        assert!(starts.windows(2).all(|w| (w[1] - w[0] - 0.12).abs() < 1e-9), "{flights:?}");
        queued += 5;
    }
}

#[test]
fn a_siblings_tail_has_no_gaps_and_no_overlaps() {
    assert_tails_are_whole([(2, 25), (25, 2)]);
}

/// Whatever moves the rows while messages go between siblings, parents and children, every ball
/// drawn is on a line, and they all land.
#[test]
fn balls_between_siblings_stay_on_the_line_however_the_rows_move() {
    // Another child for two of the chain's agents, the second past the level cap.
    let extra = [(CHAIN.0 + 1, 40), (CHAIN.0 + 7, 41)];
    // Siblings first, then parents and children.
    let mut pairs = vec![(2, 3), (3, 4), (2, 4), (7, 8), (CHAIN.0 + 2, 40), (CHAIN.0 + 8, 41)];
    let siblings = pairs.len();
    let keyed: Vec<(AgentKey, AgentKey)> = pairs.iter().flat_map(|&(a, b)| [(key(a), key(b)), (key(b), key(a))]).collect();
    pairs.extend(JOINED);
    pairs.extend((0..CHAIN.1 - 1).map(|n| (CHAIN.0 + n, CHAIN.0 + n + 1)));
    pairs.extend(extra);
    let ctx = context(true);
    let mut time = 0.0;
    let mut drawn = 0;
    for seed in 0..40 {
        let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ (seed + 1));
        let mut list = crowd();
        list.extend(extra.map(|(parent, k)| under(parent, k)));
        let mut stage = Stage::new(ctx.clone(), Agents::new(list.clone()));
        stage.time = time;
        stage.width = if seed % 3 == 0 { 380.0 } else { 800.0 };
        for team in [1, 5, CHAIN.0] {
            stage.pane.toggle_team(key(team));
        }
        stage.run(1.0);
        let mut check = |stage: &mut Stage, step: f64, what: String| {
            let shot = stage.frame_after(step);
            for ball in stage.painted() {
                let sibling = keyed.contains(&(ball.from, ball.to));
                assert_on_line(std::slice::from_ref(ball), &shot.shapes, if sibling { TURN } else { 1.0 }, &what);
                assert!((0.0..=1.0).contains(&ball.opacity), "{what}: {}", ball.opacity);
                drawn += usize::from(sibling);
            }
        };
        for frame in 0..60 {
            if random.below(20) == 0 {
                stage.pane.toggle_team(key([1, 5, CHAIN.0][random.below(3) as usize]));
            }
            if random.below(6) == 0 {
                let n = random.below(list.len() as u64) as usize;
                let a = &mut list[n];
                if random.below(2) == 0 {
                    a.status = [Status::Idle, Status::Working, Status::NeedsYou, Status::Done][random.below(4) as usize];
                } else {
                    a.team.started = random.below(20);
                }
                stage.agents = Agents::new(list.clone());
            }
            if random.below(3) == 0 {
                // Siblings more often than not.
                let n =
                    if random.below(3) < 2 { random.below(siblings as u64) } else { siblings as u64 + random.below((pairs.len() - siblings) as u64) };
                let (a, b) = pairs[n as usize];
                let (from, to) = if random.below(2) == 0 { (a, b) } else { (b, a) };
                stage.send(from, to, Tone::Plain);
            }
            check(&mut stage, 0.02 + random.below(60) as f64 / 1000.0, format!("seed {seed} frame {frame}"));
        }
        let quiet = stage.time;
        while stage.pane.view.balls.busy() {
            assert!(stage.time - quiet < 8.0, "seed {seed}: still flying: {:?}", stage.pane.view.balls.flights());
            check(&mut stage, 0.05, format!("seed {seed} landing"));
        }
        time = stage.time;
    }
    assert!(drawn > 1500, "plenty of sibling balls: {drawn}");
}
