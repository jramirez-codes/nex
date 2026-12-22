//! How long a press is held before it means something else: one value per gesture, shared by
//! every touch control that has it (the terminal, the file explorer, the tab strip, pane
//! headers, the keyboard button). All in seconds. `crate::app::press` re-exports this for
//! the file explorer and `ui::motion::hold`.

/// A finger held still this long arms what comes next without changing anything yet: a held
/// tab then drags to reorder instead of swiping the strip (`chrome/tabs.rs`), and a held pane
/// header or Agents card scrolls its long title to be read (`ui::motion::hold`). Short, because the
/// finger is often about to move on and the user is waiting for it.
pub(crate) const HOLD: f64 = 0.35;
/// A finger held still this long on a terminal or a file listing starts selecting there. Longer
/// than [`HOLD`]: it changes the selection, so a slow tap or the start of a scroll mustn't
/// trigger it.
pub(crate) const LONG_PRESS: f64 = 0.45;
/// The longest gap between the taps of a double-tap (and so how long a tap waits).
pub(in crate::app) const DOUBLE_TAP: f64 = 0.3;
/// Holding the keyboard button's joystick: the first repeat comes after this long.
pub(in crate::app) const FIRST_REPEAT: f64 = 0.35;
/// A press held still this long talks (longer than [`DOUBLE_TAP`], so taps keep their meaning).
pub(in crate::app) const HOLD_TO_TALK: f64 = 0.45;
