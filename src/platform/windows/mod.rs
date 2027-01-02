//! Windows backend: a first pass that compiles. It is not a tested, supported build yet.
//!
//! What's left for a real port: foreground-process info (`proc.rs`), quoting for cmd /
//! PowerShell instead of POSIX `shell_quote`, and testing with ConPTY.

mod backdrop;
mod proc;

use std::path::{Path, PathBuf};

pub use crate::platform::stubs::desktop::{
    DOWNLOADS_NAME, LOCAL_SHELLS, SMALL_SCREEN, SOFT_KEYBOARD, SYSTEM_BACK, ask_mic, clipboard_has_image, clipboard_image, clipboard_text,
    content_rect_px, downloads_dir, feed_links, haptic, keep_screen_on, listen_for_links, mic_allowed, mirror_copies, opened_links, prepare_mic,
    soft_keyboard_visible, sync_soft_keyboard, typed_text,
};
pub use crate::platform::stubs::no_dnd::Dnd;
pub use crate::platform::stubs::no_watch::{DirWatch, on_dir_change};
pub use crate::platform::text::fontdb::{find_font, nerd_mono_families};
pub use proc::{foreground_job, proc_info, process_start};

use super::{ShortcutStyle, WindowDefaults};
pub use backdrop::{backdrop_blurred, set_backdrop};

/// No unix socket pair or POSIX shell for `nex-host` panes, the explorer or diffs on a host.
pub const REMOTE_PANES: bool = false;

/// This machine can have a `nex-host` daemon the Agents pane watches.
pub const LOCAL_AGENTS: bool = false;

/// Terminals start the shell as it is, not as a login shell.
pub const LOGIN_SHELL: bool = false;

pub const SHORTCUTS: ShortcutStyle = ShortcutStyle::Ctrl;

pub const WINDOW: WindowDefaults = WindowDefaults {
    decorations: false,
    controls: true,
    titlebar_inset: 0.0,
    min_size: [420.0, 260.0],
    transparent: true,
    wallpaper: true,
    scroll_tabs: false,
};

pub const FALLBACK_FAMILIES: &[&str] = &["Consolas", "Segoe UI Symbol", "Cambria Math", "Microsoft YaHei"];

pub(super) const SANS_SERIF: &str = "Segoe UI";
/// fontdb already scans the system's font folders.
pub(super) const FONT_DIRS: &[&str] = &[];
pub(super) const MONOSPACE: &str = "Consolas";

/// The window keeps eframe's default icon (on macOS, the bundle's own icon wins).
pub fn app_icon() -> Option<egui::IconData> {
    None
}

/// nex draws its own window buttons here, so there is nothing to align (macOS only).
pub fn align_window_buttons(_frame: &eframe::Frame, _height: f32) {}

pub fn set_window_title(ctx: &egui::Context, _frame: &eframe::Frame, title: &str, _buttons_height: Option<f32>) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.to_owned()));
}

/// Reading files and images off the clipboard isn't done here yet.
pub fn clipboard_files() -> Option<super::ClipboardFiles> {
    None
}

/// The Windows heap returns freed memory on its own.
pub fn tune_allocator() {}
pub fn trim_heap() {}

pub fn opened_from_desktop() -> bool {
    false
}

pub fn shell_env() -> Vec<(String, String)> {
    Vec::new()
}

/// `%APPDATA%\nex`.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(|d| PathBuf::from(d).join("nex"))
}

/// `$XDG_STATE_HOME/nex`, else `%USERPROFILE%\.local\state\nex` (as nex has always kept it).
pub fn state_dir() -> Option<PathBuf> {
    super::files::state_dir::xdg_state_dir(std::env::var_os("XDG_STATE_HOME").map(PathBuf::from), home_dir())
}

/// Make `path` and any missing parents. Windows' default ACLs already keep a profile's
/// folders to their user.
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Plain `OpenOptions` (see [`create_private_dir`]).
pub fn private_file_options() -> std::fs::OpenOptions {
    std::fs::OpenOptions::new()
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// No file locking here yet: every lock is granted, without touching the file.
pub struct FileLock;

pub fn lock_file(_path: &Path) -> Result<FileLock, super::LockFailed> {
    Ok(FileLock)
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|h| !h.is_empty()).unwrap_or_else(|| "localhost".into())
}

pub fn symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    if target.is_dir() { std::os::windows::fs::symlink_dir(target, link) } else { std::os::windows::fs::symlink_file(target, link) }
}

/// Double quotes when needed (cmd and PowerShell both accept them for plain paths).
pub fn shell_quote(path: &Path) -> String {
    let s = path.to_string_lossy();
    if !s.is_empty() && !s.contains([' ', '&', '(', ')', '\'', ';', ',']) { s.into_owned() } else { format!("\"{s}\"") }
}

/// No "Open With" list on Windows yet; the explorer hides the menu then.
pub fn apps_for(_path: &Path) -> Vec<super::AppChoice> {
    Vec::new()
}

pub fn open_with(_app: &super::AppChoice, _path: &Path) {}

pub fn mime_type(_path: &Path) -> Option<String> {
    None
}

/// Windows has no POSIX permission bits.
pub fn file_mode(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

/// Windows marks programs by extension (`.exe`), which the explorer's icons already cover.
pub fn is_executable(_meta: &std::fs::Metadata) -> bool {
    false
}

pub fn owner_names(_meta: &std::fs::Metadata) -> Option<(String, String)> {
    None
}

/// `2026-11-15 14:03 UTC` (no time zone lookup here yet).
pub fn format_local_time(t: std::time::SystemTime) -> Option<String> {
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    Some(format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60))
}

/// Showing files for other apps over D-Bus is Linux-only (see `platform/linux/file_manager/`).
pub fn file_manager_service(_window_args: &[String]) -> Result<(), String> {
    Err("--file-manager-service is only available on Linux".into())
}

/// System notifications aren't sent on Windows yet (they need a toast through WinRT).
pub fn notify(_title: &str, _body: &str) {}

/// Open a URI with its default app. Not through `cmd /C start`: `cmd` would run what follows an
/// `&` in the address.
pub fn open_uri(uri: &std::ffi::OsStr) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let uri: Vec<u16> = uri.encode_wide().chain([0]).collect();
    // (No verb: the default one, as a double click uses. The call can hold up the window for a
    // moment while the app starts.)
    // SAFETY: `uri` ends in a NUL and outlives the call; the other pointers may be null.
    unsafe { ShellExecuteW(0, std::ptr::null(), uri.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

pub fn pty_options(
    shell: Option<alacritty_terminal::tty::Shell>,
    working_directory: Option<PathBuf>,
    env: std::collections::HashMap<String, String>,
) -> alacritty_terminal::tty::Options {
    alacritty_terminal::tty::Options { shell, working_directory, drain_on_exit: true, env, escape_args: true }
}

pub fn pty_pid(pty: &alacritty_terminal::tty::Pty) -> u32 {
    pty.child_watcher().pid().map_or(0, |p| p.get())
}

/// Where to let nex use the microphone, after the OS refused it.
pub const MIC_PERMISSION_HINT: &str = "Allow it in Settings → Privacy & security → Microphone, then share again.";
