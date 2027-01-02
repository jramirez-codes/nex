//! What every pane kind shares (its card, header, pressable body and unfocused dimming),
//! and the panes that aren't terminals: file explorer, Changes, Agents and note.

use egui::epaint::Shadow;
use egui::{Color32, Painter, Pos2, Rect, Ui, Vec2};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::workspace::draw::{PANE_RADIUS, PaneView};
use crate::app::workspace::panes::PaneRequest;
use crate::pane::PaneKind;
use crate::ui::surfaces::backdrop::Backdrop;
use crate::ui::surfaces::paint;
use crate::ui::theme::{Theme, darken};
use crate::ui::widgets::pressed_in;

/// The width of a card's border, which its content stays inside.
pub(super) const CARD_BORDER: f32 = 1.0;
/// The shadow under a card being dragged, lifting it off the page.
const LIFT_SHADOW: Shadow = Shadow { offset: [0, 10], blur: 36, spread: 2, color: Color32::from_black_alpha(130) };

impl App {
    /// One pane of the shown tab: a terminal, a file explorer, a Changes or an Agents pane.
    /// Returns whether it shows something blinking.
    pub(super) fn draw_pane(&mut self, ui: &mut Ui, pane: &PaneView, theme: &Theme, blink_on: bool) -> bool {
        let Some(kind) = self.pane_kind(pane.id) else { return false };
        let blinks = self.draw_content(ui, kind, pane, theme, blink_on);
        self.frame.card_rects.push((pane.id, pane.target));
        blinks
    }

    /// The card of pane `pane`, a `kind` pane: its header and what it shows. Returns whether
    /// it shows something blinking (a terminal's cursor, the search field's caret).
    pub(super) fn draw_content(&mut self, ui: &mut Ui, kind: PaneKind, pane: &PaneView, theme: &Theme, blink_on: bool) -> bool {
        match kind {
            PaneKind::Terminal => return self.terminal_pane(ui, pane, theme, blink_on),
            PaneKind::Explorer => self.explorer_pane(ui, pane, theme),
            PaneKind::Diff => self.diff_pane(ui, pane, theme),
            PaneKind::Agents => self.agents_pane(ui, pane, theme),
            PaneKind::Note => self.note_pane(ui, pane, theme),
        }
        false
    }

    /// The card and (if enabled) header every pane has. Returns the top of the content area.
    pub(super) fn pane_frame(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme, accent: Option<Color32>) -> f32 {
        let painter = &pane_painter(ui, pane);
        let ring = if pane.multi { pane.focus } else { 0.0 };
        if pane.lifted {
            painter.add(LIFT_SHADOW.as_shape(pane.card, PANE_RADIUS));
        }
        let backdrop = Backdrop::get(ui.ctx());
        if backdrop.wallpaper {
            let mat = paint::pane_material(self.cfg.background, self.cfg.background_opacity, backdrop.blurred, glass_focus(pane));
            paint::pane_glass(painter, pane.card, PANE_RADIUS, &mat, accent);
        } else {
            paint::card(painter, pane.card, PANE_RADIUS, theme.card, ring, accent);
        }
        if !self.cfg.pane_headers {
            return pane.card.top() + self.cfg.window_padding * 0.5;
        }
        let header = Rect::from_min_size(pane.card.min, Vec2::new(pane.card.width(), self.header_height()));
        self.pane_header(ui, header, pane, theme);
        header.bottom()
    }

    /// Unfocused splits are dimmed (`unfocused-split-opacity`), fading in and out with focus.
    /// Over the wallpaper their glass is tinted more instead.
    pub(super) fn dim_unfocused(&self, painter: &Painter, pane: &PaneView) {
        let dim = (1.0 - self.cfg.unfocused_split_opacity) * (1.0 - pane.focus);
        if pane.multi && dim > 0.0 && !Backdrop::get(painter.ctx()).wallpaper {
            painter.rect_filled(pane.card, PANE_RADIUS, darken(self.cfg.background, 0.5).gamma_multiply(dim));
        }
    }

    /// What the explorer, Changes and Agents panes share: the card and header, a press
    /// anywhere on the body focusing the pane, `paint` drawing the body, and the dimming of
    /// an unfocused split over it. `paint` is given a painter clipped to the card and the
    /// body's rect: inside the card's padding like a terminal's grid, or with `edge_to_edge`
    /// the whole card below the header. It also hands on what the pane asked for while
    /// painting, straight into `App`'s list of requests.
    fn pane_body(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme, edge_to_edge: bool, paint: impl FnOnce(&mut Self, &Painter, Rect)) {
        let top = self.pane_frame(ui, pane, theme, None);
        let painter = pane_painter(ui, pane);
        // An edge-to-edge body stays inside the card's border, but is pressed up to it.
        let (pressable, content) = if edge_to_edge {
            let below = Rect::from_min_max(Pos2::new(pane.card.left(), top), pane.card.max);
            (below, below.shrink2(Vec2::new(CARD_BORDER, 0.0)))
        } else {
            let padded = self.term_rect_for(pane.card, ui.ctx().pixels_per_point());
            (padded, padded)
        };
        if pressed_in(ui, pressable) {
            self.pending.push(Action::FocusPane(pane.id));
        }
        paint(self, &painter.with_clip_rect(pane.card.shrink(CARD_BORDER)), content);
        self.dim_unfocused(&painter, pane);
    }

    /// A file-explorer pane: the usual card and header, and the listing. It isn't added to
    /// `term_rects`, so terminal mouse handling ignores it.
    fn explorer_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let id = pane.id;
        self.pane_body(ui, pane, theme, false, |app, painter, content| {
            if let Some(b) = app.panes.explorer_mut(id) {
                b.paint(ui, painter, content, id, theme);
                app.pane_requests.extend(b.requests.drain(..).map(|r| (id, PaneRequest::Explorer(r))));
            }
        });
    }

    /// A Changes (git diff) pane: the usual card and header, then the pane's own toolbar,
    /// file list and diff, edge to edge of the card below the header.
    fn diff_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let (id, focused) = (pane.id, pane.focused);
        let size = self.render_font(id);
        self.pane_body(ui, pane, theme, true, |app, painter, content| {
            if let Some(d) = app.panes.diff_mut(id) {
                d.paint_with(crate::git_diff::PaintArgs {
                    ui,
                    painter,
                    rect: content,
                    pane: id,
                    focused,
                    corner: PANE_RADIUS - 1,
                    theme,
                    code_size: size,
                });
                app.pane_requests.extend(d.requests.drain(..).map(|r| (id, PaneRequest::Diff(r))));
            }
        });
    }

    /// An Agents pane: the usual card and header, then the pane's title, filter and agent
    /// cards, edge to edge of the card below the header.
    fn agents_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let (id, focused) = (pane.id, pane.focused);
        self.pane_body(ui, pane, theme, true, |app, painter, content| {
            let viewing = app.viewing(id);
            let shown_note = app.shown_note();
            // A phone has no such key, and little room for splits (an armed Ctrl isn't it).
            let same_tab_key = if crate::platform::SOFT_KEYBOARD { crate::config::SameTabKey::None } else { app.cfg.agents_same_tab_key };
            if let Some(a) = app.panes.agents_mut(id) {
                a.same_tab_key = same_tab_key;
                let args = crate::agents::PaintArgs {
                    pane: id,
                    focused,
                    c: theme,
                    agents: app.agents.tracker.agents(),
                    traffic: &app.agents.traffic,
                    notes: &app.ssh.agent_notes,
                    viewing: &viewing,
                    project_notes: &app.project_notes,
                    open_note: shown_note.as_ref().map(|(d, f)| (d, f.as_str())),
                };
                a.paint(ui, painter, content, args);
                app.pane_requests.extend(a.requests.drain(..).map(|r| (id, PaneRequest::Agents(r))));
            }
        });
    }

    /// A note pane: the usual card and header, then the note's byline and its editor.
    fn note_pane(&mut self, ui: &Ui, pane: &PaneView, theme: &Theme) {
        let (id, focused) = (pane.id, pane.focused);
        self.pane_body(ui, pane, theme, true, |app, painter, content| {
            let back = app.cfg.sidebar();
            let zoom = app.render_font(id) / app.cfg.font_size;
            // Where the round keyboard button shows, it is the focused pane's (`keyboard_target`).
            let round = (app.chrome.soft_keyboard && focused).then(|| crate::app::chrome::keyboard_button::button_rect(app.frame.content_area));
            let ctrl = app.chrome.keyboard_button.ctrl_armed;
            let args = crate::project_notes::pane::NotePaint { pane: id, focused, theme, back, zoom, round, ctrl };
            let action = app.panes.note_mut(id).and_then(|n| n.paint(ui, painter, content, args));
            match action {
                Some(crate::project_notes::pane::NoteAction::Back) => app.pending.push(Action::GoBack),
                Some(crate::project_notes::pane::NoteAction::Menu(style)) => app.open_edit_menu(id, style),
                Some(crate::project_notes::pane::NoteAction::Run(code)) => app.pane_requests.push((id, PaneRequest::RunCode(code))),
                Some(crate::project_notes::pane::NoteAction::Open(url)) => {
                    // A phone's Ctrl+tap uses the Ctrl up, as on a terminal's link.
                    app.chrome.keyboard_button.ctrl_armed = false;
                    (app.input.open_link)(url.as_ref());
                }
                None => {}
            }
        });
    }
}

/// How focused a pane's glass looks: a single pane counts as focused.
pub(super) fn glass_focus(pane: &PaneView) -> f32 {
    if pane.multi { pane.focus } else { 1.0 }
}

/// The painter for one pane, faded while it fades in.
pub(in crate::app::workspace) fn pane_painter(ui: &Ui, pane: &PaneView) -> Painter {
    let mut p = ui.painter().clone();
    p.multiply_opacity(pane.alpha);
    p
}
