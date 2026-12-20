//! Paths as text: `file://` URIs (decoding percent escapes, reading one or a uri-list of them,
//! writing a path as one), a path shown with `~` for the home folder, what a selected text
//! could open (a web address or a path) and whether a link is a web address.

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

/// What a selection could open: a web address, or a path (relative to the folder it was
/// selected in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    Url(String),
    Path(String),
}

/// What a selection could open, by its text alone: an `http`/`https` URL, or something that
/// reads as a path. `None` for anything else (several lines, spaces, a plain word, and any
/// other `scheme://`, such as `ftp://`).
pub fn open_target(text: &str) -> Option<OpenTarget> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 1024 || text.chars().any(char::is_whitespace) {
        return None;
    }
    for scheme in ["http://", "https://"] {
        if text.get(..scheme.len()).is_some_and(|p| p.eq_ignore_ascii_case(scheme)) {
            let url = text.trim_end_matches(['.', ',', ';', ':', ')', ']', '\'', '"']);
            return (url.len() > scheme.len()).then(|| OpenTarget::Url(url.to_string()));
        }
    }
    if text.contains("://") {
        return None;
    }
    // A `:line` or `:line:column` suffix (compiler output) isn't part of the path.
    let mut path = text.trim_end_matches(':');
    while let Some((head, tail)) = path.rsplit_once(':')
        && !tail.is_empty()
        && tail.bytes().all(|b| b.is_ascii_digit())
    {
        path = head.trim_end_matches(':');
    }
    let rooted = path.starts_with('/') || path.starts_with("~/") || path.starts_with("./") || path.starts_with("../");
    let named = path.contains('/') || path.trim_matches('.').contains('.');
    ((rooted || named) && !path.trim_matches(['/', '.', '~']).is_empty()).then(|| OpenTarget::Path(path.to_string()))
}

/// Whether `uri` is an `http://` or `https://` address, in any case.
pub fn is_web_url(uri: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| uri.get(..scheme.len()).is_some_and(|p| p.eq_ignore_ascii_case(scheme)))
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

    fn path(s: &str) -> Option<OpenTarget> {
        Some(OpenTarget::Path(s.to_string()))
    }

    fn url(s: &str) -> Option<OpenTarget> {
        Some(OpenTarget::Url(s.to_string()))
    }

    #[test]
    fn urls() {
        assert_eq!(open_target("https://example.com/a?b=1"), url("https://example.com/a?b=1"));
        assert_eq!(open_target("http://example.com)."), url("http://example.com"));
        assert_eq!(open_target("HTTPS://EXAMPLE.COM"), url("HTTPS://EXAMPLE.COM"));
        assert_eq!(open_target("https://"), None);
        assert_eq!(open_target("ftp://example.com"), None);
    }

    #[test]
    fn paths() {
        assert_eq!(open_target("src/main.rs:42:"), path("src/main.rs"));
        assert_eq!(open_target("src/main.rs:42:7"), path("src/main.rs"));
        assert_eq!(open_target("/etc/hosts"), path("/etc/hosts"));
        assert_eq!(open_target("~/notes.txt"), path("~/notes.txt"));
        assert_eq!(open_target("./run.sh"), path("./run.sh"));
        assert_eq!(open_target("Cargo.toml"), path("Cargo.toml"));
    }

    #[test]
    fn not_openable() {
        for text in ["hello", "two words", "a\nb", "", "   "] {
            assert_eq!(open_target(text), None, "{text:?}");
        }
        assert_eq!(open_target(&"a/".repeat(600)), None);
    }

    #[test]
    fn web_urls() {
        for yes in ["http://example.com", "HTTPS://EXAMPLE.COM/x"] {
            assert!(is_web_url(yes), "{yes:?}");
        }
        for no in ["ftp://example.com", "https:/example.com", "http", "", "nex://agent/devbox/1"] {
            assert!(!is_web_url(no), "{no:?}");
        }
    }
}
