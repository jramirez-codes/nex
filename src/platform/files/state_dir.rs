//! Where nex keeps its state on every OS but macOS.

use std::path::PathBuf;

/// `$XDG_STATE_HOME/nex` when that is an absolute path (a relative one is invalid per the XDG
/// spec), else `<home>/.local/state/nex`: `state_dir()` everywhere but macOS.
pub(in crate::platform) fn xdg_state_dir(xdg_state: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = match xdg_state.filter(|p| p.is_absolute()) {
        Some(p) => p,
        None => home?.join(".local").join("state"),
    };
    Some(base.join("nex"))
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
}
