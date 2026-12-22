//! The types the backends and the rest of nex talk in: what a backend's functions take and return,
//! and its `SHORTCUTS` and `WINDOW` settings.

use std::path::PathBuf;

use crate::platform::PastedImage;

/// Text the on-screen keyboard sent outside of key events.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub enum Typed {
    /// Typed (a key, a glided word, a suggestion): first `delete` characters are taken back
    /// with Backspace (the keyboard changed its mind about a word it's still composing), then
    /// `text` goes in as if typed.
    Text { delete: usize, text: String },
    /// Several characters committed at once from the keyboard's clipboard: a paste.
    Paste(String),
    /// An image the keyboard committed (Gboard's suggestion of a just-copied screenshot):
    /// pasted into a terminal pane by uploading it to the pane's host (Android).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Image(PastedImage),
    /// The keyboard committed an image that couldn't be read: why, for a toast (Android).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    ImageFailed(String),
    /// Return, where the keyboard types it as text rather than a key event (iOS).
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    Enter,
}

/// A touch of haptic feedback, for controls that should feel physical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    /// A tap on a button.
    Tap,
    /// One step of a continuous control (each arrow the joystick sends).
    Tick,
    /// A mode switched on (Ctrl armed).
    Confirm,
    /// A mode used up or switched off.
    Release,
}

/// Why the OS couldn't be made ready to record ([`prepare_mic`](crate::platform::prepare_mic)).
#[derive(Debug)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub enum MicRefused {
    /// The user said no (or turned it off in Settings).
    Denied,
    Failed(String),
}

/// Why [`lock_file`](crate::platform::lock_file) didn't take its lock.
#[derive(Debug)]
#[cfg_attr(not(unix), allow(dead_code))] // Windows grants every lock
pub enum LockFailed {
    /// Another process holds it.
    Held,
    /// The lock file (or its folder) couldn't be created or opened.
    Open(std::io::Error),
    /// The file opened but locking it failed for another reason.
    Lock(std::io::Error),
}

/// What a terminal's shell is running right now, for pane headers and new-pane cwd.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcInfo {
    /// Name of the foreground process (`zsh`, `nvim`, `node`).
    pub name: Option<String>,
    /// Its working directory.
    pub cwd: Option<PathBuf>,
    /// Its command line (`ssh -p 2222 user@host`), empty where the OS doesn't say.
    pub argv: Vec<String>,
    /// The foreground job's pid when it is something other than the shell itself (`node`
    /// started from the prompt); `None` while the shell is at its prompt.
    pub job: Option<u32>,
}

/// What the clipboard holds that isn't text: copied files, or an image (as PNG).
/// Windows and Android have no backend that reads these yet, so nothing constructs them there.
#[cfg_attr(any(windows, target_os = "android", target_os = "ios"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardFiles {
    Paths(Vec<PathBuf>),
    Png(Vec<u8>),
}

/// An app offered in the explorer's "Open With" menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppChoice {
    pub name: String,
    /// What starts it: a desktop entry's `Exec=` line (Linux) or the app bundle (macOS).
    pub command: String,
    /// The desktop's default app for the file's type.
    pub default: bool,
}

/// A font file found on the system (`index` picks a face inside a `.ttc` collection).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFace {
    pub path: PathBuf,
    pub index: u32,
}

/// A font family to look up: one by name, or the system's default of a kind.
#[derive(Clone, Copy, Debug)]
pub enum Family<'a> {
    Named(&'a str),
    Monospace,
    SansSerif,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

/// How keyboard shortcuts and modifier keys behave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutStyle {
    /// Linux / Windows: Ctrl+Shift chords for app actions, Ctrl+C reaches the shell, Alt
    /// prefixes ESC, and Ctrl copies instead of moving while dragging files.
    Ctrl,
    /// macOS: Cmd chords for app actions, Option types composed characters, and Option
    /// copies while dragging files (as in Finder).
    // Elsewhere only the keymap tests use it.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Cmd,
}

impl ShortcutStyle {
    /// The key app shortcuts are built on, as shown in tooltips.
    pub fn primary_key_name(self) -> &'static str {
        match self {
            ShortcutStyle::Ctrl => "Ctrl",
            ShortcutStyle::Cmd => "Cmd",
        }
    }

    pub fn alt_key_name(self) -> &'static str {
        match self {
            ShortcutStyle::Ctrl => "Alt",
            ShortcutStyle::Cmd => "Option",
        }
    }

    /// Alt/Option + key sends ESC + key to the shell (the "meta" convention).
    pub fn alt_sends_esc(self) -> bool {
        self == ShortcutStyle::Ctrl
    }

    /// The modifier held while dragging files that means "copy" rather than "move".
    pub fn copy_drag(self, mods: &egui::Modifiers) -> bool {
        match self {
            ShortcutStyle::Ctrl => mods.ctrl,
            ShortcutStyle::Cmd => mods.alt,
        }
    }
}

/// Window chrome defaults (each can still be changed in the config).
#[derive(Clone, Copy, Debug)]
pub struct WindowDefaults {
    /// Ask the OS for its window decorations.
    pub decorations: bool,
    /// Draw nex's own close / minimize / maximize buttons.
    pub controls: bool,
    /// With decorations on, the OS draws its buttons over nex's title bar (macOS traffic
    /// lights), and the tabs start this far from the left edge to clear them.
    pub titlebar_inset: f32,
    /// The smallest the window may be made, in points.
    pub min_size: [f32; 2],
    /// Ask for a window with an alpha channel (for `background-opacity`).
    pub transparent: bool,
    /// The OS can show its wallpaper through the window (`background-style = wallpaper`):
    /// the window gets an alpha channel for it. The blur behind it is [`set_backdrop`](crate::platform::set_backdrop) and
    /// [`backdrop_blurred`](crate::platform::backdrop_blurred).
    pub wallpaper: bool,
    /// Title-bar tabs keep one width (two and a half to a screen) and the strip swipes sideways,
    /// rather than shrinking to fit (phones).
    pub scroll_tabs: bool,
}

impl WindowDefaults {
    /// The OS draws its window buttons on top of nex's title bar (instead of a title bar of its own).
    pub fn overlays_titlebar(&self) -> bool {
        self.titlebar_inset > 0.0
    }

    /// The window is the whole screen (phones): no OS decorations and no window buttons, so it
    /// has no edge of its own to round or outline.
    pub fn fills_screen(&self) -> bool {
        !self.decorations && !self.controls
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_without_decorations_or_buttons_fills_the_screen() {
        let phone = WindowDefaults {
            decorations: false,
            controls: false,
            titlebar_inset: 0.0,
            min_size: [0.0; 2],
            transparent: false,
            wallpaper: true,
            scroll_tabs: true,
        };
        assert!(phone.fills_screen());
        assert!(!WindowDefaults { controls: true, ..phone }.fills_screen(), "Linux and Windows draw their own buttons");
        assert!(!WindowDefaults { decorations: true, ..phone }.fills_screen(), "macOS has OS decorations");
    }
}
