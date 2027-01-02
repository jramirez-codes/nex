//! Everything that differs between operating systems, behind one small API.
//!
//! The rest of nex never checks `target_os`, reads `/proc`, runs OS commands or uses
//! `std::os::*`: it calls `crate::platform::…`. Each OS has a backend folder exposing the same
//! items, and this file picks one. Porting to a new OS means adding a folder; the compiler
//! lists anything it is missing.
//!
//! ```text
//! platform/
//!   mod.rs        this file: the map, and the switch that picks the backend
//!   types.rs      the types backends take and return ([`ProcInfo`], [`Typed`], [`WindowDefaults`], …)
//!   contract.rs   every item a backend must provide, checked at compile time
//!   unix.rs       POSIX pieces shared by Linux, macOS and Android (paths, symlinks, shell quoting)
//!   pty.rs        reading what a terminal's program tells nex through its pty
//!   drag.rs       the picture and debug log of a drag between windows
//!   event_loop/   eframe's winit app on nex's own event loop, the paste key it sees, its GL context
//!   files/        the Downloads folder, the state folder, images pasted on a phone
//!                 ([`PastedImage`]), and the `nex-host` builds in the phone apps
//!   text/         font lookup by scanning font folders, and text typed on a phone's keyboard
//!   stubs/        what backends re-export for the things their OS doesn't have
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
//! New here? Read the table below, then `linux/mod.rs`, the fullest backend.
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
//! | `LOCAL_AGENTS` | whether this machine can have a `nex-host` daemon the Agents pane watches (not on Windows or a phone) |
//! | `LOGIN_SHELL` | terminals start the user's shell as a login shell (`-l`, macOS) |
//! | `SMALL_SCREEN` | a phone's screen: settings default to their compact forms (the Agents tab as an icon) |
//! | `FALLBACK_FAMILIES` | system fonts tried for glyphs the grid font lacks |
//! | `proc_info(pid)` | a shell's foreground process name, arguments and cwd ([`ProcInfo`]) |
//! | `foreground_job(pid)` | just [`ProcInfo::job`], cheaply: whether the foreground process changed |
//! | `process_start(pid)` | when a process started, as Claude Code's session file records it |
//! | `content_rect_px()` | the part of the window system bars leave free (Android: the window covers the whole screen) |
//! | `typed_text()` / `sync_soft_keyboard(ctx)` / `soft_keyboard_visible()` / `haptic(kind)` | text the on-screen keyboard typed or pasted, showing or hiding it, whether it's up, and haptic feedback |
//! | `keep_screen_on(on)` | keep a phone's screen from dimming and locking while nex listens with no finger on it (nothing on desktops) |
//! | `listen_for_links()` | start taking the `nex://` links the OS opens nex with, once, before the event loop runs (macOS: Apple Events, `macos/links.rs`; the phones do it in their setup; a no-op elsewhere) |
//! | `opened_links(ctx)` | `nex://` links the OS opened nex with since last asked, oldest first, as text for `crate::link` (Android, iOS and macOS; on Linux and Windows only those fed in with the hidden `--link-feed=PATH`, `stubs/desktop.rs`); `ctx` is repainted when one arrives |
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
//! | `downloads_dir()` / `DOWNLOADS_NAME` | where the explorer saves a file downloaded from an ssh host, and what the user calls it: the user's Downloads on desktops (`files/downloads.rs`), the phone's on Android (`android/downloads.rs`), the app's Documents on iOS (shown in the Files app) |
//! | `app_icon()` | the window icon, where the OS takes it from the window |
//! | `set_window_title(..)` / `align_window_buttons(..)` | the window title; centering native title-bar buttons (macOS) |
//!
//! Shared by every OS, defined in this folder rather than per backend:
//!
//! | Item | What it is |
//! |---|---|
//! | `WinitApp` / `vsync(..)` | eframe on nex's own winit event loop (`event_loop/winit_app.rs`) |
//! | `paste_key_pressed(..)` / `take_paste_key()` | the paste shortcut, noted by `event_loop/winit_app.rs` before egui sees it |
//! | `note_suspended()` / `take_suspended()` | the OS suspended the app (phones), noted by `event_loop/winit_app.rs`: egui has no event for it |
//! | `bundled_nex_host(triple)` | the `nex-host` build compiled into the app (phones; `None` elsewhere), from `files/bundled.rs` |
//! | `save_image(bytes, prefix, ext)` | image bytes saved to a fresh temp folder as `<prefix>-<local time>.<ext>`, to upload (`files/pasted_image.rs`) |
//! | `gl_context(cc)` | eframe's GL context for `egui_glass::install` (none on iOS: wgpu) |
//! | `scan_pty(..)` | a pty with its output scanned for directories, notifications and agent tags (`pty.rs`) |
//! | `DragImage` / `dnd_log(..)` | the picture shown while dragging out of the window; the `NEX_DEBUG_DND` log (`drag.rs`) |
//!
//! `contract.rs` enforces the backend table: a backend that lacks an item, or changes its
//! signature, fails to compile on its own target.

mod contract;
mod drag;
mod event_loop;
mod files;
mod pty;
mod stubs;
mod text;
mod types;
#[cfg(unix)]
mod unix;

pub use drag::{DragImage, dnd_log};
pub use event_loop::gl::gl_context;
pub use event_loop::paste_key::{paste_key_pressed, take_paste_key};
pub use event_loop::suspended::{note_suspended, take_suspended};
pub use event_loop::winit_app::{WinitApp, vsync};
pub use files::bundled::bundled_nex_host;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub use files::pasted_image::{MAX_IMAGE_BYTES, image_file_name};
pub use files::pasted_image::{PastedImage, save_image};
pub use pty::scan_pty;
#[cfg(target_os = "android")]
pub use text::autospace::AutoSpace;
#[cfg(target_os = "ios")]
pub use text::text_edit::edit_between;
pub use types::{
    AppChoice, ClipboardFiles, Family, FontFace, Haptic, LockFailed, MicRefused, ProcInfo, ShortcutStyle, Typed, Weight, WindowDefaults,
};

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
