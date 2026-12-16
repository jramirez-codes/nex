//! Paths as text: `file://` URIs (decoding percent escapes, reading one or a uri-list of them,
//! writing a path as one) and a path shown with `~` for the home folder.

use std::path::{Path, PathBuf};

/// `%XX` escapes decoded (invalid ones left as they are), lossily as UTF-8.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(h), Some(l)) = (bytes.get(i + 1).and_then(|&b| hex(b)), bytes.get(i + 2).and_then(|&b| hex(b)))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The host and the decoded path of `scheme://host/path`, for any scheme (an OSC 7 report
/// may be kitty's `kitty-shell-cwd://`). The host is empty in `file:///path`.
pub fn host_path(uri: &str) -> Option<(&str, String)> {
    let (_, rest) = uri.split_once("://")?;
    let slash = rest.find('/')?;
    let (host, path) = rest.split_at(slash);
    Some((host, percent_decode(path)))
}

/// The path of a `file://` URI on this machine: no host, or `localhost`. `None` for anything
/// else (another scheme, another host, a bare path).
pub fn file_path(uri: &str) -> Option<PathBuf> {
    if !uri.starts_with("file://") {
        return None;
    }
    match host_path(uri)? {
        ("" | "localhost", path) => Some(PathBuf::from(path)),
        _ => None,
    }
}

/// Absolute paths (or file:// URIs), one per line, that exist.
pub fn parse_paths(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter_map(|l| {
            let p = file_path(l).unwrap_or_else(|| PathBuf::from(l));
            (p.is_absolute() && std::fs::symlink_metadata(&p).is_ok()).then_some(p)
        })
        .collect()
}

/// `path` for showing, with the home folder as `~`.
pub fn tilde(path: &Path) -> String {
    if let Some(home) = crate::platform::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
    }
    path.display().to_string()
}

/// `path` as a `file://` URI, percent-encoding everything but unreserved characters and `/`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn file_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("/a%20b/c%2"), "/a b/c%2");
        assert_eq!(percent_decode("%e2%9c%b3"), "✳");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        // A sign is no hex digit.
        assert_eq!(percent_decode("%+1"), "%+1");
    }

    #[test]
    fn writes_paths_as_uris() {
        let path = Path::new("/a b/ü#");
        let uri = file_uri(path);
        assert_eq!(uri, "file:///a%20b/%C3%BC%23");
        assert_eq!(uri.strip_prefix("file://").map(percent_decode).as_deref(), path.to_str());
    }

    #[test]
    fn file_uris_on_this_machine_only() {
        assert_eq!(file_path("file:///a%20b/c"), Some(PathBuf::from("/a b/c")));
        assert_eq!(file_path("file://localhost/a/b"), Some(PathBuf::from("/a/b")));
        assert_eq!(file_path("file://other-host/a"), None);
        assert_eq!(file_path("/a/b"), None);
        assert_eq!(file_path("kitty-shell-cwd://host/a"), None);
        assert_eq!(file_path("file://"), None);
        assert_eq!(host_path("kitty-shell-cwd://box/a%20b"), Some(("box", "/a b".to_string())));
        assert_eq!(host_path("file:///"), Some(("", "/".to_string())));
        assert_eq!(host_path("no scheme"), None);
    }

    #[test]
    fn tilde_shortens_the_home_folder() {
        let Some(home) = crate::platform::home_dir() else { return };
        assert_eq!(tilde(&home), "~");
        assert_eq!(tilde(&home.join("a")), "~/a");
        let elsewhere = Path::new("/nex-not-home/x");
        assert_eq!(tilde(elsewhere), elsewhere.display().to_string());
    }

    #[test]
    fn parses_paths() {
        let dir = std::env::temp_dir().join(format!("nex-uri-parse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Apple pie.md");
        std::fs::write(&file, "x").unwrap();
        let uri = format!("file://{}", file.display()).replace(' ', "%20");
        assert_eq!(parse_paths(&format!("{uri}\nrelative/path\n/definitely/missing")), std::slice::from_ref(&file));
        assert_eq!(parse_paths(&format!("  {}  \r\n", file.display())), [file]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn file_uris_round_trip() {
        let dir = std::env::temp_dir().join(format!("nex uri ü%#{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a b&c.txt");
        std::fs::write(&file, "x").unwrap();
        let uri = file_uri(&file);
        assert!(!uri.contains(' '));
        assert_eq!(parse_paths(&format!("{uri}\r\n")), vec![file]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
