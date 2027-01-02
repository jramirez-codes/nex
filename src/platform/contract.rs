//! What every OS backend must provide: each item of the table in `platform/mod.rs`, with its
//! signature. A backend that lacks one, or changes its type, fails to compile on its own target.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::platform::{
    AppChoice, ClipboardFiles, DragImage, Family, FontFace, Haptic, LockFailed, MicRefused, PastedImage, ProcInfo, ShortcutStyle, Typed, Weight,
    WindowDefaults, backend,
};

const _: ShortcutStyle = backend::SHORTCUTS;
const _: WindowDefaults = backend::WINDOW;
const _: bool = backend::SOFT_KEYBOARD;
const _: bool = backend::SYSTEM_BACK;
const _: bool = backend::LOCAL_SHELLS;
const _: bool = backend::REMOTE_PANES;
const _: bool = backend::LOCAL_AGENTS;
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
const _: fn(bool) = backend::keep_screen_on;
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

#[cfg(test)]
mod tests {
    use crate::platform::{create_private_dir, private_file_options};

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
}
