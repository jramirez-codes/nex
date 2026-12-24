//! The note's folder: as a word for the host's script, and against where a shell says it is.

use std::path::Path;

/// `dir` as a word for `cd` in [`super::script`], with what must be set before it. A folder
/// with a character that quoting can't carry through every login shell is spelled in octal.
pub(super) fn word(dir: &str) -> (String, String) {
    if !dir.contains(['\'', '\\', '!', '\n']) {
        return (String::new(), crate::remote::cd_word(dir));
    }
    let (home, rest) = dir.strip_prefix("~/").map_or(("", dir), |rest| ("~/", rest));
    let octal: String =
        rest.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'/' { (b as char).to_string() } else { format!("\\0{b:03o}") }).collect();
    // The `x` keeps a newline at the end of a name, which `$(…)` would take off.
    (format!("d=\"$(printf %b \"{octal}x\")\"; "), format!("{home}\"${{d%x}}\""))
}

/// Whether the folder a shell on a host reported is `folder`. Either may be written from the
/// home folder (`~/src`, as titles have it): `home` if the host said where that is, else
/// taken to be where homes usually are.
pub(super) fn same(reported: &str, folder: &str, home: Option<&str>) -> bool {
    let trim = |p: &str| if p.len() > 1 { p.trim_end_matches('/').to_string() } else { p.to_string() };
    let (reported, folder) = (trim(reported), trim(folder));
    if let Some(home) = home {
        let full = |p: &str| match p.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{}{rest}", home.trim_end_matches('/')),
            _ => p.to_string(),
        };
        if full(&reported) == full(&folder) {
            return true;
        }
    }
    let from_home = reported.starts_with('~') || folder.starts_with('~');
    reported == folder || (from_home && under_home(&reported).is_some_and(|r| under_home(&folder) == Some(r)))
}

/// What of `path` is below a home folder.
fn under_home(path: &str) -> Option<&str> {
    let below = |rest: &'static str| path.strip_prefix(rest).filter(|p| p.is_empty() || p.starts_with('/'));
    let user = || {
        let named = path.strip_prefix("/home/").or_else(|| path.strip_prefix("/Users/"))?;
        Some(named.find('/').map_or("", |i| &named[i..]))
    };
    below("~").or_else(|| below("/root")).or_else(user)
}

/// Whether two folders of this machine are one.
pub(super) fn same_here(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}
