//! Motion: panes sliding in and out, tabs closing, the tab-switch transitions, the connect
//! screen handing over to the workspace (`handoff.rs`), and agent panes' header titles
//! rolling over when they change (`title_roll.rs`), and a header's long title scrolling
//! sideways while it's held (`title_scroll.rs`).

pub(super) mod handoff;
pub(super) mod pane_motion;
pub(super) mod sticky_glide;
pub(super) mod tab_close;
pub(super) mod tab_switch;
pub(super) mod title_roll;
pub(super) mod title_scroll;
pub(super) mod transition;

use std::collections::HashMap;

use crate::pane::PaneId;

/// Motion that spans panes and tabs, kept between frames. Kept by `App` as `anim`.
#[derive(Default)]
pub(in crate::app) struct Animations {
    /// The tab-switch transition (`tab-animation`): the old tab's panes giving way to the new.
    pub(in crate::app) switch: tab_switch::TabSwitch,
    /// Each pinned card gliding from where the last tab had it to where this one does.
    pub(in crate::app) sticky_glide: HashMap<PaneId, sticky_glide::StickyGlide>,
    /// Agent panes' header titles rolling over when they change (`animation/title_roll.rs`).
    pub(in crate::app) title_rolls: title_roll::TitleRolls,
    /// A header's long title scrolling sideways while it's held (`animation/title_scroll.rs`).
    pub(in crate::app) title_scroll: title_scroll::TitleScroll,
    /// The connect screen handing over to the panes, while it plays (`animation/handoff.rs`).
    pub(in crate::app) handoff: Option<handoff::Handoff>,
}
