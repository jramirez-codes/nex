//! Cards' whole names and titles, and the section headers and their icons.

use super::*;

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
