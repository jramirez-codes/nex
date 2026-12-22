//! The command line: which of `<out-dir>`, `--check` and `--bench` was asked for.

use std::path::PathBuf;

/// What the command line asks for.
#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    /// `snapshot <out-dir> [scene]`: write the PNGs of every scene, or of one.
    Render { out: PathBuf, scene: Option<String> },
    /// `snapshot --check`
    Check,
    /// `snapshot --bench [frames]`
    Bench { frames: usize },
}

pub(crate) const USAGE: &str = "usage: snapshot <out-dir> [scene]\n       snapshot --check\n       snapshot --bench [frames]";

/// The default of `--bench`.
const DEFAULT_BENCH_FRAMES: usize = 120;

/// The command `args` (without the program name) ask for; `None` when they are not valid (print [`USAGE`]).
pub(crate) fn parse(args: &[String]) -> Option<Command> {
    match args.first().map(String::as_str) {
        None => None,
        Some("--check") if args.len() == 1 => Some(Command::Check),
        Some("--bench") if args.len() <= 2 => match args.get(1).map(|n| n.parse::<usize>()) {
            Some(Err(_)) | Some(Ok(0)) => None,
            frames => Some(Command::Bench { frames: frames.and_then(|n| n.ok()).unwrap_or(DEFAULT_BENCH_FRAMES) }),
        },
        Some(out) if !out.starts_with("--") && args.len() <= 2 => Some(Command::Render { out: PathBuf::from(out), scene: args.get(1).cloned() }),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Option<Command> {
        parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn no_arguments_is_not_a_command() {
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn out_dir_with_and_without_a_scene() {
        let out = PathBuf::from("out");
        assert_eq!(parse_strs(&["out"]), Some(Command::Render { out: out.clone(), scene: None }));
        assert_eq!(parse_strs(&["out", "scene2"]), Some(Command::Render { out, scene: Some("scene2".into()) }));
        assert_eq!(parse_strs(&["out", "scene2", "x"]), None);
    }

    #[test]
    fn check_takes_no_arguments() {
        assert_eq!(parse_strs(&["--check"]), Some(Command::Check));
        assert_eq!(parse_strs(&["--check", "x"]), None);
    }

    #[test]
    fn bench_frames_default_to_120_and_must_be_positive() {
        assert_eq!(parse_strs(&["--bench"]), Some(Command::Bench { frames: 120 }));
        assert_eq!(parse_strs(&["--bench", "30"]), Some(Command::Bench { frames: 30 }));
        assert_eq!(parse_strs(&["--bench", "0"]), None);
        assert_eq!(parse_strs(&["--bench", "x"]), None);
        assert_eq!(parse_strs(&["--bench", "3", "4"]), None);
    }

    #[test]
    fn unknown_flags_are_rejected() {
        assert_eq!(parse_strs(&["--nope"]), None);
    }
}
