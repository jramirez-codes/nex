//! The window's tab strip, drawn along the title bar or down the sidebar with the same code.
//! Start with `strip.rs`.
//!
//! - `strip.rs`: drawing each tab, its clicks and drag, and the new-tab button.
//! - `slots.rs`: where the tabs sit this frame.
//! - `scroll.rs`: the title-bar tabs' sideways scroll on phones.
//! - `icon.rs`: a tab's icon or deck; moving tiles redraw a few times a second.
//! - `attention.rs`: what asks for the user. Attention marks pulse only while the window is
//!   focused, settle to a still dot after [`ATTENTION_CYCLES`](attention::ATTENTION_CYCLES) pulses, and pulse again when
//!   something new asks for the user ([`AttentionSources`]).
//! - `ghosts.rs`: closed tabs folding away.
//!
//! The strip's state between frames ([`TabStrip`]) is here.

mod attention;
mod ghosts;
mod icon;
mod scroll;
mod slots;
mod strip;

use std::collections::HashMap;

use egui::{Color32, Rect};

use crate::agents::model::AgentKey;
use crate::agents::notify;
use crate::app::animation::tab_close::{TabDrawn, TabGhost};
use crate::ui::glide::Glide;
use crate::ui::theme::white_alpha;

pub(in crate::app::chrome) use attention::attention_phase;
/// Named from outside this folder only by `app`'s tests.
#[cfg(test)]
pub(in crate::app) use attention::{ATTENTION_CYCLES, ATTENTION_PULSE};
pub(in crate::app) use attention::{Asking, AttentionSources};
pub(in crate::app) use scroll::TabScroll;
/// The rest of `app` holds one without naming it.
#[allow(unused_imports)]
pub(in crate::app) use slots::TabSlots;

const TAB_HEIGHT: f32 = 30.0;
/// Padding between the tab track's edge and the tabs inside it.
pub(in crate::app) const TRACK_PAD: f32 = 3.0;
const MIN_TAB_WIDTH: f32 = 80.0;
const MAX_TAB_WIDTH: f32 = 232.0;
const TAB_HOVER: Color32 = white_alpha(10);
const TAB_SEPARATOR: Color32 = white_alpha(24);
/// Corner radius of a tab, its hover tint and its drop hints.
const TAB_ROUNDING: u8 = 8;
/// Size of a title-bar tab's title.
const TITLE_SIZE: f32 = 13.5;
/// Width over which a title too long for its tab fades out.
const TITLE_FADE: f32 = 26.0;
/// Space a title-bar tab keeps at its right end when no × shows.
const TAB_END_PAD: f32 = 10.0;

/// The tab strip (title bar or sidebar) between frames: where each tab was drawn, the
/// active-tab pill and closing tabs animating, and the Files tab's dog. Kept by `App` as `chrome.strip`.
pub(in crate::app) struct TabStrip {
    /// Animated position of the active-tab highlight, in tab slots.
    pub(in crate::app) pill_glide: Glide,
    /// Where each title-bar tab was drawn last frame, by tab uid (closes start from there).
    pub(in crate::app) tab_rects: HashMap<u64, TabDrawn>,
    /// Closed tabs still folding away.
    pub(in crate::app) tab_ghosts: Vec<TabGhost>,
    /// Where the Files tab (the directory label, or the sidebar tile) was drawn this frame.
    pub(in crate::app) files_rect: Option<Rect>,
    /// Where the Files tab's dog is in its intro, as the time the intro would have started
    /// (set at launch; moved so the blep plays each time Files is shown), and whether Files
    /// was showing last frame.
    pub(in crate::app) dog_wake: Option<f64>,
    pub(in crate::app) dog_was_active: bool,
    /// Where the Files tab's dog was drawn this frame (the connect handoff's dog glides there).
    pub(in crate::app) dog_rect: Option<Rect>,
    /// Where each visible tab was drawn this frame (title bar or sidebar), by tab uid: where
    /// a dragged pane can be dropped into another tab.
    pub(in crate::app) tab_hits: Vec<(u64, Rect)>,
    /// The title bar or sidebar this frame: dropping a pane on its empty space gives the
    /// pane a tab of its own.
    pub(in crate::app) strip_rect: Option<Rect>,
    /// The title-bar tabs' sideways scroll, on phones.
    pub(in crate::app) scroll: TabScroll,
    /// What the Agents tab's badge showed last (it keeps showing it while it fades out).
    pub(in crate::app) badge: Option<notify::Badge>,
    /// What asks for the user in each tab (its panes that rang or have an agent wanting
    /// them), by tab uid: its attention dot pulses again when something new asks.
    pub(in crate::app) tab_attention: HashMap<u64, AttentionSources<Asking>>,
    /// The agents that need the user, for the Agents tab's badge in the same way.
    pub(in crate::app) badge_attention: AttentionSources<AgentKey>,
}
