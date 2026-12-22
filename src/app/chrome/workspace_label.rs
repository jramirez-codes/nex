//! The title bar's workspace (Files / Agents) label: its name, the agents badge and the dog.
//! The sidebar's tile shows the same badge and dog.

use egui::{Color32, FontId, Id, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::agents::model::{AgentKind, Status};
use crate::agents::notify;
use crate::config::AgentsTab;
use crate::ui::motion::glide::Lerp;
use crate::ui::theme::{HOVER, Theme};
use crate::ui::{mascot::dog, motion::glide, surfaces::paint};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::chrome::tabs::attention_phase;

pub(super) const LABEL_WIDTH: f32 = 96.0;

impl App {
    /// The Agents tab's label: "Agents" over a live summary ("2 working · 1 needs you"), or,
    /// while that tab is a file explorer (`--explorer`, a folder argument), the current
    /// directory name and hostname. Clicking it toggles the tab, and the glass pill glides
    /// onto it while the tab is showing.
    pub(super) fn workspace_label(&mut self, ui: &Ui, label_r: Rect, theme: &Theme) {
        self.chrome.strip.files_rect = Some(label_r);
        let painter = ui.painter();
        let (x, cy) = (label_r.left() + 7.0, label_r.center().y);
        let label = ui.interact(label_r, Id::new("workspace-label"), Sense::click());
        let active = self.tabs.home_shown();
        if !active && label.hovered() {
            painter.rect_filled(label_r, 8, HOVER);
        }
        let files = self.home_is_files();
        let tip = match (active, files) {
            (true, _) => "Back to terminal  (middle-click closes)",
            (false, true) => "Files",
            (false, false) => "Agents",
        };
        let label = label.on_hover_text(tip);
        if label.clicked_by(PointerButton::Middle) {
            self.pending.push(Action::CloseExplorer);
        } else if label.clicked_by(PointerButton::Primary) {
            self.pending.push(if files { Action::ToggleExplorer } else { Action::ToggleAgentsTab });
        }

        let dog = Rect::from_center_size(Pos2::new(x + 9.0, cy), Vec2::splat(21.0));
        self.files_dog(ui.ctx(), painter, dog, theme);
        let icon_only = self.agents_tab_icon_only();
        if !files {
            self.agents_badge(ui.ctx(), painter, dog.left_top() + Vec2::new(1.0, 1.0), icon_only, theme);
        }
        if icon_only {
            return;
        }
        let x = x + 26.0;
        let title_color = if active { theme.text_bright } else { theme.text };
        let title = self.home_label(files);
        let (detail, detail_color) = if files {
            (self.hostname.clone(), theme.text_dim)
        } else {
            let counts = self.agents.tracker.counts();
            let color = if counts.needs_you > 0 {
                theme.yellow
            } else if counts.done > 0 {
                theme.blue
            } else {
                theme.text_dim
            };
            (self.agents.tracker.headline().to_string(), color)
        };
        paint::faded_text(painter, Pos2::new(x, cy - 7.0), &title, paint::bold(13.0), title_color, LABEL_WIDTH, 16.0);
        paint::faded_text(painter, Pos2::new(x, cy + 8.0), &detail, FontId::proportional(11.0), detail_color, LABEL_WIDTH, 16.0);
    }

    /// Whether the Agents tab is the dog alone (`agents-tab = icon`). A Files tab keeps its
    /// folder and host name.
    pub(super) fn agents_tab_icon_only(&self) -> bool {
        self.cfg.agents_tab == AgentsTab::Icon && !self.home_is_files()
    }

    /// The badge on the Agents tab's dog while you're elsewhere ([`notify::badge`]): an amber
    /// dot while an agent needs you (a bubble counting them on the icon-only tab, pulsing),
    /// a smaller, quieter blue one while any is done and not yet looked at. It scales and fades
    /// in and out, and keeps showing what it last showed while it goes.
    pub(in crate::app) fn agents_badge(&mut self, ctx: &egui::Context, painter: &egui::Painter, center: Pos2, count: bool, theme: &Theme) {
        let shown = notify::badge(self.agents.tracker.counts(), self.tabs.home_shown());
        // The agents that need you, as the badge counts them: one newly asking pulses it again.
        let asking = self
            .agents
            .tracker
            .agents()
            .iter()
            .filter(|a| a.status == Status::NeedsYou && a.kind != AgentKind::Pipeline && !a.team.sub)
            .map(|a| a.pane)
            .collect();
        let generation = self.chrome.strip.badge_attention.update(asking);
        if shown.is_some() {
            self.chrome.strip.badge = shown;
        }
        let animate = glide::animations(ctx);
        let id = Id::new("agents-tab-badge");
        let t = if animate {
            ctx.animate_bool_with_time_and_easing(id, shown.is_some(), BADGE_FADE, glide::ease_out)
        } else {
            f32::from(u8::from(shown.is_some()))
        };
        let Some(badge) = self.chrome.strip.badge.filter(|_| t > 0.0) else { return };
        // Needs you ↔ done cross-fades too: color and size.
        let urgent = matches!(badge, notify::Badge::NeedsYou(_));
        let u = if animate { ctx.animate_bool_with_time(id.with("urgent"), urgent, BADGE_FADE) } else { f32::from(u8::from(urgent)) };
        let color = Color32::lerp(theme.blue.gamma_multiply(0.85), theme.yellow, u).gamma_multiply(t);
        let ring = Stroke::new(1.5_f32, theme.window.gamma_multiply(t));
        let scale = 0.4 + 0.6 * t;
        if let (true, notify::Badge::NeedsYou(n)) = (count, badge) {
            let font = paint::bold(9.5 * scale);
            let galley = painter.layout_no_wrap(notify::badge_count(n), font, theme.window.gamma_multiply(t));
            let height = 14.0 * scale;
            let r = Rect::from_center_size(center, Vec2::new((galley.size().x + 7.0 * scale).max(height), height));
            if let Some(phase) = attention_phase(ctx, id.with("pulse"), self.cfg.animations && t >= 1.0, generation) {
                painter.rect_filled(r.expand(5.0 * phase), 12, color.gamma_multiply(0.4 * (1.0 - phase)));
            }
            painter.rect(r, 7.0 * scale, color, ring, StrokeKind::Outside);
            painter.galley(r.center() - galley.size() / 2.0, galley, theme.window.gamma_multiply(t));
        } else {
            let radius = (3.0 + 1.0 * u) * scale;
            painter.circle(center, radius, color, ring);
        }
    }

    /// The nex dog marking the Files tab (title-bar label or sidebar tile). It wakes up at
    /// launch, sticks its tongue out each time Files is shown, and rests dimmed while Files
    /// is hidden.
    pub(in crate::app) fn files_dog(&mut self, ctx: &egui::Context, painter: &egui::Painter, r: Rect, theme: &Theme) {
        let now = ctx.input(|i| i.time);
        let active = self.tabs.home_shown();
        self.chrome.strip.dog_rect = Some(r);
        // The connect handoff's dog is on its way here: it paints the dog until it ends, and
        // the tile carries on from the same point of the blep.
        if let Some(h) = self.anim.handoff.as_ref().filter(|h| h.elapsed(now) < crate::app::animation::handoff::END) {
            self.chrome.strip.dog_wake = Some(h.dog_wake());
            self.chrome.strip.dog_was_active = active;
            ctx.request_repaint();
            return;
        }
        match self.chrome.strip.dog_wake {
            None => self.chrome.strip.dog_wake = Some(now),
            // Switching to Files plays just the blep, unless the launch intro hasn't reached
            // it yet (it's on its way).
            Some(start) if active && !self.chrome.strip.dog_was_active && now - start >= dog::BLEP_START as f64 => {
                self.chrome.strip.dog_wake = Some(now - dog::BLEP_START as f64);
            }
            Some(_) => {}
        }
        self.chrome.strip.dog_was_active = active;
        let t = if glide::animations(ctx) { (now - self.chrome.strip.dog_wake.unwrap_or(now)) as f32 } else { dog::INTRO };
        if t < dog::INTRO {
            ctx.request_repaint();
        }
        dog::paint(painter, r, t, (theme.window, if active { 0.0 } else { 0.3 }));
    }
}

/// How long the Agents tab's badge takes to scale and fade in or out, in seconds.
const BADGE_FADE: f32 = 0.22;
