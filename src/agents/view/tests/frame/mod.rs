//! Whole frames, and the helpers every file here shares (the context, settling, row positions,
//! the shapes drawn). This file holds the tests of keys, clicks, links, motion, caching and
//! layout; the rest are in a file each:
//!
//! - `glass`: the selection's glass, where it sits, glides, opens and fades.
//! - `teams`: teams, their members, and the helpers and runs drawn under an agent.
//! - `connectors`: the connectors moving with their rows as a team opens and closes.
//! - `notices`: host notices above the list, dismissing and swiping them.
//! - `scroll`: the wheel, the scrollbar and a card's border at the list's edge.

use super::*;
use crate::agents::{Request, Target};
use crate::ui::glide::set_animations;

mod connectors;
mod glass;
mod notices;
mod scroll;
mod teams;

/// An egui context with fonts and animations `on` or off.
pub(super) fn context(on: bool) -> egui::Context {
    let ctx = reveal_ctx();
    set_animations(&ctx, on);
    ctx
}

/// Frames until nothing moves any more (a second's worth).
pub(super) fn settle(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64) {
    for _ in 0..24 {
        frame(ctx, pane, agents, time, vec![]);
    }
}

/// The layout the pane last drew.
/// Where a member row `k`'s highlight and glass go (see `paint::member_rect`).
pub(super) fn member_glass(pane: &AgentsPane, k: u64) -> Rect {
    let l = laid(pane);
    let last = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(k)).is_some_and(|p| p.last);
    crate::agents::view::paint::member_rect(row_rect(pane, k), last)
}

pub(super) fn laid(pane: &AgentsPane) -> Arc<LaidOut> {
    Arc::clone(pane.view.laid.as_ref().expect("painted"))
}

/// Where the row of `k` is on screen (the body starts at the pane's top, and its content below
/// the notices).
pub(super) fn row_rect(pane: &AgentsPane, k: u64) -> Rect {
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key(k))).expect("a stop").1;
    r.translate(Vec2::new(0.0, pane.view.inset - pane.scroll.pos))
}

/// A point on the row of `k` clear of its chevron and links.
pub(super) fn on_row(pane: &AgentsPane, k: u64) -> Pos2 {
    row_rect(pane, k).left_top() + Vec2::new(120.0, 20.0)
}

/// Where the row of `k`'s chevron is.
pub(super) fn chevron(pane: &AgentsPane, k: u64) -> Pos2 {
    let l = laid(pane);
    let at = l.rows.find(key(k)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("shown");
    let r = row_rect(pane, k);
    Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
}

/// The keys of the rows in the order the pane's stops go.
pub(super) fn stops(pane: &AgentsPane) -> Vec<u64> {
    pane.targets.iter().map(|(Target::Row(k), _)| num(*k)).collect()
}

/// Where the row of `k` is drawn now, in content coordinates.
pub(super) fn drawn_y(pane: &AgentsPane, time: f64, k: u64) -> f32 {
    pane.view.motion.rows.get(&key(k)).expect("drawn").y(time)
}

pub(super) fn with_status(mut a: Agent, status: Status) -> Agent {
    a.status = status;
    a
}

/// [`frame_with`] in a window `width` wide, returning the shapes drawn.
pub(super) fn frame_wide(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, width: f32) -> Vec<egui::epaint::ClippedShape> {
    frame_wide_with(ctx, pane, agents, time, width, &[])
}

/// [`frame_wide`], with host `notes` above the cards.
pub(super) fn frame_wide_with(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    width: f32,
    notes: &[crate::ui::notice::Notice],
) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))), time: Some(*time), ..Default::default() };
    let viewing = Viewing::default();
    ctx.run(input, |ctx| {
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
                    notes,
                    viewing: &viewing,
                    project_notes: &crate::project_notes::Library::new(),
                    open_note: None,
                },
            );
        });
    })
    .shapes
}

#[test]
fn the_keys_go_through_pipelines_then_needs_you_working_done_and_idle() {
    let ctx = context(false);
    let agents = Agents::new(vec![
        with_status(agent(14, None), Status::Done),
        agent(13, None),
        with_status(agent(12, None), Status::Working),
        with_status(agent(11, None), Status::NeedsYou),
        pipeline(20, Status::Working),
    ]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    let mut seen = vec![num(pane.selected.unwrap())];
    for _ in 0..4 {
        assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
        seen.push(num(pane.selected.unwrap()));
    }
    assert_eq!(seen, [20, 11, 12, 14, 13], "Idle last");
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 13, "nothing after the last");
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20);
    assert!(pane.key(egui::Key::ArrowUp, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20, "nothing before the first");
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 13);
}

#[test]
fn enter_on_a_row_asks_to_focus_it() {
    let ctx = context(true);
    let agents = Agents::new((1..=3).map(|k| agent(k, None)).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(2));
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(2))]);
}

#[test]
fn clicking_a_row_jumps_and_clicking_its_chevron_toggles_without_jumping() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    let at = on_row(&pane, 9);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![Request::Focus(key(9))]);
    assert!(pane.view.jumped && pane.highlighted().is_none(), "the highlight is put away until a key moves it");
    pane.requests.clear();

    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.requests.is_empty(), "the chevron isn't the row");
    assert!(pane.expanded.contains(&key(1)));
    assert_eq!(pane.selected, Some(key(1)));
    assert_eq!(stops(&pane), [1, 2, 9]);
    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.expanded.is_empty() && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 9]);
}

#[test]
fn rows_glide_when_the_list_changes_and_snap_with_animations_off() {
    for animate in [true, false] {
        let ctx = context(animate);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        let list = Agents::new(vec![agent(1, None), agent(2, None)]);
        settle(&ctx, &mut pane, &list, &mut time);
        let was = drawn_y(&pane, time, 2);
        // 2 needs you now: it moves up into its own section, over 1.
        let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::NeedsYou)]);
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
        let to = pane.view.motion.rows.get(&key(2)).unwrap().target_y();
        assert!(to < was);
        if animate {
            frame(&ctx, &mut pane, &list, &mut time, vec![]);
            let mid = drawn_y(&pane, time, 2);
            assert!(mid < was && mid > to, "gliding: {to} < {mid} < {was}");
            assert!(pane.view.motion.busy(time));
            settle(&ctx, &mut pane, &list, &mut time);
        }
        assert_eq!(drawn_y(&pane, time, 2), to);
        assert!(!pane.view.motion.busy(time));
    }
}

#[test]
fn a_gone_row_fades_out_where_it_was_and_a_new_one_fades_in() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let at = drawn_y(&pane, time, 2);
    let list = Agents::new(vec![agent(1, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let it = pane.view.motion.rows.get(&key(2)).expect("still drawn");
    assert!(it.leaving && it.opacity(time) < 1.0 && it.opacity(time) > 0.0, "{}", it.opacity(time));
    assert_eq!(it.y(time), at, "where it was");
    assert_eq!(stops(&pane), [1], "and no stop");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none(), "gone once faded");

    let list = Agents::new(vec![agent(1, None), agent(3, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let fresh = pane.view.motion.rows.get(&key(3)).unwrap();
    assert!(fresh.opacity(time) < 1.0, "fading in");
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.rows.get(&key(3)).unwrap().opacity(time), 1.0);
}

#[test]
fn the_last_row_going_leaves_the_empty_state_once_it_has_faded() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &Agents::new(vec![agent(1, None)]), &mut time);
    let none = Agents::new(vec![]);
    frame(&ctx, &mut pane, &none, &mut time, vec![]);
    assert!(!pane.view.motion.rows.is_empty(), "fading");
    settle(&ctx, &mut pane, &none, &mut time);
    assert!(pane.view.motion.rows.is_empty());
}

#[test]
fn the_rows_arent_made_again_while_the_generation_is_the_same() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let rows = Arc::clone(pane.view.rows.as_ref().unwrap());
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
    // A new list, even of the same agents, is new rows.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame(&ctx, &mut pane, &again, &mut time, vec![]);
    assert!(!Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
}

#[test]
fn the_layout_is_kept_until_the_rows_the_width_or_an_open_team_change() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let first = laid(&pane);
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&first, &laid(&pane)), "nothing changed: the same layout");

    // A team opens: laid out again, with its rows.
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let open = laid(&pane);
    assert!(!Arc::ptr_eq(&first, &open));
    assert!(Arc::ptr_eq(&open.rows, &first.rows), "the rows themselves are kept");
    assert_eq!(stops(&pane), [1, 2, 3]);

    // A narrower pane: laid out again.
    frame_wide(&ctx, &mut pane, &list, &mut time, 400.0);
    let narrow = laid(&pane);
    assert!(!Arc::ptr_eq(&open, &narrow) && narrow.width == 400.0);
    assert!(narrow.layout.metrics.narrow);

    // A new list (even of the same agents): new rows, laid out again.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame_wide(&ctx, &mut pane, &again, &mut time, 400.0);
    let relisted = laid(&pane);
    assert!(!Arc::ptr_eq(&relisted.rows, &narrow.rows));
}

#[test]
fn narrow_and_wide_each_agent_is_a_card() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::Working)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for width in [400.0, 800.0] {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        assert_eq!(laid(&pane).layout.cards.len(), 2, "{width}");
        assert_eq!(stops(&pane), [2, 1]);
    }
}

/// Enough agents that their rows overflow [`frame`]'s window, and a pane that has drawn
/// them once.
pub(super) fn overflowing(ctx: &egui::Context, time: &mut f64) -> (Agents, AgentsPane) {
    let agents = Agents::new((1..40).map(|p| agent(p, None)).collect());
    let mut pane = AgentsPane::new();
    frame(ctx, &mut pane, &agents, time, vec![]);
    (agents, pane)
}

#[test]
fn keys_with_ctrl_or_alt_are_not_navigation() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (_, mut pane) = overflowing(&ctx, &mut time);
    let at = pane.selected;
    assert!(!pane.key(egui::Key::J, egui::Modifiers::CTRL));
    assert!(!pane.key(egui::Key::ArrowDown, egui::Modifiers::ALT));
    assert_eq!(pane.selected, at);
    assert!(pane.key(egui::Key::J, egui::Modifiers::SHIFT));
    let by_j = pane.selected;
    assert_ne!(by_j, at);
    pane.selected = at;
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(pane.selected, by_j, "Shift+J moves like ArrowDown");
}

/// The top of each section header's title as drawn, top to bottom (its glyph is level with
/// it, but each glyph's bounds differ).
pub(super) fn header_ink_tops(shapes: &[egui::epaint::ClippedShape], pane: &AgentsPane) -> Vec<f32> {
    let l = laid(pane);
    let texts = texts_at(shapes);
    l.layout
        .headers
        .iter()
        .map(|(section, _)| texts.iter().filter(|(t, _)| t == section.title()).map(|(_, r)| r.top()).fold(f32::INFINITY, f32::min))
        .collect()
}

/// With no notices, the first section header sits right under the pane's bar: its ink as far
/// below the body's top as a later header's is below the card above it (the gap between
/// sections), at every pane width and on a phone. Before, two 6 pt pads came on top of it.
#[test]
fn the_first_section_header_sits_a_section_gap_below_the_top() {
    let ctx = context(false);
    let list = Agents::new(vec![with_status(agent(1, None), Status::NeedsYou), agent(2, None), agent(3, None)]);
    for width in [200.0, 320.0, 390.0, 519.0, 600.0, 800.0, 1200.0] {
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let inks = header_ink_tops(&shapes, &pane);
        assert_eq!(inks.len(), 2, "{width}: two sections");
        // With no notices and at scroll 0, content coordinates are the screen's.
        assert_eq!((pane.view.inset, pane.scroll.pos), (0.0, 0.0));
        let l = laid(&pane);
        let above = l.layout.cards.iter().map(|(_, c)| c.bottom()).filter(|b| *b <= inks[1]).fold(f32::NEG_INFINITY, f32::max);
        let section_gap = inks[1] - above;
        assert!(section_gap > 4.0 && section_gap < 20.0, "{width}: a small gap between sections: {section_gap}");
        // The body's top is the pane's (the screen's) top here.
        let top_gap = inks[0];
        assert!(top_gap <= section_gap + 0.5 && top_gap >= section_gap - 1.0, "{width}: {top_gap} below the top, {section_gap} between sections");
    }
}

/// Every text a frame drew, whether it was cut short (with an ellipsis), and whether it's in
/// the bold font (a card's first line).
fn drawn_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, bool, bool)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, bool, bool)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let bold = t
                    .galley
                    .job
                    .sections
                    .first()
                    .is_some_and(|s| s.format.font_id.family == egui::FontFamily::Name(crate::ui::paint::UI_BOLD.into()));
                out.push((t.galley.text().to_string(), t.galley.elided, bold));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// An agent `status`, asleep or not, with a long name and no task, in a pane of the usual
/// width: its card shows its whole name on its first line, as one at work does, with no
/// ellipsis (it showed its folder there, its name only on the line under it).
fn shows_its_whole_name(status: Status, asleep: bool) {
    let name = "Rework the tracker so remote panes follow their transcripts";
    let mut a = Agent { name: name.into(), task: None, session: Some(name.into()), status, ..agent(1, None) };
    if asleep {
        a.source = Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane: None,
            asleep: true,
        };
    }
    let ctx = context(false);
    let list = Agents::new(vec![a]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    let texts = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(texts.iter().any(|(t, cut, bold)| t == name && !cut && *bold), "its name, whole, on its first line: {texts:?}");
    assert!(!texts.iter().any(|(_, cut, _)| *cut), "nothing cut short: {texts:?}");
    // Too narrow for it: cut short with an ellipsis, not faded out.
    frame_wide(&ctx, &mut pane, &list, &mut time, 300.0);
    let narrow = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, 300.0));
    assert!(narrow.iter().any(|(t, cut, bold)| t == name && *cut && *bold), "{narrow:?}");
}

#[test]
fn a_sleeping_agents_card_shows_its_whole_name() {
    shows_its_whole_name(Status::Idle, true);
}

#[test]
fn an_idle_agents_card_shows_its_whole_name() {
    shows_its_whole_name(Status::Idle, false);
}

/// The full-strength glass drawn in a frame: each rect filled with its flat fill (glass
/// where it can't draw, as here with no GPU).
pub(super) fn selection_fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r)
                if r.fill == crate::agents::view::paint::glass_fill(crate::ui::theme::ACCENT, crate::agents::view::paint::GLASS_FULL) =>
            {
                out.push(r.rect)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

pub(super) fn close(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
}

/// A sleeping agent's card says its whole title, as `nex-host ls` does (its name and its
/// role): on one line where it fits, run on into the next where it doesn't, never cut short
/// at a pane's usual widths.
#[test]
fn a_sleeping_agents_card_shows_its_whole_title() {
    let title = "Agents pane redesign (build)";
    let mut a = Agent { name: "Agents pane redesign".into(), task: None, session: Some("Agents pane redesign".into()), ..agent(1, None) };
    a.team.role = Some("build".into());
    a.source = Source::Remote {
        host: "devbox".into(),
        target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
        session: "s".into(),
        pane: None,
        asleep: true,
    };
    let ctx = context(false);
    let list = Agents::new(vec![a.clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for width in [760.0, 420.0] {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let texts = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, width));
        assert!(texts.iter().any(|(t, cut, bold)| t == title && !cut && *bold), "{width}: {texts:?}");
    }
    // Too long for its line: on two, whole. Where it needs about one and a half lines depends
    // on the system's sans, so it's measured: at every width where the title is clearly more
    // than one line's room and clearly less than two, it's drawn on two lines, nothing cut.
    let long = "Rework the tracker so remote panes follow their transcripts (build)";
    let mut b = Agent { name: long.trim_end_matches(" (build)").into(), ..a };
    b.session = Some(b.name.clone());
    let list = Agents::new(vec![b]);
    /// The title's galley: its rows, whether cut, its line's room and its font.
    fn find(s: &egui::Shape, long: &str, out: &mut Option<(usize, bool, f32, egui::FontId)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, long, out)),
            egui::Shape::Text(t) if t.galley.text() == long => {
                let font = t.galley.job.sections[0].format.font_id.clone();
                *out = Some((t.galley.rows.len(), t.galley.elided, t.galley.job.wrap.max_width, font));
            }
            _ => {}
        }
    }
    let mut checked = 0;
    for width in (300..=900).step_by(20).map(|w| w as f32) {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let mut got = None;
        shapes.iter().for_each(|s| find(&s.shape, long, &mut got));
        let (rows, cut, room, font) = got.unwrap_or_else(|| panic!("{width}: the title isn't drawn"));
        let one_line = ctx.fonts_mut(|f| f.layout_no_wrap(long.into(), font, Color32::WHITE)).size().x;
        if one_line > room * 1.15 && one_line < room * 1.7 {
            assert_eq!((rows, cut), (2, false), "{width}: two lines, nothing cut ({one_line} pt in {room} pt lines)");
            checked += 1;
        }
    }
    assert!(checked > 0, "no width needed one and a half lines");
}

/// Each card's rect as drawn: the rects stroked with a card's corners.
pub(super) fn card_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius == egui::CornerRadius::same(crate::agents::view::paint::CARD_RADIUS) => {
                out.push(r.rect)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// Each section header draws its glyph, in its status's color, left of its title and level
/// with it: Pipelines, Needs you, Working, Done, Idle.
#[test]
fn each_section_header_draws_its_icon() {
    use crate::agents::view::paint::section_glyph;
    use crate::agents::view::rows::Section;
    let ctx = context(false);
    let list = Agents::new(vec![
        pipeline(20, Status::Working),
        with_status(agent(11, None), Status::NeedsYou),
        with_status(agent(12, None), Status::Working),
        with_status(agent(13, None), Status::Done),
        agent(14, None),
    ]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let mut texts: Vec<(String, Color32, Rect, f32)> = Vec::new();
    fn walk(s: &egui::Shape, out: &mut Vec<(String, Color32, Rect, f32)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let size = t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size);
                out.push((t.galley.text().to_string(), t.fallback_color, t.visual_bounding_rect(), size))
            }
            _ => {}
        }
    }
    shapes.iter().for_each(|s| walk(&s.shape, &mut texts));
    for section in [
        Section::Pipelines,
        Section::Status(Status::NeedsYou),
        Section::Status(Status::Working),
        Section::Status(Status::Done),
        Section::Status(Status::Idle),
    ] {
        let (glyph, color) = section_glyph(section);
        let icon = texts.iter().find(|(t, ..)| *t == glyph.char().to_string()).unwrap_or_else(|| panic!("{section:?}: no icon"));
        assert_eq!(icon.1, color, "{section:?}: in its color");
        let title = texts.iter().find(|(t, ..)| t == section.title()).expect("its title");
        // As large as a card's name, its icon about as tall as its capitals.
        assert_eq!(title.3, crate::agents::view::layout::Metrics::WIDE.font1, "{section:?}: a card name's size");
        let side = icon.2.width().max(icon.2.height());
        assert!(side >= title.3 * 0.75 && side <= title.3 * 1.4, "{section:?}: icon {:?} for {} pt text", icon.2, title.3);
        assert!(
            icon.2.right() <= title.2.left() && (icon.2.center().y - title.2.center().y).abs() < 3.0,
            "{section:?}: left of its title, level with it: {:?} {:?}",
            icon.2,
            title.2
        );
    }
    let glyphs: Vec<char> = [
        Section::Pipelines,
        Section::Status(Status::NeedsYou),
        Section::Status(Status::Working),
        Section::Status(Status::Done),
        Section::Status(Status::Idle),
    ]
    .iter()
    .map(|s| section_glyph(*s).0.char())
    .collect();
    assert_eq!(glyphs.iter().collect::<HashSet<_>>().len(), 5, "each its own");
}

/// The texts drawn in `shapes`, with the rect each takes on screen (clipped to its clip).
fn texts_at(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect().intersect(clip);
                if r.is_positive() {
                    out.push((t.galley.text().to_string(), r))
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
    out
}

/// However narrow the pane, a card says its title, its task and its meta line, and a member's
/// row its name, task and meta line: each cut short with an ellipsis, none left out.
#[test]
fn every_line_shows_at_every_width_cut_short_not_dropped() {
    let mut lead = agent(1, None);
    lead.name = "Fix the flaky login test on the staging box".into();
    lead.task = Some("Fix the flaky login test on the staging box".into());
    lead.session = Some("login-fixer-with-a-long-name".into());
    lead.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let mut member = helper(2, "reviewer-of-the-login-fix", Some("reviewer"), 2);
    member.task = Some("Reviewing the login fix against the plan in PLAN.md".into());
    member.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let mut run = pipeline(3, Status::Working);
    run.name = "feature-pipeline-run".into();
    run.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 is on the login fix"));
    run.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let list = Agents::new(vec![lead, member, run]);
    for width in [240.0, 300.0, 420.0, 700.0] {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let texts = texts_at(&shapes);
        // Each row's title, task and meta line (its kind) are all drawn.
        for (n, wants) in [
            (1, ["login-fixer-with-a-long-name", "Fix the flaky login test on the staging box", "claude"]),
            (2, ["reviewer-of-the-login-fix", "Reviewing the login fix against the plan in PLAN.md", "claude"]),
            (3, ["feature-pipeline-run", "build-2 is on the login fix", "a-project-with-a-long-folder-name"]),
        ] {
            let r = row_rect(&pane, n).intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0)));
            let found: Vec<&String> = texts.iter().filter(|(_, tr)| r.contains(tr.center())).map(|(t, _)| t).collect();
            for want in wants {
                assert!(found.iter().any(|t| t.as_str() == want), "a{n} at {width}: {want:?} missing from {found:?}");
            }
            // None runs past the row's right edge.
            for (t, tr) in texts.iter().filter(|(_, tr)| r.contains(tr.center())) {
                assert!(tr.right() <= r.right() + 0.5, "a{n} at {width}: {t:?} runs out of its row: {tr:?} in {r:?}");
            }
        }
    }
}

/// The glass on the card at `key`: (its rect, strength) for its own glass and for the
/// gliding glass (drawn last), as last drawn.
pub(super) fn glasses_on(pane: &AgentsPane, k: AgentKey) -> Vec<(Rect, f32)> {
    pane.view.drawn_glass.iter().filter(|(g, _, _)| *g == k).map(|(_, r, s)| (*r, *s)).collect()
}

/// Whether `t` is an age label ([`elapsed`](crate::agents::model::elapsed): `now`, `5s`, `3m`,
/// …), which sits at the tile's centre, apart from a row's lines.
fn is_age(t: &str) -> bool {
    t == "now" || t.strip_suffix(['s', 'm', 'h', 'd']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Where each text line of row `n` is drawn (its centre's y, from the row's top), in order.
fn line_centres(shapes: &[egui::epaint::ClippedShape], pane: &AgentsPane, n: u64, width: f32) -> Vec<f32> {
    let r = row_rect(pane, n).intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0)));
    let mut ys: Vec<f32> = texts_at(shapes)
        .iter()
        // Not the age: it sits at the tile's centre, apart from the lines.
        .filter(|(t, tr)| r.contains(tr.center()) && tr.left() > r.left() + 40.0 && t.chars().count() > 2 && !is_age(t))
        .map(|(_, tr)| tr.center().y - r.top())
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
    ys
}

/// However narrow, a task-less card and a member's row are as tall as their padding and their
/// lines, which sit the same distance apart as on a wide pane, centred on the tile: no gap.
#[test]
fn a_narrow_card_and_member_row_are_as_tall_as_their_lines_with_no_gap() {
    use crate::agents::view::layout::Metrics;
    let mut lead = agent(1, None);
    // Names short enough for one line at 240 pt in any system sans (a longer one runs onto a
    // second line, as it should, and that card is three lines tall).
    lead.name = "Jobs".into();
    lead.cwd = Some(std::path::PathBuf::from("/home/u/code/jobs"));
    let mut member = helper(2, "part-1", None, 2);
    member.cwd = Some(std::path::PathBuf::from("/home/u/code/jobs"));
    let mut idle = agent(3, None);
    idle.name = "Dogs".into();
    let list = Agents::new(vec![lead, member, idle]);
    let mut gaps = Vec::new();
    for width in [240.0, 300.0, 700.0] {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let m = Metrics::for_width(width);
        let l = laid(&pane);
        let placed = |n: u64| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap();
        for (n, pad) in [(1, m.agent_pad), (3, m.agent_pad), (2, m.sub_pad)] {
            let p = placed(n);
            let ys = line_centres(&shapes, &pane, n, width);
            assert_eq!(ys.len(), 2, "a{n} at {width}: its title and meta: {ys:?}");
            assert_eq!(p.rect.height(), 2.0 * pad + 2.0 * m.pitch, "a{n} at {width}: padding and two lines");
            // Centred on the tile.
            let mid = (ys[0] + ys[1]) / 2.0;
            assert!((mid - (p.avatar.center().y - p.rect.top())).abs() < 2.5, "a{n} at {width}: lines {ys:?} centred on the tile");
            gaps.push((n, width, ys[1] - ys[0]));
        }
    }
    let wide: Vec<f32> = gaps.iter().filter(|g| g.1 == 700.0).map(|g| g.2).collect();
    for (n, width, gap) in &gaps {
        let at_700 = gaps.iter().find(|g| g.0 == *n && g.1 == 700.0).unwrap().2;
        assert!((gap - at_700).abs() < 2.0, "a{n} at {width}: title to meta {gap}, at 700 {at_700} ({wide:?})");
    }
}

/// At every pane width from 200 to 1200 pt, the list keeps one vertical rhythm: a card with
/// a task, a task-less card, a member's row and a pipeline's card each have their lines one
/// pitch apart, starting a padding from the top (and, but for the step bar, ending a padding
/// from the bottom): no empty slots, no lines on each other. Cards are a card gap apart and
/// rows don't overlap. Every text is inside its row and its clip, so nothing is cut off at
/// the list's top; only the room across changes, cut short with an ellipsis.
#[test]
fn every_width_keeps_one_vertical_rhythm() {
    use crate::agents::view::layout::{CARD_GAP, Metrics};
    let folder = std::path::PathBuf::from("/home/u/code/a-project-with-a-rather-long-folder-name");
    let mut busy = agent(1, None);
    busy.session = Some("builder".into());
    busy.task = Some("Fix the flaky login test that fails on the staging box at night".into());
    busy.cwd = Some(folder.clone());
    let mut member = helper(2, "part-1", None, 2);
    member.task = Some("Reviewing the login fix against the plan".into());
    member.cwd = Some(folder.clone());
    let mut idle = agent(3, None);
    // Long enough to run on into line 2 at the narrowest widths, whatever its age says.
    idle.name = "Dogsbodyish".into();
    idle.cwd = Some(folder.clone());
    let mut run = pipeline(4, Status::Working);
    run.name = "feature".into();
    run.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 is on the login fix and then the docs"));
    run.cwd = Some(folder);
    let list = Agents::new(vec![busy, member, idle, run]);
    let mut width = 200.0;
    while width <= 1200.0 {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let l = laid(&pane);
        let m: Metrics = l.layout.metrics;
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0));
        // Every text inside its clip: nothing cut off at the top (or anywhere).
        fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect, Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
                // Each of its rows' layout box (what a line is centred by), not its glyphs' ink:
                // a title run on into line 2 is one galley of two lines. Each row goes by the
                // whole text, so a row of one character (where the title happened to break)
                // isn't taken for a glyph.
                egui::Shape::Text(t) => {
                    for row in &t.galley.rows {
                        out.push((t.galley.text().to_string(), row.rect().translate(t.pos.to_vec2()), clip));
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut texts));
        for (t, r, clip) in &texts {
            if r.is_positive() && clip.intersects(*r) && screen.contains_rect(*r) {
                assert!(r.top() >= clip.top() - 0.5 && r.bottom() <= clip.bottom() + 0.5, "at {width}: {t:?} cut off by its clip: {r:?} in {clip:?}");
            }
        }
        // Cards a card gap apart (in a section), rows not on each other.
        for w in l.layout.cards.windows(2) {
            let gap = w[1].1.top() - w[0].1.bottom();
            assert!(gap >= CARD_GAP - 0.5, "at {width}: cards {gap} apart");
        }
        for w in l.layout.rows.windows(2) {
            assert!(w[1].rect.top() >= w[0].rect.bottom() - 0.5, "at {width}: rows overlap: {:?} {:?}", w[0].rect, w[1].rect);
        }
        for (n, pad, bottom) in [(1, m.agent_pad, true), (2, m.sub_pad, true), (3, m.agent_pad, true), (4, m.agent_pad, false)] {
            let p = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap();
            let r = row_rect(&pane, n);
            let text_left = p.avatar.right() - p.rect.left() + r.left();
            let mut ys: Vec<f32> = texts
                .iter()
                // Not the age: it sits at the tile's centre, apart from the lines.
                .filter(|(t, tr, _)| r.contains(tr.center()) && tr.left() >= text_left - 0.5 && t.chars().count() > 1 && !is_age(t))
                .map(|(_, tr, _)| tr.center().y - r.top())
                .collect();
            ys.sort_by(f32::total_cmp);
            ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
            assert!(ys.len() >= 2, "a{n} at {width}: its lines: {ys:?}");
            for w in ys.windows(2) {
                assert!((w[1] - w[0] - m.pitch).abs() < 1.0, "a{n} at {width}: lines {ys:?} not one pitch ({}) apart", m.pitch);
            }
            assert!((ys[0] - (pad + m.pitch / 2.0)).abs() < 1.0, "a{n} at {width}: first line at {} not a padding down", ys[0]);
            if bottom {
                let last = r.height() - ys[ys.len() - 1];
                assert!((last - (pad + m.pitch / 2.0)).abs() < 1.0, "a{n} at {width}: an empty slot under its lines ({ys:?} in {})", r.height());
            }
            // Inside its row, across.
            for (t, tr, _) in texts.iter().filter(|(_, tr, _)| r.contains(tr.center())) {
                assert!(tr.right() <= r.right() + 0.5, "a{n} at {width}: {t:?} runs out of its row");
            }
        }
        width += 20.0;
    }
}
