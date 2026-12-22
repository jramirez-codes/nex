//! The Downloads folder on a desktop, where the Files pane saves a file downloaded from an ssh
//! host (see `file_explorer/fs/download.rs`; Android has its own in `android/downloads.rs`).
//! Linux reads XDG_DOWNLOAD_DIR from user-dirs.dirs (so a renamed or translated folder is
//! found), else `~/Downloads`; macOS and Windows use `Downloads` in the home folder
//! (`%USERPROFILE%` on Windows; a Downloads folder moved elsewhere through its Properties
//! isn't followed).

#[cfg(any(target_os = "linux", test))]
use std::ffi::OsString;
#[cfg(any(target_os = "linux", test))]
use std::path::Path;
use std::path::PathBuf;

/// The user's Downloads folder on this desktop, created if it's missing; `None` if there's
/// no home folder to find it from, or it can't be made or isn't a folder.
/// What the user calls [`downloads_dir`], for "Saved … to Downloads".
pub const DOWNLOADS_NAME: &str = "Downloads";

pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let dir = {
        let home = crate::platform::home_dir();
        let text = user_dirs_file(std::env::var_os("XDG_CONFIG_HOME"), home.as_deref()).and_then(|f| std::fs::read_to_string(f).ok());
        linux_downloads(home.as_deref(), text.as_deref()).and_then(usable)
    };
    #[cfg(not(target_os = "linux"))]
    let dir = crate::platform::home_dir().map(|h| h.join("Downloads")).and_then(usable);

    if dir.is_none() {
        eprintln!("nex: no Downloads folder to save downloads to");
    }
    dir
}

/// Linux: where user-dirs.dirs is: `$XDG_CONFIG_HOME/user-dirs.dirs` when XDG_CONFIG_HOME is
/// set, non-empty and absolute, else `<home>/.config/user-dirs.dirs`; `None` without either.
#[cfg(any(target_os = "linux", test))]
fn user_dirs_file(xdg_config_home: Option<OsString>, home: Option<&Path>) -> Option<PathBuf> {
    // An empty path isn't absolute either.
    xdg_config_home
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| home.map(|h| h.join(".config")))
        .map(|dir| dir.join("user-dirs.dirs"))
}

/// Linux: the XDG_DOWNLOAD_DIR line of a user-dirs.dirs file, as a path.
#[cfg(any(target_os = "linux", test))]
fn user_dirs_download(text: &str, home: Option<&Path>) -> Option<PathBuf> {
    // The last line that counts wins, as when a shell sources the file.
    text.lines().rev().find_map(|line| {
        let quoted = line.trim_start().strip_prefix("XDG_DOWNLOAD_DIR=\"")?;
        let mut value = String::new();
        let mut chars = quoted.chars();
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => value.push(chars.next()?),
                c => value.push(c),
            }
        }
        if !chars.as_str().trim().is_empty() {
            return None;
        }
        match value.strip_prefix("$HOME") {
            Some("") => home.map(Path::to_path_buf),
            Some(rest) => {
                let rest = rest.strip_prefix('/')?.trim_start_matches('/');
                // `$HOME/` alone is the home folder itself.
                home.map(|h| if rest.is_empty() { h.to_path_buf() } else { h.join(rest) })
            }
            None => value.starts_with('/').then(|| PathBuf::from(value)),
        }
    })
}

/// Linux: the Downloads folder from user-dirs.dirs (`user_dirs`, its text if it was read),
/// else `<home>/Downloads`.
#[cfg(any(target_os = "linux", test))]
fn linux_downloads(home: Option<&Path>, user_dirs: Option<&str>) -> Option<PathBuf> {
    user_dirs.and_then(|t| user_dirs_download(t, home)).or_else(|| home.map(|h| h.join("Downloads")))
}

/// `dir`, created (with its parents) if missing; `None` if that fails or it isn't a folder.
fn usable(dir: PathBuf) -> Option<PathBuf> {
    std::fs::create_dir_all(&dir).ok()?;
    dir.is_dir().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Option<&'static Path> {
        Some(Path::new("/home/u"))
    }

    #[test]
    fn user_dirs_reads_the_download_line() {
        let text = "# This file is written by xdg-user-dirs-update\n\
                    # Format is XDG_xxx_DIR=\"$HOME/yyy\"\n\
                    #\n\
                    XDG_DESKTOP_DIR=\"$HOME/Bureau\"\n\
                    XDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n\
                    XDG_MUSIC_DIR=\"$HOME/Musique\"\n";
        assert_eq!(user_dirs_download(text, home()), Some(PathBuf::from("/home/u/Téléchargements")));
    }

    #[test]
    fn user_dirs_absolute_path() {
        let text = "XDG_DOWNLOAD_DIR=\"/data/dl\"\n";
        assert_eq!(user_dirs_download(text, home()), Some(PathBuf::from("/data/dl")));
        assert_eq!(user_dirs_download(text, None), Some(PathBuf::from("/data/dl")));
    }

    #[test]
    fn user_dirs_home_alone_means_home() {
        for text in ["XDG_DOWNLOAD_DIR=\"$HOME\"", "XDG_DOWNLOAD_DIR=\"$HOME/\""] {
            assert_eq!(user_dirs_download(text, home()), Some(PathBuf::from("/home/u")), "{text}");
        }
    }

    #[test]
    fn user_dirs_escapes() {
        let text = r#"XDG_DOWNLOAD_DIR="$HOME/My \"Stuff\"""#;
        assert_eq!(user_dirs_download(text, home()), Some(PathBuf::from(r#"/home/u/My "Stuff""#)));
    }

    #[test]
    fn user_dirs_last_line_wins() {
        let text = "XDG_DOWNLOAD_DIR=\"/first\"\n  XDG_DOWNLOAD_DIR=\"/second\"  \nXDG_DOWNLOAD_DIR=bad\n";
        assert_eq!(user_dirs_download(text, home()), Some(PathBuf::from("/second")));
    }

    #[test]
    fn user_dirs_ignores_bad_lines() {
        for text in [
            "# XDG_DOWNLOAD_DIR=\"$HOME/dl\"",
            "XDG_DOWNLOAD_DIR=$HOME/dl",
            "XDG_DOWNLOAD_DIR=\"dl\"",
            "XDG_DOWNLOAD_DIR=\"~/x\"",
            "XDG_DOWNLOAD_DIR=\"${HOME}/x\"",
            "XDG_DOWNLOAD_DIR=\"$HOMEX/x\"",
            "XDG_DOWNLOAD_DIR=\"$HOME/x",
            "XDG_DOWNLOAD_DIR = \"$HOME/x\"",
            "XDG_DOWNLOAD_DIR=\"\"",
        ] {
            assert_eq!(user_dirs_download(text, home()), None, "{text}");
        }
    }

    #[test]
    fn user_dirs_needs_home_for_home_paths() {
        assert_eq!(user_dirs_download("XDG_DOWNLOAD_DIR=\"$HOME/Downloads\"", None), None);
    }

    #[test]
    fn linux_falls_back_to_home_downloads() {
        let fallback = Some(PathBuf::from("/home/u/Downloads"));
        assert_eq!(linux_downloads(home(), None), fallback);
        assert_eq!(linux_downloads(home(), Some("XDG_MUSIC_DIR=\"$HOME/Music\"\n")), fallback);
        assert_eq!(linux_downloads(None, None), None);
        assert_eq!(linux_downloads(None, Some("XDG_DOWNLOAD_DIR=\"/data/dl\"")), Some(PathBuf::from("/data/dl")));
    }

    #[test]
    fn user_dirs_file_location() {
        let in_home = Some(PathBuf::from("/home/u/.config/user-dirs.dirs"));
        assert_eq!(user_dirs_file(Some("/cfg".into()), home()), Some(PathBuf::from("/cfg/user-dirs.dirs")));
        assert_eq!(user_dirs_file(Some("".into()), home()), in_home);
        assert_eq!(user_dirs_file(Some("cfg".into()), home()), in_home);
        assert_eq!(user_dirs_file(None, home()), in_home);
        assert_eq!(user_dirs_file(None, None), None);
    }

    #[test]
    fn usable_creates_missing_folders() {
        let root = std::env::temp_dir().join(format!("nex-downloads-test-{}", std::process::id()));
        let nested = root.join("a/b");
        assert_eq!(usable(nested.clone()), Some(nested.clone()));
        assert!(nested.is_dir());
        let file = root.join("file");
        std::fs::write(&file, "").unwrap();
        assert_eq!(usable(file), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
