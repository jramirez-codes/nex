//! The keys that move around a pane's list (Agents, Changes, the explorer), so every pane
//! reads them the same way: arrows (and vi's h j k l), Page Up / Down, Home / End, Enter and
//! Escape. With Ctrl, Alt or Cmd held a key is a shortcut, never navigation; Shift is allowed
//! (Shift+Down still moves down).

#![allow(dead_code)] // TEMP(run U): until the panes use it; removed when the parts are merged.

use egui::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    /// Enter: open or jump to what's selected.
    Activate,
    /// Escape: go back out.
    Back,
}

impl NavKey {
    /// `key` as navigation, the arrows also as h j k l; `None` for any other key, or with
    /// Ctrl, Alt or Cmd held.
    pub fn from(key: Key, mods: Modifiers) -> Option<NavKey> {
        match key {
            Key::H => Self::arrows(Key::ArrowLeft, mods),
            Key::J => Self::arrows(Key::ArrowDown, mods),
            Key::K => Self::arrows(Key::ArrowUp, mods),
            Key::L => Self::arrows(Key::ArrowRight, mods),
            _ => Self::arrows(key, mods),
        }
    }

    /// Like [`NavKey::from`] without h j k l, for a pane where letters type (the explorer's
    /// type-to-find).
    pub fn arrows(key: Key, mods: Modifiers) -> Option<NavKey> {
        if mods.ctrl || mods.alt || mods.command || mods.mac_cmd {
            return None;
        }
        Some(match key {
            Key::ArrowUp => NavKey::Up,
            Key::ArrowDown => NavKey::Down,
            Key::ArrowLeft => NavKey::Left,
            Key::ArrowRight => NavKey::Right,
            Key::PageUp => NavKey::PageUp,
            Key::PageDown => NavKey::PageDown,
            Key::Home => NavKey::Home,
            Key::End => NavKey::End,
            Key::Enter => NavKey::Activate,
            Key::Escape => NavKey::Back,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;

    #[test]
    fn arrows_and_vi_keys() {
        assert_eq!(NavKey::from(Key::ArrowUp, NONE), Some(NavKey::Up));
        assert_eq!(NavKey::from(Key::K, NONE), Some(NavKey::Up));
        assert_eq!(NavKey::from(Key::J, NONE), Some(NavKey::Down));
        assert_eq!(NavKey::from(Key::H, NONE), Some(NavKey::Left));
        assert_eq!(NavKey::from(Key::L, NONE), Some(NavKey::Right));
        assert_eq!(NavKey::from(Key::PageDown, NONE), Some(NavKey::PageDown));
        assert_eq!(NavKey::from(Key::End, NONE), Some(NavKey::End));
        assert_eq!(NavKey::from(Key::Enter, NONE), Some(NavKey::Activate));
        assert_eq!(NavKey::from(Key::Escape, NONE), Some(NavKey::Back));
        assert_eq!(NavKey::from(Key::Space, NONE), None);
        assert_eq!(NavKey::from(Key::G, NONE), None);
    }

    #[test]
    fn letters_dont_navigate_where_they_type() {
        assert_eq!(NavKey::arrows(Key::J, NONE), None);
        assert_eq!(NavKey::arrows(Key::ArrowDown, NONE), Some(NavKey::Down));
    }

    #[test]
    fn shortcuts_are_not_navigation_but_shift_is() {
        for mods in [Modifiers::CTRL, Modifiers::ALT, Modifiers::COMMAND, Modifiers::MAC_CMD] {
            assert_eq!(NavKey::from(Key::ArrowDown, mods), None, "{mods:?}");
            assert_eq!(NavKey::from(Key::J, mods), None, "{mods:?}");
        }
        assert_eq!(NavKey::from(Key::ArrowDown, Modifiers::SHIFT), Some(NavKey::Down));
    }
}
