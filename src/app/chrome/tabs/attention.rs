//! What asks for the user ([`AttentionSources`]), and the pulsing dot that shows it.

use std::collections::HashSet;
use std::hash::Hash;
use std::time::Duration;

use egui::{Color32, Id, Pos2, Stroke};

use crate::agents::model::{AgentKey, Status};
use crate::app::App;
use crate::pane::PaneId;
use crate::ui::motion::glide;
use crate::ui::theme::Theme;

/// One thing asking for the user in a tab: a pane that rang (or sent a notification), or an
/// agent in one of its panes, in the state it asks in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum Asking {
    Bell(PaneId),
    /// A pane with an agent wanting the user (one of them may be working again, unlooked at).
    AgentPane(PaneId),
    Agent(AgentKey, Status),
}

/// What asks for the user's attention, and a generation that moves on each time something
/// asks that wasn't asking when last updated: an attention mark's pulse (see
/// [`attention_phase`]) starts over then, and only then, whether the count went up or one
/// source took another's place.
#[derive(Debug)]
pub(in crate::app) struct AttentionSources<K> {
    asking: HashSet<K>,
    generation: u64,
}

impl<K> Default for AttentionSources<K> {
    fn default() -> Self {
        Self { asking: HashSet::new(), generation: 0 }
    }
}

impl<K: Eq + Hash> AttentionSources<K> {
    /// Takes what asks now (`now`, gathered by the caller); returns the generation, moved on
    /// if any of it is new. Nothing asking costs no allocation.
    pub(in crate::app) fn update(&mut self, now: Vec<K>) -> u64 {
        if now.iter().any(|k| !self.asking.contains(k)) {
            self.generation += 1;
        }
        self.asking.clear();
        self.asking.extend(now);
        self.generation
    }

    /// Whether anything asks (the mark shows).
    pub(in crate::app) fn any(&self) -> bool {
        !self.asking.is_empty()
    }

    pub(in crate::app) fn generation(&self) -> u64 {
        self.generation
    }
}

impl App {
    /// What asks for the user in tab `i`: each pane that rang the bell or sent a notification
    /// the user hasn't seen, and each pane showing an agent that finished or started needing
    /// you since it was last looked at (agents over ssh rarely ring the local bell), with each
    /// of its agents that is done or needs you, in that state: a new agent, or one needing you
    /// again, is something new asking.
    fn tab_attention_sources(&self, i: usize) -> Vec<Asking> {
        let mut out = Vec::new();
        // Not the sticky pane, which every tab has.
        for id in self.tabs[i].root.iter().filter(|&id| !self.is_sticky(id)) {
            if self.panes.terminal(id).is_some_and(|t| t.attention) {
                out.push(Asking::Bell(id));
            }
            if self.agents.tracker.wants_you(id) {
                out.push(Asking::AgentPane(id));
                // An unseen agent that went back to work still lights the tab but asks for nothing.
                let wanting = self.agents.tracker.unseen_in(id).filter(|a| matches!(a.status, Status::NeedsYou | Status::Done));
                out.extend(wanting.map(|a| Asking::Agent(a.pane, a.status)));
            }
        }
        out
    }

    /// Brings every tab's attention sources up to date, drawn or not (a reorder ends the strip
    /// early), and forgets closed tabs'.
    pub(super) fn update_tab_attention(&mut self) {
        for i in 0..self.tabs.len() {
            let now = self.tab_attention_sources(i);
            let uid = self.tabs[i].uid;
            self.chrome.strip.tab_attention.entry(uid).or_default().update(now);
        }
        let tabs = &self.tabs;
        self.chrome.strip.tab_attention.retain(|uid, _| tabs.all().any(|t| t.uid == *uid));
    }

    /// Tab `uid`'s attention generation, while something in it asks for the user (its dot shows).
    pub(super) fn tab_attention(&self, uid: u64) -> Option<u64> {
        self.chrome.strip.tab_attention.get(&uid).filter(|a| a.any()).map(AttentionSources::generation)
    }
}

/// One pulse of the attention dot, in seconds.
pub(in crate::app) const ATTENTION_PULSE: f64 = 1.6;

/// How many pulses the attention dot and the Agents tab's badge give before they settle to a
/// still dot (the dot stays until the tab is looked at).
pub(in crate::app) const ATTENTION_CYCLES: f64 = 3.0;

/// How often a pulse is redrawn: ~30 fps is plenty for a slow pulse.
const PULSE_FRAME: Duration = Duration::from_millis(33);

/// The attention dot's radius when still.
const DOT_RADIUS: f32 = 4.0;
/// How far the pulse's ring travels out from the dot.
const RING_SPREAD: f32 = 5.0;
/// How much the dot's radius swells and shrinks over a pulse.
const DOT_SWELL: f32 = 0.6;

/// Where an attention mark is in its pulse (see [`attention_phase`]): when it started, and
/// the attention generation it is pulsing for.
#[derive(Clone, Copy)]
struct Pulse {
    start: Option<f64>,
    generation: u64,
}

/// Where attention mark `id` (a tab's dot, the Agents badge) is in its pulse, 0 to 1, or
/// `None` while it is still: `animate` off, the window not focused, or done pulsing. It
/// pulses [`ATTENTION_CYCLES`] times, counted from the first frame it shows in a focused
/// window, for each `generation` of its [`AttentionSources`]: something new asking for the
/// user starts it over, and nothing else does (not a pass it wasn't drawn in). Asks for the
/// next pulse frame only while it returns `Some`, so a still mark costs no frames.
pub(in crate::app::chrome) fn attention_phase(ctx: &egui::Context, id: Id, animate: bool, generation: u64) -> Option<f32> {
    let now = ctx.input(|i| i.time);
    let focused = ctx.input(|i| i.focused);
    let mut pulse = match ctx.data_mut(|d| d.get_temp::<Pulse>(id)) {
        Some(p) if p.generation == generation => p,
        _ => Pulse { start: None, generation },
    };
    if animate && focused && pulse.start.is_none() {
        pulse.start = Some(now);
    }
    ctx.data_mut(|d| d.insert_temp(id, pulse));
    if !animate || !focused {
        return None;
    }
    let t = now - pulse.start?;
    if t >= ATTENTION_CYCLES * ATTENTION_PULSE {
        return None;
    }
    ctx.request_repaint_after(PULSE_FRAME);
    Some(glide::cycle_phase(t, ATTENTION_PULSE))
}

/// The dot on a tab whose program is waiting for the user, on its icon's top-left corner and
/// ringed so it stands out on the icon and the active pill. While `pulse` is `Some` (see
/// [`attention_phase`]), it gently swells and sends out a fading ring each [`ATTENTION_PULSE`];
/// after that it is a still dot.
pub(super) fn paint_attention(painter: &egui::Painter, center: Pos2, color: Color32, theme: &Theme, pulse: Option<f32>) {
    let mut radius = DOT_RADIUS;
    if let Some(phase) = pulse {
        painter.circle_filled(center, radius + RING_SPREAD * phase, color.gamma_multiply(0.4 * (1.0 - phase)));
        radius += DOT_SWELL * (phase * std::f32::consts::TAU).sin();
    }
    painter.circle(center, radius, color, Stroke::new(1.5_f32, theme.window));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One pass at `time` in a window that is `focused`: what `attention_phase` says for
    /// `animate`, and how long the pass asks to wait for the next one.
    fn pass(ctx: &egui::Context, time: f64, focused: bool, call: Option<bool>) -> (Option<f32>, Duration) {
        pass_at(ctx, time, focused, call.map(|animate| (animate, 1)))
    }

    /// As [`pass`], with the mark's attention `generation` too.
    fn pass_at(ctx: &egui::Context, time: f64, focused: bool, call: Option<(bool, u64)>) -> (Option<f32>, Duration) {
        let mut phase = None;
        let input = egui::RawInput { time: Some(time), focused, ..Default::default() };
        let out = ctx.run(input, |ctx| {
            if let Some((animate, generation)) = call {
                phase = attention_phase(ctx, Id::new("mark"), animate, generation);
            }
        });
        (phase, out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
    }

    /// A context past its first passes (a fresh one asks to repaint at once, for its own sake).
    fn warm() -> egui::Context {
        let ctx = egui::Context::default();
        for k in 0..3 {
            pass(&ctx, f64::from(k) * 0.01 - 1.0, true, None);
        }
        ctx
    }

    #[test]
    fn an_unfocused_window_does_not_pulse() {
        let ctx = warm();
        for k in 0..10 {
            assert_eq!(pass(&ctx, f64::from(k) * 0.05, false, Some(true)), (None, Duration::MAX));
        }
    }

    #[test]
    fn a_pulse_settles_after_its_cycles() {
        let ctx = warm();
        let end = ATTENTION_CYCLES * ATTENTION_PULSE;
        for k in 0..((end + 1.0) / 0.05) as u32 {
            let t = f64::from(k) * 0.05;
            let (phase, delay) = pass(&ctx, t, true, Some(true));
            if t < end - 1e-9 {
                assert!(phase.is_some() && delay <= PULSE_FRAME, "t {t}: {phase:?} {delay:?}");
            } else if t > end + 1e-9 {
                assert_eq!((phase, delay), (None, Duration::MAX), "t {t}");
            }
        }
    }

    #[test]
    fn a_mark_not_drawn_for_a_while_stays_settled() {
        // The strip stops early after a reorder, so a tab's dot can miss passes: that alone
        // doesn't pulse it again.
        let ctx = warm();
        let t = settle_at(&ctx, 0.0, 1);
        assert_eq!(pass(&ctx, t, true, None).0, None);
        assert_eq!(pass(&ctx, t + 0.05, true, None).0, None);
        assert_eq!(pass_at(&ctx, t + 0.1, true, Some((true, 1))), (None, Duration::MAX));
    }

    /// Passes 0.05 s apart from `t`, at `generation`, until the pulse has settled; the time after.
    fn settle_at(ctx: &egui::Context, mut t: f64, generation: u64) -> f64 {
        let end = t + ATTENTION_CYCLES * ATTENTION_PULSE + 0.5;
        while t < end {
            pass_at(ctx, t, true, Some((true, generation)));
            t += 0.05;
        }
        assert_eq!(pass_at(ctx, t, true, Some((true, generation))), (None, Duration::MAX), "settled");
        t + 0.05
    }

    #[test]
    fn a_new_generation_pulses_again() {
        let ctx = warm();
        let t = settle_at(&ctx, 0.0, 1);
        let (phase, delay) = pass_at(&ctx, t, true, Some((true, 2)));
        assert!(phase.is_some_and(|p| p < 0.01) && delay <= PULSE_FRAME, "{phase:?} {delay:?}");
        settle_at(&ctx, t + 0.05, 2);
    }

    #[test]
    fn a_new_generation_unfocused_stays_quiet_until_focused() {
        let ctx = warm();
        let t = settle_at(&ctx, 0.0, 1);
        for k in 0..5 {
            assert_eq!(pass_at(&ctx, t + f64::from(k) * 0.05, false, Some((true, 2))), (None, Duration::MAX));
        }
        assert!(pass_at(&ctx, t + 0.25, true, Some((true, 2))).0.is_some(), "pulses once focused");
    }

    #[test]
    fn sources_move_on_only_when_something_new_asks() {
        let mut a = AttentionSources::<u32>::default();
        assert_eq!(a.update(Vec::new()), 0);
        assert!(!a.any());
        let first = a.update(vec![1]);
        assert!(first > 0 && a.any());
        assert_eq!(a.update(vec![1]), first, "the same one still asking");
        let more = a.update(vec![1, 2]);
        assert!(more > first, "a second asks");
        assert_eq!(a.update(vec![2]), more, "one looked at");
        let swapped = a.update(vec![3]);
        assert!(swapped > more, "one clears as another asks: the count stays 1, but it is new");
        assert_eq!(a.update(Vec::new()), swapped);
        assert!(!a.any());
        assert!(a.update(vec![3]) > swapped, "asking again after it was looked at is new");
    }

    #[test]
    fn animations_off_never_pulse() {
        let ctx = warm();
        for k in 0..10 {
            assert_eq!(pass(&ctx, f64::from(k) * 0.05, true, Some(false)), (None, Duration::MAX));
        }
    }
}
