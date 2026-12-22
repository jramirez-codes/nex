//! A quiet status card, iOS-style: a light translucent rounded card with a soft tinted dot,
//! a short bold title and one or two lines of softer detail. Used for what a pane wants you
//! to know but needn't act on now ("Not connected", "Password needed"), drawn the same on
//! desktop and on a phone (the detail wraps rather than running off a narrow pane).
//!
//! [`Notices`] keeps a pane's notices between frames, so each fades and eases in when it
//! appears and out when it goes, and the content below glides instead of jumping. A notice
//! can be dismissed ([`Notices::dismiss`]): it stays hidden until what it says changes.
//!
//! The card is Liquid Glass ([`material`], `glass::notice`, the toasts' glass) where [`egui_glass`] draws,
//! with a small close (×) at its right; elsewhere the flat translucent card.

use std::borrow::Borrow;
use std::sync::Arc;

use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use egui_glass::Material;

use crate::ui::motion::glide::{Lerp, ease_out};
use crate::ui::surfaces::paint::bold;
use crate::ui::theme::{Theme, white_alpha};

/// How long a notice takes to fade in, or out (seconds).
pub const FADE: f64 = 0.28;
/// The tinted circle at the left, and the gap after it.
const BADGE: f32 = 22.0;
const BADGE_GAP: f32 = 10.0;
/// The close's hit target (a square), and the size of the × drawn in it.
const CLOSE: f32 = 24.0;
const CLOSE_MARK: f32 = 8.0;
const TITLE_GAP: f32 = 2.0;
/// Most lines of detail; the rest ends in "…".
const DETAIL_LINES: usize = 2;
/// How far a notice drifts down while fading in (points).
const DRIFT: f32 = 4.0;

/// How far a notice must be swiped sideways, as a share of its width, to dismiss it on
/// release.
pub const SWIPE_DISMISS: f32 = 0.35;

/// A notice's sizes, so a pane can match its own cards' rhythm.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Style {
    /// The card's corners.
    pub radius: f32,
    /// Inside the card, from its edges to its content.
    pub pad: Vec2,
    /// The bold title's size, and the detail's.
    pub title: f32,
    pub detail: f32,
}

/// How a notice is drawn this frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// 0 → 1 as it fades in (and back to 0 as it fades out).
    pub presence: f32,
    /// How far it has been swiped sideways (points; 0 at rest). It slides that far and fades
    /// as it goes.
    pub swipe: f32,
    /// Under the pointer, 0 to 1: the close (×) brightens.
    pub close_hover: f32,
}

/// The glass a notice is drawn on: the toasts' ([`crate::ui::surfaces::glass::notice`]).
pub fn material(ctx: &egui::Context) -> Material {
    crate::ui::surfaces::glass::notice(ctx)
}

/// Where the close (×) of a notice at `r` is: its hit target (the drawn mark is smaller,
/// centered in it), at the card's right, level with the title.
pub fn close_rect(r: Rect, style: &Style) -> Rect {
    let right = r.right() - style.pad.x + (CLOSE - CLOSE_MARK) / 2.0;
    let cy = r.top() + style.pad.y + BADGE / 2.0;
    Rect::from_min_size(Pos2::new(right - CLOSE, cy - CLOSE / 2.0), Vec2::splat(CLOSE))
}

/// What a notice is about, which tints its dot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    /// Something isn't working (amber).
    Warning,
    /// Worth knowing, nothing wrong (blue).
    Info,
}

/// A notice's key (its host's), typed so it isn't mixed up with other strings. Borrows as a
/// `str`, so maps keyed by it are looked up by a plain string too.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NoticeKey(String);

impl From<String> for NoticeKey {
    fn from(s: String) -> NoticeKey {
        NoticeKey(s)
    }
}

impl From<&str> for NoticeKey {
    fn from(s: &str) -> NoticeKey {
        NoticeKey(s.to_owned())
    }
}

impl Borrow<str> for NoticeKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for NoticeKey {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Notice {
    /// What the notice is about (a host), so a notice whose wording changes stays one card.
    pub key: NoticeKey,
    pub title: String,
    pub detail: String,
    pub tone: Tone,
}

/// A notice laid out for a width.
pub struct Laid {
    title: Arc<Galley>,
    detail: Option<Arc<Galley>>,
    /// The card's full height.
    pub height: f32,
}

/// Lay `n` out for a card `width` wide, in `style`'s sizes (leaving room for the close).
pub fn layout(p: &Painter, n: &Notice, width: f32, theme: &Theme, style: &Style) -> Laid {
    let text_w = (width - 2.0 * style.pad.x - BADGE - BADGE_GAP - CLOSE_MARK - BADGE_GAP).max(10.0);
    let job = |text: &str, font, color, rows| {
        let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
        job.wrap = TextWrapping { max_width: text_w, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
        job
    };
    let title = p.layout_job(job(&n.title, bold(style.title), theme.text_bright, 1));
    let detail = (!n.detail.is_empty()).then(|| p.layout_job(job(&n.detail, egui::FontId::proportional(style.detail), theme.text_dim, DETAIL_LINES)));
    let text_h = title.size().y + detail.as_ref().map_or(0.0, |d| TITLE_GAP + d.size().y);
    Laid { title, detail, height: 2.0 * style.pad.y + text_h.max(BADGE) }
}

/// Paint `n` (laid out as `laid`) in `r`, as `look` says: glass (or the flat card), the
/// dot, the text and the close (×). Returns the close's hit target ([`close_rect`]) where
/// it is drawn this frame.
pub fn paint(p: &Painter, r: Rect, n: &Notice, laid: &Laid, theme: &Theme, style: &Style, look: &Look) -> Rect {
    let presence = look.presence;
    let swipe_fade = (1.0 - look.swipe.abs() / r.width().max(1.0)).clamp(0.0, 1.0);
    let mut p = p.clone();
    p.multiply_opacity(presence.clamp(0.0, 1.0) * swipe_fade);
    let r = r.translate(Vec2::new(look.swipe, -DRIFT * (1.0 - presence)));

    surface(&p, r, style, egui_glass::is_active(p.ctx()));

    let tint = tone_color(n.tone, theme);
    let text_h = laid.title.size().y + laid.detail.as_ref().map_or(0.0, |d| TITLE_GAP + d.size().y);
    let badge = Pos2::new(r.left() + style.pad.x + BADGE / 2.0, r.top() + style.pad.y + BADGE / 2.0);
    p.circle_filled(badge, BADGE / 2.0, tint.gamma_multiply(0.16));
    p.circle_filled(badge, 3.5, tint);

    let x = r.left() + style.pad.x + BADGE + BADGE_GAP;
    // Text centered on the badge when it's one line, from the top when it's taller.
    let top = r.top() + style.pad.y + ((BADGE - text_h) / 2.0).max(0.0);
    p.galley(Pos2::new(x, top), laid.title.clone(), theme.text_bright);
    if let Some(d) = &laid.detail {
        p.galley(Pos2::new(x, top + laid.title.size().y + TITLE_GAP), d.clone(), theme.text_dim);
    }

    let close = close_rect(r, style);
    let hover = look.close_hover.clamp(0.0, 1.0);
    if hover > 0.0 {
        p.circle_filled(close.center(), CLOSE / 2.0 - 2.0, white_alpha((20.0 * hover) as u8));
    }
    let color = Lerp::lerp(theme.text_dim, theme.text_bright, hover);
    crate::ui::icons::icon_close(&p, Rect::from_center_size(close.center(), Vec2::splat(CLOSE_MARK)), color);
    close
}

/// The card's surface: the toasts' glass, which has its own shadow and rim, or (without
/// glass) a flat translucent card with a soft shadow and a hairline.
fn surface(p: &Painter, r: Rect, style: &Style, glass: bool) {
    if glass {
        egui_glass::paint(p, r, style.radius, &material(p.ctx()));
        return;
    }
    let radius = style.radius.round().clamp(0.0, 255.0) as u8;
    p.add(Shadow { offset: [0, 2], blur: 12, spread: 0, color: Color32::from_black_alpha(36) }.as_shape(r, radius));
    p.rect_filled(r, radius, white_alpha(13));
    p.rect_stroke(r, radius, Stroke::new(1.0_f32, white_alpha(18)), StrokeKind::Inside);
}

fn tone_color(t: Tone, theme: &Theme) -> Color32 {
    match t {
        Tone::Warning => theme.yellow,
        Tone::Info => theme.blue,
    }
}

struct Shown {
    notice: Notice,
    /// When it started fading in.
    born: f64,
    /// When it started fading out, once it's gone from the list.
    gone: Option<f64>,
}

/// A pane's notices as they fade in and out.
#[derive(Default)]
pub struct Notices {
    shown: Vec<Shown>,
    /// Dismissed notices (key, title, detail), hidden until what they say changes.
    dismissed: Vec<(NoticeKey, String, String)>,
}

impl Notices {
    /// Dismiss the notice `n` at `now`: it fades out, and stays hidden while a notice with
    /// its key says the same (title and detail); one that says something else shows again.
    pub fn dismiss(&mut self, n: &Notice, now: f64) {
        let entry = (n.key.clone(), n.title.clone(), n.detail.clone());
        if !self.dismissed.contains(&entry) {
            self.dismissed.push(entry);
        }
        if let Some(s) = self.shown.iter_mut().find(|s| s.notice.key == n.key && s.gone.is_none()) {
            s.gone = Some(now);
        }
    }
}

impl Notices {
    /// Catch up with `current` at `now`: new notices start fading in (at the end), ones no
    /// longer there start fading out, and a notice whose wording changed keeps its card.
    /// Returns each notice on screen with its presence (0 to 1). With `animate` off, notices
    /// come and go at once.
    pub fn update(&mut self, now: f64, current: &[Notice], animate: bool) -> Vec<(&Notice, f32)> {
        let at = |s: &Shown| presence(s, now, animate);
        // A dismissal ends when its notice is gone or says something else.
        self.dismissed.retain(|(k, t, d)| current.iter().any(|n| &n.key == k && &n.title == t && &n.detail == d));
        let dismissed = &self.dismissed;
        let current: Vec<&Notice> =
            current.iter().filter(|n| !dismissed.iter().any(|(k, t, d)| *k == n.key && *t == n.title && *d == n.detail)).collect();
        for s in &mut self.shown {
            match current.iter().find(|n| n.key == s.notice.key) {
                Some(n) => {
                    if s.gone.is_some() {
                        // Back before it finished leaving: fade in from where it is.
                        s.born = now - FADE * f64::from(level(s, now));
                        s.gone = None;
                    }
                    s.notice = (*n).clone();
                }
                None if s.gone.is_none() => s.gone = Some(now),
                None => {}
            }
        }
        for n in &current {
            if !self.shown.iter().any(|s| s.notice.key == n.key) {
                self.shown.push(Shown { notice: (*n).clone(), born: now, gone: None });
            }
        }
        self.shown.retain(|s| s.gone.is_none() || at(s) > 0.0);
        self.shown.iter().map(|s| (&s.notice, at(s))).collect()
    }
}

fn presence(s: &Shown, now: f64, animate: bool) -> f32 {
    if !animate {
        return if s.gone.is_some() { 0.0 } else { 1.0 };
    }
    ease_out(level(s, now))
}

/// How far in a notice is (0 to 1), before easing.
fn level(s: &Shown, now: f64) -> f32 {
    let fade_in = ((now - s.born) / FADE).clamp(0.0, 1.0) as f32;
    match s.gone {
        Some(gone) => fade_in.min((1.0 - (now - gone) / FADE).clamp(0.0, 1.0) as f32),
        None => fade_in,
    }
}

#[cfg(test)]
mod tests {
    use egui::{LayerId, Painter, Pos2, Rect, Vec2};

    use super::{BADGE, FADE, Look, Notice, Notices, Style, Tone, close_rect, layout, material, paint, surface};
    use crate::ui::theme::{Theme, white_alpha};

    fn note(key: &str, title: &str) -> Notice {
        Notice { key: key.into(), title: title.into(), detail: String::new(), tone: Tone::Warning }
    }

    fn presences(n: &mut Notices, now: f64, current: &[Notice]) -> Vec<(String, f32)> {
        n.update(now, current, true).into_iter().map(|(n, p)| (n.title.clone(), p)).collect()
    }

    #[test]
    fn a_notice_fades_in_then_out() {
        let mut n = Notices::default();
        let a = [note("a", "Not connected")];
        assert_eq!(presences(&mut n, 0.0, &a), [("Not connected".to_string(), 0.0)]);
        let half = presences(&mut n, FADE / 2.0, &a)[0].1;
        assert!(half > 0.0 && half < 1.0);
        assert_eq!(presences(&mut n, FADE, &a)[0].1, 1.0);

        // Gone from the list: still drawn while it fades, then dropped.
        let leaving = presences(&mut n, 10.0 + FADE / 2.0, &[]);
        assert_eq!(leaving.len(), 1);
        assert_eq!(leaving[0].1, 1.0, "it starts fading on the frame it went");
        let leaving = presences(&mut n, 10.0 + FADE, &[]);
        assert!(leaving[0].1 < 1.0 && leaving[0].1 > 0.0);
        assert!(presences(&mut n, 11.0, &[]).is_empty());
    }

    #[test]
    fn new_wording_keeps_the_card() {
        let mut n = Notices::default();
        presences(&mut n, 0.0, &[note("a", "Not connected")]);
        let now = presences(&mut n, 5.0, &[note("a", "Password needed")]);
        assert_eq!(now, [("Password needed".to_string(), 1.0)]);
    }

    #[test]
    fn a_notice_back_while_leaving_fades_in_from_where_it_was() {
        let mut n = Notices::default();
        let a = [note("a", "Not connected")];
        presences(&mut n, 0.0, &a);
        presences(&mut n, 5.0, &a);
        presences(&mut n, 6.0, &[]);
        let mid = presences(&mut n, 6.0 + FADE * 0.6, &[])[0].1;
        let back = presences(&mut n, 6.0 + FADE * 0.6, &a)[0].1;
        assert!((mid - back).abs() < 0.05, "{mid} then {back}");
        assert_eq!(presences(&mut n, 8.0, &a)[0].1, 1.0);
    }

    #[test]
    fn new_notices_go_last_and_without_animations_come_and_go_at_once() {
        let mut n = Notices::default();
        let both = [note("b", "B"), note("a", "A")];
        n.update(0.0, &both[..1], false);
        let order: Vec<_> = n.update(0.0, &both, false).into_iter().map(|(n, p)| (n.key.clone(), p)).collect();
        assert_eq!(order, [("b".into(), 1.0), ("a".into(), 1.0)]);
        assert_eq!(n.update(0.0, &both[1..], false).len(), 1);
    }

    fn at(n: &mut Notices, now: f64, current: &[Notice]) -> Vec<f32> {
        n.update(now, current, true).into_iter().map(|(_, p)| p).collect()
    }

    fn with_detail(key: &str, title: &str, detail: &str) -> Notice {
        Notice { detail: detail.into(), ..note(key, title) }
    }

    #[test]
    fn a_dismissed_notice_fades_out_and_stays_hidden() {
        let mut n = Notices::default();
        let a = [note("a", "Not connected")];
        at(&mut n, 0.0, &a);
        assert_eq!(at(&mut n, 5.0, &a), [1.0]);
        n.dismiss(&a[0], 5.0);
        let mid = at(&mut n, 5.0 + FADE / 2.0, &a);
        assert!(mid.len() == 1 && mid[0] < 1.0, "{mid:?}");
        assert!(at(&mut n, 5.0 + FADE + 0.01, &a).is_empty());
        assert!(at(&mut n, 15.0, &a).is_empty());
    }

    #[test]
    fn a_dismissed_notice_shows_again_when_its_text_changes() {
        for changed in [with_detail("a", "Not connected", "other"), with_detail("a", "Other", "x")] {
            let mut n = Notices::default();
            let a = [with_detail("a", "Not connected", "x")];
            at(&mut n, 0.0, &a);
            at(&mut n, 5.0, &a);
            n.dismiss(&a[0], 5.0);
            assert!(at(&mut n, 6.0, &a).is_empty());
            let b = [changed];
            assert!(at(&mut n, 7.0, &b).len() == 1);
            assert_eq!(at(&mut n, 8.0, &b), [1.0]);
        }
    }

    #[test]
    fn a_dismissed_notice_shows_again_after_it_went_away() {
        let mut n = Notices::default();
        let a = [note("a", "Not connected")];
        at(&mut n, 0.0, &a);
        n.dismiss(&a[0], 1.0);
        assert!(at(&mut n, 3.0, &a).is_empty());
        assert!(at(&mut n, 4.0, &[]).is_empty());
        assert_eq!(at(&mut n, 5.0, &a).len(), 1);
        assert_eq!(at(&mut n, 6.0, &a), [1.0]);
    }

    #[test]
    fn dismissing_one_keeps_the_others() {
        let mut n = Notices::default();
        let both = [note("a", "A"), note("b", "B")];
        at(&mut n, 0.0, &both);
        at(&mut n, 5.0, &both);
        n.dismiss(&both[0], 5.0);
        let now: Vec<_> = n.update(6.0, &both, true).into_iter().map(|(n, p)| (n.key.clone(), p)).collect();
        assert_eq!(now, [("b".into(), 1.0)]);
    }

    #[test]
    fn dismiss_without_animations_is_immediate() {
        let mut n = Notices::default();
        let both = [note("a", "A"), note("b", "B")];
        n.update(0.0, &both, false);
        n.dismiss(&both[0], 0.0);
        let keys: Vec<_> = n.update(0.0, &both, false).into_iter().map(|(n, _)| n.key.clone()).collect();
        assert_eq!(keys, [super::NoticeKey::from("b")]);
    }

    /// The Agents pane's sizes on a desktop.
    fn style() -> Style {
        Style { radius: 14.0, pad: Vec2::new(14.0, 10.0), title: 13.0, detail: 12.0 }
    }

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    fn theme() -> Theme {
        Theme::from_config(&crate::config::Config::default())
    }

    /// The shapes `f` paints in one pass.
    fn shapes(ctx: &egui::Context, f: impl FnOnce(&Painter)) -> Vec<egui::epaint::ClippedShape> {
        let mut f = Some(f);
        ctx.run(Default::default(), |ctx| {
            if let Some(f) = f.take() {
                f(&Painter::new(ctx.clone(), LayerId::background(), Rect::EVERYTHING));
            }
        })
        .shapes
    }

    fn flatten(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            s => out.push(s.clone()),
        }
    }

    fn rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::epaint::RectShape> {
        let mut all = vec![];
        shapes.iter().for_each(|c| flatten(&c.shape, &mut all));
        all.into_iter().filter_map(|s| if let egui::Shape::Rect(r) = s { Some(r) } else { None }).collect()
    }

    #[test]
    fn the_glass_surface_is_the_toasts_material() {
        let ctx = ctx();
        let style = style();
        let r = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(300.0, 60.0));
        let glass = shapes(&ctx, |p| surface(p, r, &style, true));
        let mut expect = vec![];
        flatten(&egui_glass::fallback::shapes(r, style.radius, &material(&ctx)), &mut expect);
        let want = expect.iter().find_map(|s| if let egui::Shape::Rect(r) = s { Some(r.fill) } else { None }).expect("a filled pill");
        let got = rects(&glass);
        assert!(got.iter().any(|g| g.fill == want), "{got:?} vs {want:?}");
        assert!(got.iter().all(|g| g.fill != white_alpha(13)));

        let flat = rects(&shapes(&ctx, |p| surface(p, r, &style, false)));
        assert!(flat.iter().any(|g| g.fill == white_alpha(13) && g.corner_radius == egui::CornerRadius::same(14)), "{flat:?}");
    }

    #[test]
    fn the_close_sits_inside_the_card_at_every_width() {
        let ctx = ctx();
        let theme = theme();
        let style = style();
        let long = Notice {
            detail: "a rather long detail line that goes on and on and wraps around the card".into(),
            ..note("a", "A fairly long title for a notice that must not run under the close")
        };
        for w in [200.0, 260.0, 320.0, 480.0, 800.0, 1200.0] {
            let card_w = w - 36.0;
            let _ = ctx.run(Default::default(), |ctx| {
                let p = Painter::new(ctx.clone(), LayerId::background(), Rect::EVERYTHING);
                let laid = layout(&p, &long, card_w, &theme, &style);
                let card = Rect::from_min_size(Pos2::ZERO, Vec2::new(card_w, laid.height));
                let close = close_rect(card, &style);
                assert!(card.contains_rect(close), "{w}: {close:?} outside {card:?}");
                let mark_left = close.center().x - 4.0;
                let x = style.pad.x + BADGE + 10.0;
                assert!(x + laid.title.size().x <= mark_left, "{w}: title");
                if let Some(d) = &laid.detail {
                    assert!(x + d.size().x <= mark_left, "{w}: detail");
                }
                assert!(laid.height >= 2.0 * style.pad.y + BADGE);
            });
        }
    }

    #[test]
    fn a_swiped_notice_moves_and_fades() {
        let ctx = ctx();
        let theme = theme();
        let style = style();
        let n = note("a", "Not connected");
        let r = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(300.0, 60.0));
        let mut out = vec![];
        for swipe in [0.0, 100.0] {
            let _ = ctx.run(Default::default(), |ctx| {
                let p = Painter::new(ctx.clone(), LayerId::background(), Rect::EVERYTHING);
                let laid = layout(&p, &n, 300.0, &theme, &style);
                out.push(paint(&p, r, &n, &laid, &theme, &style, &Look { presence: 1.0, swipe, close_hover: 0.0 }));
            });
        }
        assert_eq!(out[1], out[0].translate(Vec2::new(100.0, 0.0)));
    }
}
