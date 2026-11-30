//! [`FileSet`]: the indexed files, looked up the ways the
//! [`module_files`](crate::lang::Language::module_files) hooks need, and the path helpers they
//! share. Paths are repository-relative and `/`-separated; the root directory is `""`.

use std::collections::{BTreeSet, HashMap};

/// The indexed files, by path, by file name stem and by directory, and the Go modules they are
/// in.
#[derive(Debug, Clone, Default)]
pub struct FileSet {
    files: BTreeSet<String>,
    /// File name without its extensions (`util` for `src/util.rs`, `a` for `a.test.ts`) → paths.
    by_stem: HashMap<String, Vec<String>>,
    /// Directory → the files directly in it.
    by_dir: HashMap<String, Vec<String>>,
    /// Last segment of a directory (`util` for `pkg/util`) → directories holding files.
    dirs_by_name: HashMap<String, BTreeSet<String>>,
    /// (directory holding a `go.mod`, its module path), deepest directory first.
    go_modules: Vec<(String, String)>,
}

impl FileSet {
    pub fn new<I, S>(paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut set = FileSet::default();
        for path in paths {
            let path = path.into();
            if set.files.contains(&path) {
                continue;
            }
            let dir = parent(&path).to_string();
            set.by_stem.entry(stem(&path).to_string()).or_default().push(path.clone());
            set.by_dir.entry(dir.clone()).or_default().push(path.clone());
            if !dir.is_empty() {
                set.dirs_by_name.entry(file_name(&dir).to_string()).or_default().insert(dir);
            }
            set.files.insert(path);
        }
        for list in set.by_stem.values_mut().chain(set.by_dir.values_mut()) {
            list.sort();
        }
        set
    }

    /// Add the Go modules: (directory of a go.mod, its `module` path).
    pub fn with_go_modules(mut self, modules: Vec<(String, String)>) -> Self {
        self.go_modules.extend(modules);
        self.go_modules.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.cmp(b)));
        self
    }

    /// The Go modules this set knows, deepest directory first.
    pub fn go_modules(&self) -> &[(String, String)] {
        &self.go_modules
    }

    /// The directories with files directly in them (`""` for the root), in no particular order.
    pub fn dirs(&self) -> impl Iterator<Item = &str> {
        self.by_dir.keys().map(String::as_str)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    /// The first of `candidates` that is in the set.
    pub fn first_of<S: AsRef<str>>(&self, candidates: &[S]) -> Option<String> {
        candidates.iter().map(AsRef::as_ref).find(|c| self.contains(c)).map(str::to_string)
    }

    /// The files whose path is `path` plus `.` and one of `exts`, or ends with `/` and that:
    /// `with_suffix("pkg/util", &["py"])` finds `pkg/util.py` and `src/pkg/util.py`, not
    /// `mypkg/util.py`. Sorted by path.
    pub fn with_suffix(&self, path: &str, exts: &[&str]) -> Vec<String> {
        let path = path.trim_matches('/');
        let Some(list) = self.by_stem.get(file_name(path)) else {
            return Vec::new();
        };
        list.iter().filter(|f| exts.iter().any(|ext| matches_suffix(f, &format!("{path}.{ext}")))).cloned().collect()
    }

    /// The files directly in directory `dir` (`""` for the root) with one of `exts`, sorted.
    pub fn in_dir(&self, dir: &str, exts: &[&str]) -> Vec<String> {
        let Some(list) = self.by_dir.get(dir.trim_matches('/')) else {
            return Vec::new();
        };
        list.iter().filter(|f| exts.iter().any(|ext| f.ends_with(&format!(".{ext}")))).cloned().collect()
    }

    /// The directories holding files whose path is `path` or ends with `/` and `path`:
    /// `dirs_with_suffix("m/util")` finds `util` under `m/` anywhere. Sorted.
    pub fn dirs_with_suffix(&self, path: &str) -> Vec<String> {
        let path = path.trim_matches('/');
        let Some(dirs) = self.dirs_by_name.get(file_name(path)) else {
            return Vec::new();
        };
        dirs.iter().filter(|d| matches_suffix(d, path)).cloned().collect()
    }

    /// [`FileSet::dirs_with_suffix`] of the longest tail of `path` that matches any directory:
    /// `example.com/m/util`, then `m/util`, then `util`. For an import path whose leading
    /// segments (a Go module's) are not directories in the repository.
    pub fn dirs_with_longest_suffix(&self, path: &str) -> Vec<String> {
        let mut tail = path.trim_matches('/');
        loop {
            let dirs = self.dirs_with_suffix(tail);
            if !dirs.is_empty() {
                return dirs;
            }
            match tail.split_once('/') {
                Some((_, rest)) => tail = rest,
                None => return Vec::new(),
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(String::as_str)
    }
}

/// Whether `path` is `suffix` or ends with `/` and `suffix`.
fn matches_suffix(path: &str, suffix: &str) -> bool {
    path == suffix || path.strip_suffix(suffix).is_some_and(|rest| rest.ends_with('/'))
}

/// The directory `path` is in: `src` for `src/a.rs`, `""` for `a.rs`.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The last segment of `path`: `a.rs` for `src/a.rs`.
pub fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// The file name of `path` up to its first `.`: `util` for `src/util.rs`, `a` for `a.test.ts`.
pub fn stem(path: &str) -> &str {
    let name = file_name(path);
    name.split('.').next().unwrap_or(name)
}

/// `rel` (with `.` and `..` segments) taken from directory `dir`, normalized: `join("src/a",
/// "../b/c")` is `src/b/c`. `None` when it climbs above the root.
pub fn join(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> FileSet {
        FileSet::new(["src/pkg/util.py", "pkg/util/__init__.py", "mypkg/util.py", "a.ts", "src/a.test.ts", "m/util/x.go", "m/util/y.go", "util/z.go"])
    }

    #[test]
    fn suffixes_match_whole_segments() {
        let s = set();
        assert_eq!(s.with_suffix("pkg/util", &["py"]), ["src/pkg/util.py"]);
        assert_eq!(s.with_suffix("pkg/util/__init__", &["py"]), ["pkg/util/__init__.py"]);
        assert_eq!(s.with_suffix("util", &["py"]), ["mypkg/util.py", "src/pkg/util.py"]);
        assert_eq!(s.with_suffix("a", &["ts", "js"]), ["a.ts"]);
        assert!(s.with_suffix("a", &["js"]).is_empty());
        assert!(s.with_suffix("nope", &["py"]).is_empty());
    }

    #[test]
    fn directories() {
        let s = set();
        assert_eq!(s.in_dir("m/util", &["go"]), ["m/util/x.go", "m/util/y.go"]);
        assert_eq!(s.in_dir("", &["ts"]), ["a.ts"]);
        assert_eq!(s.dirs_with_suffix("example.com/m/util"), Vec::<String>::new());
        assert_eq!(s.dirs_with_suffix("m/util"), ["m/util"]);
        assert_eq!(s.dirs_with_suffix("util"), ["m/util", "pkg/util", "util"]);
        assert_eq!(s.dirs_with_longest_suffix("example.com/m/util"), ["m/util"]);
        assert!(s.dirs_with_longest_suffix("example.com/nope").is_empty());
        assert_eq!(s.first_of(&["x.ts", "a.ts"]).as_deref(), Some("a.ts"));
    }

    #[test]
    fn paths() {
        assert_eq!(parent("src/a.rs"), "src");
        assert_eq!(parent("a.rs"), "");
        assert_eq!(stem("src/a.test.ts"), "a");
        assert_eq!(join("src/a", "../b/c").as_deref(), Some("src/b/c"));
        assert_eq!(join("src", "./x").as_deref(), Some("src/x"));
        assert_eq!(join("", "x").as_deref(), Some("x"));
        assert_eq!(join("src", "../../x"), None);
    }
}
