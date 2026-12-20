//! Everything that differs between operating systems, behind one small API.
//!
//! The rest of nex never checks `target_os`, reads `/proc`, runs OS commands or uses
//! `std::os::*`: it calls `crate::platform::…`. Each OS has a backend folder exposing the same
//! items, and this file picks one. Porting to a new OS means adding a folder; the compiler
//! lists anything it is missing.
//!
//! ```text
//! platform/
//!   mod.rs        this file: the shared types and the backend switch
//!   unix.rs       POSIX pieces shared by Linux, macOS and Android (paths, symlinks, shell quoting)
//!   fontdb.rs     font lookup by scanning font folders (macOS, Windows, Android)
//!   downloads.rs  the Downloads folder on desktops (XDG user dirs on Linux), for the explorer's downloads
//!   no_dnd.rs     drag-and-drop stub for OSes where winit already handles it
//!   no_watch.rs   folder-watching stub (explorers re-read their folder every few seconds)
//!   phone.rs      stubs shared by Android and iOS: the thin client's missing local processes,
//!                 apps and window
//!   desktop.rs    stubs shared by Linux, macOS and Windows: no soft keyboard, haptics, mic
//!                 prompt or system bars
//!   winit_app.rs  eframe's winit app on nex's own event loop, noting paste keys
//!   bundled.rs    the `nex-host` builds compiled into the phone apps ([`bundled_nex_host`])
//!   autospace.rs  the space typed after a glided (swiped) word (`AutoSpace`, Android)
//!   text_edit.rs  a text field's change as Backspaces and typing (`edit_between`, iOS)
//!   pasted_image.rs  an image pasted on a phone ([`PastedImage`]) and its name on the host
//!   linux/        mod.rs · proc.rs (/proc) · fonts.rs (fontconfig) · dnd/ (Wayland) · watch.rs (inotify)
//!                 · file_manager/ (D-Bus FileManager1) · apps.rs (Open With, desktop entries)
//!                 · clipboard.rs · memory.rs (glibc arenas, malloc_trim)
//!   macos/        mod.rs · proc.rs (libproc) · memory.rs (malloc pressure relief)
//!                 · apps.rs (Open With) · clipboard.rs · launch.rs (started from nex.app)
//!                 · menu.rs (app menu) · window.rs (traffic lights, title) · links.rs (`nex://`)
//!   windows/      mod.rs · proc.rs (not yet implemented)
//!   android/      mod.rs (app folders, no local shells: a thin client to ssh hosts)
//!   ios/          mod.rs (the same thin client) · screen.rs (safe area, keyboard frame)
//!                 · keyboard.rs (the view the keyboard types into) · clipboard.rs · haptics.rs
//!                 · mic.rs (permission, audio session)
//! ```
//!
//! Every backend's `mod.rs` provides:
//!
//! | Item | What it is |
//! |---|---|
//! | `SHORTCUTS` | which [`ShortcutStyle`] the keymap uses |
//! | `WINDOW` | the [`WindowDefaults`] for the window and its title bar |
//! | `SOFT_KEYBOARD` | typing goes through an on-screen keyboard, shown while a terminal has focus |
//! | `SYSTEM_BACK` | the OS has a Back button or gesture (Android), which nex sees as `Key::BrowserBack`: it closes what Escape would, else goes back a tab |
//! | `LOCAL_SHELLS` | whether panes can run shells on this machine (not on Android: every pane works on an ssh host) |
//! | `REMOTE_PANES` | whether panes can run on a `nex-host` session on an ssh host, and the explorer and diffs follow a pane there (they need a unix socket pair and shell: not on Windows) |
//! | `LOGIN_SHELL` | terminals start the user's shell as a login shell (`-l`, macOS) |
//! | `SMALL_SCREEN` | a phone's screen: settings default to their compact forms (the Agents tab as an icon) |
//! | `FALLBACK_FAMILIES` | system fonts tried for glyphs the grid font lacks |
//! | `proc_info(pid)` | a shell's foreground process name, arguments and cwd ([`ProcInfo`]) |
//! | `foreground_job(pid)` | just [`ProcInfo::job`], cheaply: whether the foreground process changed |
//! | `process_start(pid)` | when a process started, as Claude Code's session file records it |
//! | `content_rect_px()` | the part of the window system bars leave free (Android: the window covers the whole screen) |
//! | `typed_text()` / `sync_soft_keyboard(ctx)` / `soft_keyboard_visible()` / `haptic(kind)` | text the on-screen keyboard typed or pasted, showing or hiding it, whether it's up, and haptic feedback |
//! | `listen_for_links()` | start taking the `nex://` links the OS opens nex with, once, before the event loop runs (macOS: Apple Events, `macos/links.rs`; the phones do it in their setup; a no-op elsewhere) |
//! | `opened_links(ctx)` | `nex://` links the OS opened nex with since last asked, oldest first, as text for `crate::link` (Android, iOS and macOS; on Linux and Windows only those fed in with the hidden `--link-feed=PATH`, `desktop.rs`); `ctx` is repainted when one arrives |
//! | `clipboard_text()` / `mirror_copies(ctx)` | the system clipboard where egui has none (Android): pasting into text fields, and copies mirrored to it |
//! | `clipboard_files()` | an image or copied files on the clipboard ([`ClipboardFiles`]), where `Dnd` can't read it |
//! | `clipboard_has_image()` / `clipboard_image()` | whether the phone's clipboard holds an image, cheaply, and reading it ([`PastedImage`]) off the UI thread (Android and iOS; none elsewhere) |
//! | `pty_options(..)` / `pty_pid(..)` | build the PTY options, read the child's pid |
//! | `shell_env()` | variables the shell needs but may not inherit (`LANG` on macOS) |
//! | `opened_from_desktop()` | started by Finder / a launcher rather than a shell |
//! | `open_uri(uri)` | open a link or file with the desktop's default app |
//! | `notify(title, body)` | a system notification, in the background (Linux: `notify-send`; macOS: `osascript`; a no-op on Windows, Android and iOS) |
//! | `file_manager_service(window_args)` | `nex --file-manager-service`: show files for other apps (Linux: D-Bus `FileManager1`) |
//! | `apps_for(path)` / `open_with(app, path)` | the explorer's "Open With" list ([`AppChoice`]) |
//! | `mime_type(path)` | a file's MIME type, for Properties |
//! | `file_mode(meta)` / `is_executable(meta)` / `owner_names(meta)` | permission bits and owner |
//! | `format_local_time(t)` | a timestamp as local `YYYY-MM-DD HH:MM` |
//! | `config_dir()` / `state_dir()` / `home_dir()` / `hostname()` | where things are (settings; the saved session), who we are |
//! | `create_private_dir(path)` / `private_file_options()` | a folder (and its parents) only this user can open, and `OpenOptions` making a file only this user can read (0700 / 0600 on unix; plain elsewhere) |
//! | `FileLock` / `lock_file(path)` | an exclusive advisory lock on a file, held until dropped ([`LockFailed`]) |
//! | `symlink(src, dst)` / `shell_quote(path)` | file explorer helpers |
//! | `find_font(..)` / `nerd_mono_families()` | system font lookup ([`FontFace`]) |
//! | `Dnd` | drag and drop with other apps, where winit doesn't do it |
//! | `DirWatch` / `on_dir_change(f)` | being told when a folder's contents change, and which folders (`None`: can't tell) |
//! | `tune_allocator()` / `trim_heap()` | allocator setup at launch; return freed heap to the OS |
//! | `MIC_PERMISSION_HINT` | where to allow microphone access, after the OS refused it |
//! | `mic_allowed()` / `ask_mic()` | whether nex may record from the microphone, and asking the user (phones; desktops ask when the mic opens) |
//! | `prepare_mic()` | get the OS ready to record, just before the mic opens (iOS: the audio session; [`MicRefused`]) |
//! | `set_backdrop(ctx, frame, on)` / `backdrop_blurred(ctx)` | blurring what is behind the window, and whether it is |
//! | `downloads_dir()` / `DOWNLOADS_NAME` | where the explorer saves a file downloaded from an ssh host, and what the user calls it: the user's Downloads on desktops (`downloads.rs`), the phone's on Android (`android/downloads.rs`), the app's Documents on iOS (shown in the Files app) |
//! | `app_icon()` | the window icon, where the OS takes it from the window |
//! | `set_window_title(..)` / `align_window_buttons(..)` | the window title; centering native title-bar buttons (macOS) |
//!
//! Shared by every OS, defined in this folder rather than per backend:
//!
//! | Item | What it is |
//! |---|---|
//! | `WinitApp` / `vsync(..)` | eframe on nex's own winit event loop (`winit_app.rs`) |
//! | `paste_key_pressed(..)` / `take_paste_key()` | the paste shortcut, noted by `winit_app.rs` before egui sees it |
//! | `bundled_nex_host(triple)` | the `nex-host` build compiled into the app (phones; `None` elsewhere), from `bundled.rs` |
//! | `save_image(bytes, prefix, ext)` | image bytes saved to a fresh temp folder as `<prefix>-<local time>.<ext>`, to upload (`pasted_image.rs`) |
//! | `gl_context(cc)` | eframe's GL context for `egui_glass::install` (none on iOS: wgpu) |
//!
//! The `const _` pins below enforce the backend table: a backend that lacks an item, or changes
//! its signature, fails to compile on its own target.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(unix)]
mod unix;

#[cfg(not(target_os = "linux"))]
mod fontdb;
#[cfg(not(target_os = "linux"))]
mod no_dnd;
#[cfg(not(target_os = "linux"))]
mod no_watch;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod downloads;

#[cfg(any(target_os = "android", target_os = "ios"))]
mod phone;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop;

mod winit_app;
pub use winit_app::{WinitApp, vsync};

mod bundled;
pub use bundled::bundled_nex_host;

mod pasted_image;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub use pasted_image::{MAX_IMAGE_BYTES, image_file_name};
pub use pasted_image::{PastedImage, save_image};

#[cfg(any(target_os = "android", test))]
mod autospace;
#[cfg(target_os = "android")]
pub use autospace::AutoSpace;

#[cfg(any(target_os = "ios", test))]
mod text_edit;
#[cfg(target_os = "ios")]
pub use text_edit::edit_between;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as backend;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as backend;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as backend;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android as backend;

#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
use ios as backend;

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows", target_os = "android", target_os = "ios")))]
compile_error!("nex has no platform backend for this OS yet: add one under src/platform/");

pub use backend::*;

// The backend contract: every item of the table above, with its signature. A backend that
// lacks one, or changes its type, fails to compile on its own target.
const _: ShortcutStyle = backend::SHORTCUTS;
const _: WindowDefaults = backend::WINDOW;
const _: bool = backend::SOFT_KEYBOARD;
const _: bool = backend::SYSTEM_BACK;
const _: bool = backend::LOCAL_SHELLS;
const _: bool = backend::REMOTE_PANES;
const _: bool = backend::LOGIN_SHELL;
const _: bool = backend::SMALL_SCREEN;
const _: &[&str] = backend::FALLBACK_FAMILIES;
const _: fn(u32) -> ProcInfo = backend::proc_info;
const _: fn(u32) -> Option<u32> = backend::foreground_job;
const _: fn(u32) -> Option<String> = backend::process_start;
const _: fn() -> Option<[f32; 4]> = backend::content_rect_px;
const _: fn() -> Vec<Typed> = backend::typed_text;
const _: fn(&egui::Context) = backend::sync_soft_keyboard;
const _: fn() -> Option<bool> = backend::soft_keyboard_visible;
const _: fn() = backend::listen_for_links;
const _: fn(&egui::Context) -> Vec<String> = backend::opened_links;
const _: fn(Haptic) = backend::haptic;
const _: fn() -> Option<String> = backend::clipboard_text;
const _: fn(&egui::Context) = backend::mirror_copies;
const _: fn() -> Option<ClipboardFiles> = backend::clipboard_files;
const _: fn() -> bool = backend::clipboard_has_image;
const _: fn() -> Result<Option<PastedImage>, String> = backend::clipboard_image;
const _: fn(Option<alacritty_terminal::tty::Shell>, Option<PathBuf>, std::collections::HashMap<String, String>) -> alacritty_terminal::tty::Options =
    backend::pty_options;
const _: fn(&alacritty_terminal::tty::Pty) -> u32 = backend::pty_pid;
const _: fn() -> Vec<(String, String)> = backend::shell_env;
const _: fn() -> bool = backend::opened_from_desktop;
const _: fn(&std::ffi::OsStr) = backend::open_uri;
const _: fn(&str, &str) = backend::notify;
const _: fn(&[String]) -> Result<(), String> = backend::file_manager_service;
const _: fn(&Path) -> Vec<AppChoice> = backend::apps_for;
const _: fn(&AppChoice, &Path) = backend::open_with;
const _: fn(&Path) -> Option<String> = backend::mime_type;
const _: fn(&Metadata) -> Option<u32> = backend::file_mode;
const _: fn(&Metadata) -> bool = backend::is_executable;
const _: fn(&Metadata) -> Option<(String, String)> = backend::owner_names;
const _: fn(SystemTime) -> Option<String> = backend::format_local_time;
const _: fn() -> Option<PathBuf> = backend::config_dir;
const _: fn() -> Option<PathBuf> = backend::state_dir;
const _: fn() -> Option<PathBuf> = backend::home_dir;
const _: fn() -> String = backend::hostname;
const _: fn(&Path) -> std::io::Result<()> = backend::create_private_dir;
const _: fn() -> std::fs::OpenOptions = backend::private_file_options;
const _: fn(&Path) -> Result<backend::FileLock, LockFailed> = backend::lock_file;
const _: fn(&Path, &Path) -> std::io::Result<()> = backend::symlink;
const _: fn(&Path) -> String = backend::shell_quote;
const _: fn(Family<'_>, Weight, bool) -> Option<FontFace> = backend::find_font;
const _: fn() -> Vec<String> = backend::nerd_mono_families;
const _: fn(&eframe::CreationContext<'_>) -> Option<backend::Dnd> = backend::Dnd::new;
const _: fn() = backend::Dnd::note_paste_key;
const _: fn(&mut backend::Dnd, &[PathBuf], egui::Pos2, Option<DragImage>) -> bool = backend::Dnd::start_drag;
const _: fn(&backend::Dnd) = backend::Dnd::focus_window;
const _: fn(&backend::Dnd) -> bool = backend::Dnd::drop_moves;
const _: fn(&Path) -> Option<backend::DirWatch> = backend::DirWatch::new;
const _: fn() = backend::tune_allocator;
const _: fn() = backend::trim_heap;
const _: &str = backend::MIC_PERMISSION_HINT;
const _: fn() -> bool = backend::mic_allowed;
const _: fn() = backend::ask_mic;
const _: fn() -> Result<(), MicRefused> = backend::prepare_mic;
const _: fn() -> Option<egui::IconData> = backend::app_icon;
const _: fn(&egui::Context, &eframe::Frame, &str, Option<f32>) = backend::set_window_title;
const _: fn(&eframe::Frame, f32) = backend::align_window_buttons;
const _: fn(&egui::Context, &eframe::Frame, bool) = backend::set_backdrop;
const _: fn(&egui::Context) -> bool = backend::backdrop_blurred;
const _: &str = backend::DOWNLOADS_NAME;
const _: fn() -> Option<PathBuf> = backend::downloads_dir;

/// The backend items that can't be fn pointers: generic ones, and `Dnd::clipboard_files`,
/// which takes `&mut self` on Linux and `&self` elsewhere. `Dnd::prepare` is left unpinned:
/// each backend bounds its argument differently.
#[allow(dead_code)] // never called: it only has to compile
fn generic_contract(dnd: &mut backend::Dnd, ctx: &egui::Context, raw: &mut egui::RawInput) {
    backend::on_dir_change(|_| {});
    dnd.feed(ctx, raw, || false);
    let _: Option<ClipboardFiles> = dnd.clipboard_files();
}

/// eframe's GL context, for Liquid Glass (`egui_glass::install`); none on iOS, where eframe
/// draws with wgpu.
#[cfg(not(target_os = "ios"))]
pub fn gl_context(cc: &eframe::CreationContext<'_>) -> Option<egui_glass::Gl> {
    cc.gl.clone()
}

#[cfg(target_os = "ios")]
pub fn gl_context(_cc: &eframe::CreationContext<'_>) -> Option<egui_glass::Gl> {
    None
}

/// `$XDG_STATE_HOME/nex` when that is an absolute path (a relative one is invalid per the XDG
/// spec), else `<home>/.local/state/nex`: `state_dir()` everywhere but macOS.
fn xdg_state_dir(xdg_state: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = match xdg_state.filter(|p| p.is_absolute()) {
        Some(p) => p,
        None => home?.join(".local").join("state"),
    };
    Some(base.join("nex"))
}

/// `pty` with its output scanned for OSC 7 directories, notifications and agent tags (see
/// `terminal::osc7`). Unix reads a second handle on the pty; elsewhere there's none to read,
/// so `pty` runs as it is and the slots stay empty.
#[cfg(unix)]
pub fn scan_pty(
    pty: alacritty_terminal::tty::Pty,
    slot: crate::terminal::osc7::Slot,
    alert: crate::terminal::osc7::Alert,
    agent: crate::terminal::osc7::AgentSlot,
) -> std::io::Result<crate::terminal::osc7::ScanPty> {
    crate::terminal::osc7::ScanPty::new(pty, slot, alert, agent)
}

#[cfg(not(unix))]
pub fn scan_pty(
    pty: alacritty_terminal::tty::Pty,
    _slot: crate::terminal::osc7::Slot,
    _alert: crate::terminal::osc7::Alert,
    _agent: crate::terminal::osc7::AgentSlot,
) -> std::io::Result<alacritty_terminal::tty::Pty> {
    Ok(pty)
}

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

/// Why the OS couldn't be made ready to record ([`prepare_mic`]).
#[derive(Debug)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub enum MicRefused {
    /// The user said no (or turned it off in Settings).
    Denied,
    Failed(String),
}

/// Why [`lock_file`] didn't take its lock.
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

/// The last paste key (Ctrl+V / Cmd+V, with or without Shift) seen by the window, for the
/// app to notice a paste that egui made no `Paste` event for (the clipboard held no text).
/// 0: none, 1: without Shift, 2: with Shift.
static PASTE_KEY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// A paste key went down (see `winit_app`).
pub fn paste_key_pressed(shift: bool) {
    PASTE_KEY.store(if shift { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a paste key went down since the last call, and if so whether Shift was held.
pub fn take_paste_key() -> Option<bool> {
    match PASTE_KEY.swap(0, std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        n => Some(n == 2),
    }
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
    /// the window gets an alpha channel for it. The blur behind it is [`set_backdrop`] and
    /// [`backdrop_blurred`].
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

/// `NEX_DEBUG_DND=1` logs each step of a drag between windows to stderr.
pub fn dnd_log(args: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("NEX_DEBUG_DND").is_some()) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        eprintln!("nex dnd {} {}.{:03}: {args}", std::process::id(), t.as_secs() % 100, t.subsec_millis());
    }
}

/// A picture of what is being dragged, for the OS to show under the pointer once a drag
/// leaves the window (where nex can no longer draw it). Only the Linux backend hands it to
/// the OS so far; elsewhere it is built and dropped.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct DragImage {
    /// Premultiplied RGBA, row by row.
    pub pixels: Vec<[u8; 4]>,
    /// Width and height in pixels.
    pub size: [usize; 2],
    /// Pixels per logical pixel of the window (a Wayland buffer scale).
    pub scale: i32,
    /// Where the pointer is on the image, in logical pixels from its top-left corner.
    pub hotspot: [i32; 2],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_state_dir_honors_xdg_state_home() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(xdg_state_dir(Some("/st".into()), home.clone()), Some(PathBuf::from("/st/nex")));
        assert_eq!(xdg_state_dir(None, home.clone()), Some(PathBuf::from("/home/u/.local/state/nex")));
        // A relative XDG_STATE_HOME is invalid per the spec and ignored.
        assert_eq!(xdg_state_dir(Some("rel".into()), home), Some(PathBuf::from("/home/u/.local/state/nex")));
        assert_eq!(xdg_state_dir(None, None), None);
    }

    #[test]
    fn private_dir_and_file_are_this_users_only() {
        let dir = std::env::temp_dir().join(format!("nex-private-test-{}", std::process::id()));
        let inner = dir.join("a").join("b");
        create_private_dir(&inner).unwrap();
        create_private_dir(&inner).unwrap(); // already there: fine
        let file = inner.join("f");
        private_file_options().write(true).create(true).truncate(true).open(&file).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&inner).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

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
