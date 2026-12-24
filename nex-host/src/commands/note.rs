//! `note`: the project notes of the folder an agent works in (`.nex/notes`, see
//! `nex_host::notes`): make, list, read and edit them.

use std::io::{self, Read, Write};
use std::path::Path;

use nex_host::clis::{self, Cli};
use nex_host::notes::{self, Author, Identity, Note};
use nex_host::proto::{SHELL_KIND, Session};
use nex_host::util::{SHELLS, now_ms, shell_quote};

use crate::client;
use crate::commands::args::Args;
use crate::commands::{bad, me};

const USAGE: &str =
    "usage: nex-host note [ls | new TITLE [--file F | -] | show NAME | edit NAME [--file F | -] [--append | --base VERSION] | rm NAME] [--cwd DIR]";

/// `note ls | new | show | edit | rm`, in the current folder (or `--cwd`).
pub fn note(args: &[String]) -> io::Result<i32> {
    let mut a = Args::parse(args, &["--file", "--cwd", "--base"], &["--json", "--append"])?;
    // After a lone `--`, a name that looks like an option.
    let rest = std::mem::take(&mut a.rest);
    a.words.extend(rest);
    let dir = match a.value("--cwd") {
        Some(c) => nex_host::paths::expand_home(c),
        None => std::env::current_dir()?,
    };
    let (sub, words) = match a.words.split_first() {
        Some((s, w)) => (s.as_str(), w),
        None => ("ls", &[][..]),
    };
    match sub {
        "ls" | "list" if words.is_empty() => ls(&dir, a.flag("--json")),
        "new" => new(&dir, words, &a),
        "show" | "cat" if words.len() == 1 => {
            let name = &words[0];
            let found = named(&dir, name)?;
            let text = notes::read(&dir, &found.file)?;
            print!("{text}");
            io::stdout().flush()?;
            // Beside the text, so it's in no copy of it. Which note it is: the command names it to
            // an agent; anyone else is told when they gave less than its path.
            if matches!(author(), Author::Agent { .. }) {
                eprintln!("\n(to change this note: {} -)", command("edit", &found.file, &a, Some(&notes::version(&text))));
            } else if found.file != *name && found.file != format!("{name}.md") {
                eprintln!("{}", found.file);
            }
            Ok(0)
        }
        "edit" if !words.is_empty() => edit(&dir, words, &a),
        "rm" | "delete" if words.len() == 1 => {
            let found = named_once(&dir, &words[0])?;
            println!("Deleted {}", remove(&dir, &found)?);
            Ok(0)
        }
        _ => Err(bad(USAGE)),
    }
}

/// Who's running this: an agent, or you at a shell.
fn author() -> Author {
    author_in(me().and_then(|id| client::session(&id)).as_ref(), clis::running_us(|var| std::env::var(var).ok()))
}

/// The author of what a command writes in nex-host session `session` (`None`: a terminal
/// nex-host doesn't run), run by the agent CLI `cli` as far as its environment says. A session
/// has an id whatever it runs, so in a shell's only an agent running there makes it an agent's.
/// A session of any other program counts as an agent.
fn author_in(session: Option<&Session>, cli: Option<Cli>) -> Author {
    if let Some(s) = session.filter(|s| s.kind != SHELL_KIND && s.kind != "nu" && !SHELLS.contains(&s.kind.as_str())) {
        return Author::Agent { name: s.name.clone(), cli: Some(s.kind.clone()) };
    }
    let in_shell = || clis::by_kind(session?.running.as_deref()?);
    match cli.or_else(in_shell) {
        Some(cli) => Author::Agent { name: cli.label().to_string(), cli: Some(cli.kind().to_string()) },
        None => Author::You,
    }
}

fn named(dir: &Path, name: &str) -> io::Result<Note> {
    notes::find(dir, name)?.ok_or_else(|| bad(format!("no note \"{name}\" in {} (nex-host note ls lists them)", nex_host::paths::tilde(dir))))
}

/// The one note `name` names, for a command that can't be undone: a file's name with `.md`, or
/// its path, picks exactly one; a bare name (also when one of them is at the top) or a title
/// that more than one note has is refused, naming their files.
fn named_once(dir: &Path, name: &str) -> io::Result<Note> {
    let found = named(dir, name)?;
    if found.file == name || (name.contains('/') && found.file.strip_suffix(".md") == Some(name)) {
        return Ok(found);
    }
    let listed = notes::list(dir)?;
    let same: Vec<String> = listed.iter().filter(|n| notes::split(&n.file).1.strip_suffix(".md") == Some(name)).map(|n| n.file.clone()).collect();
    if same.len() > 1 {
        return Err(bad(format!("{} notes are called \"{name}\" ({}); name one by its folder and file", same.len(), same.join(", "))));
    }
    if !same.is_empty() {
        return Ok(found);
    }
    let same: Vec<String> = listed.into_iter().filter(|n| n.title.eq_ignore_ascii_case(name)).map(|n| n.file).collect();
    if same.len() > 1 {
        return Err(bad(format!("{} notes are titled \"{name}\" ({}); name one by its file", same.len(), same.join(", "))));
    }
    Ok(found)
}

/// Delete the note `found` was when it was resolved, and say what its file was called: by
/// now its name may be another note's ([`notes::delete_if`]).
fn remove(dir: &Path, found: &Note) -> io::Result<String> {
    notes::delete_if(dir, &found.file, &Identity::of(found))
}

/// The text to write: `--file F`, or stdin when the last word is `-`. The words before the
/// `-` are returned too.
fn body<'a>(words: &'a [String], a: &Args) -> io::Result<(&'a [String], Option<String>)> {
    if let Some(f) = a.value("--file") {
        return Ok((words, Some(std::fs::read_to_string(nex_host::paths::expand_home(f))?)));
    }
    match words.split_last() {
        Some((last, before)) if last == "-" => {
            let mut s = String::new();
            io::stdin().read_to_string(&mut s)?;
            Ok((before, Some(s)))
        }
        _ => Ok((words, None)),
    }
}

fn new(dir: &Path, words: &[String], a: &Args) -> io::Result<i32> {
    let (title, text) = body(words, a)?;
    let made = notes::create(dir, &title.join(" "), &text.unwrap_or_default(), &author(), now_ms())?;
    println!("Made {} in {}.", made.file, nex_host::paths::tilde(dir));
    Ok(0)
}

/// The command that does `what` to note `file`, in the folder `a` was given and with `--base base`,
/// for a shell. A note's file can have any name: a cloned repository can bring one.
fn command(what: &str, file: &str, a: &Args, base: Option<&str>) -> String {
    let option = |name: &str, value: Option<&str>| value.map(|v| format!(" {name} {}", shell_quote(v, false))).unwrap_or_default();
    let options = option("--cwd", a.value("--cwd")) + &option("--base", base);
    let file = shell_quote(file, false);
    if file.starts_with('-') { format!("nex-host note {what}{options} -- {file}") } else { format!("nex-host note {what} {file}{options}") }
}

fn edit(dir: &Path, words: &[String], a: &Args) -> io::Result<i32> {
    let (name, new_text) = match body(words, a)? {
        (before, Some(t)) if before.len() == 1 => (&before[0], t),
        _ => return Err(bad(USAGE)),
    };
    if a.flag("--append") && a.value("--base").is_some() {
        return Err(bad(USAGE));
    }
    let found = named_once(dir, name)?;
    if let Some(base) = a.value("--base") {
        let old = notes::read(dir, &found.file)?;
        if notes::version(&old) == base
            && let notes::Saved::Written(note) = notes::save_over(dir, &found.file, &old, &new_text, &author(), now_ms())?
        {
            println!("Saved {}.", note.file);
            return Ok(0);
        }
        return Err(io::Error::other(format!(
            "{} has changed since you read it, so nothing was saved. Read it again with `{}` and make your change to what it says now",
            found.file,
            command("show", &found.file, a, None)
        )));
    }
    if !a.flag("--append") {
        let saved = notes::save(dir, &found.file, &new_text, &author(), now_ms())?;
        println!("Saved {}.", saved.file);
        return Ok(0);
    }
    // Appending: what's added goes after whatever the file holds when it's written, so an
    // edit made meanwhile (nex saving the note) is kept: written only over the text it read,
    // read again when that changed.
    let mut file = found.file;
    let mut tries = 0;
    let saved = loop {
        let old = notes::read(dir, &file)?;
        match notes::save_over(dir, &file, &old, &appended(old.clone(), &new_text), &author(), now_ms())? {
            notes::Saved::Written(note) => break note,
            notes::Saved::Changed { note, .. } if tries < 10 => {
                file = note.file;
                tries += 1;
            }
            notes::Saved::Changed { .. } => return Err(io::Error::other("the note kept changing while appending to it; try again")),
        }
    };
    println!("Saved {}.", saved.file);
    Ok(0)
}

/// `old` with `text` after it, on a line of its own.
fn appended(mut old: String, text: &str) -> String {
    if !old.is_empty() && !old.ends_with('\n') {
        old.push('\n');
    }
    old.push_str(text);
    old
}

fn ls(dir: &Path, json: bool) -> io::Result<i32> {
    let all = notes::list(dir)?;
    if json {
        let rows: Vec<_> = all
            .iter()
            .map(|n| {
                serde_json::json!({
                    "file": n.file, "title": n.title,
                    "started_by": n.started_by.as_ref().map(Author::label), "started_at": n.started_at,
                    "edited_by": n.edited_by.as_ref().map(Author::label), "edited_at": n.edited_at,
                    "checked": n.checked, "boxes": n.boxes,
                })
            })
            .collect();
        println!("{}", serde_json::Value::Array(rows));
        return Ok(0);
    }
    if all.is_empty() {
        println!("No notes in {} yet. Make one: nex-host note new \"TITLE\"", nex_host::paths::tilde(dir));
    }
    let now = now_ms();
    for n in &all {
        let who = n.edited_by.as_ref().map_or("edited outside nex", Author::label);
        let mut line = format!("{}\t{}\t{who} {}", n.file, n.title, age(now.saturating_sub(n.edited_at)));
        if n.boxes > 0 {
            line.push_str(&format!("\t{}/{} done", n.checked, n.boxes));
        }
        println!("{line}");
    }
    Ok(0)
}

/// `just now`, `5m ago`, `3h ago`, `2d ago`: how long ago, roughly.
fn age(ms: u64) -> String {
    match ms / 1000 {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::{age, author_in, named_once, note, remove};
    use nex_host::clis::{CLAUDE, CODEX};
    use nex_host::notes::{self, Author};
    use nex_host::proto::{SHELL_KIND, Session};
    use nex_host::util::SHELLS;

    fn run(dir: &std::path::Path, words: &[&str]) -> std::io::Result<i32> {
        let mut args: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        args.extend(["--cwd".to_string(), dir.to_string_lossy().into_owned()]);
        note(&args)
    }

    #[test]
    fn rm_deletes_by_title_and_by_file_name() {
        let dir = std::env::temp_dir().join(format!("nex-note-rm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let by = notes::Author::You;
        notes::create(&dir, "Release Plan", "", &by, 1).unwrap();
        notes::create(&dir, "Other", "", &by, 2).unwrap();
        assert_eq!(run(&dir, &["rm", "release plan"]).unwrap(), 0);
        assert_eq!(notes::list(&dir).unwrap().len(), 1);
        assert_eq!(run(&dir, &["delete", "other.md"]).unwrap(), 0);
        assert!(notes::list(&dir).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rm_of_a_title_two_notes_share_fails_and_a_file_name_picks_one() {
        let dir = std::env::temp_dir().join(format!("nex-note-rm-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let by = notes::Author::You;
        notes::create(&dir, "", "", &by, 1).unwrap();
        notes::create(&dir, "", "", &by, 2).unwrap();
        let err = run(&dir, &["rm", "Untitled"]).unwrap_err().to_string();
        assert!(err.contains("untitled.md") && err.contains("untitled-2.md"), "{err}");
        assert_eq!(notes::list(&dir).unwrap().len(), 2, "nothing deleted");
        assert_eq!(run(&dir, &["rm", "untitled-2"]).unwrap(), 0);
        let left: Vec<String> = notes::list(&dir).unwrap().into_iter().map(|n| n.file).collect();
        assert_eq!(left, ["untitled.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rm_deletes_the_note_it_resolved_not_the_one_that_took_its_name() {
        let dir = std::env::temp_dir().join(format!("nex-note-rm-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let by = notes::Author::You;
        notes::create(&dir, "Plan", "", &by, 1).unwrap();
        let found = named_once(&dir, "Plan").unwrap();
        // Between resolving and deleting: it's retitled, and a new note takes its name.
        notes::save(&dir, "plan.md", "# Roadmap\n", &by, 2).unwrap();
        notes::create(&dir, "Plan", "", &by, 3).unwrap();
        assert_eq!(remove(&dir, &found).unwrap(), "roadmap.md");
        let left: Vec<String> = notes::list(&dir).unwrap().into_iter().map(|n| n.file).collect();
        assert_eq!(left, ["plan.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rm_of_an_unknown_name_fails() {
        let dir = std::env::temp_dir().join(format!("nex-note-rm-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(run(&dir, &["rm", "nope"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An empty folder to keep notes in.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nex-note-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A note called `title`, moved into `folder`.
    fn filed(dir: &std::path::Path, title: &str, folder: &str, now: u64) -> notes::Note {
        let made = notes::create(dir, title, "", &notes::Author::You, now).unwrap();
        notes::move_if(dir, &made.file, &notes::Identity::of(&made), folder).unwrap()
    }

    fn files(dir: &std::path::Path) -> Vec<String> {
        let mut files: Vec<String> = notes::list(dir).unwrap().into_iter().map(|n| n.file).collect();
        files.sort();
        files
    }

    #[test]
    fn a_note_in_a_folder_is_named_by_path_or_name() {
        let dir = scratch("folder");
        let body = dir.join("body.txt");
        std::fs::write(&body, "# Alpha\n\nmore\n").unwrap();
        let body = body.to_string_lossy().into_owned();
        for (i, name) in ["plans/alpha.md", "plans/alpha", "alpha"].into_iter().enumerate() {
            assert_eq!(filed(&dir, "Alpha", "plans", i as u64 + 1).file, "plans/alpha.md");
            assert_eq!(run(&dir, &["show", name]).unwrap(), 0, "{name}");
            assert_eq!(run(&dir, &["edit", name, "--file", &body]).unwrap(), 0, "{name}");
            assert_eq!(notes::read(&dir, "plans/alpha.md").unwrap(), "# Alpha\n\nmore\n", "{name}");
            assert_eq!(run(&dir, &["rm", name]).unwrap(), 0, "{name}");
            assert!(files(&dir).is_empty(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rm_of_a_name_in_two_folders_fails_and_a_path_picks_one() {
        let dir = scratch("folders-twice");
        filed(&dir, "Alpha", "plans", 1);
        filed(&dir, "Alpha", "work", 2);
        let body = dir.join("body.txt");
        std::fs::write(&body, "replaced\n").unwrap();
        let body = body.to_string_lossy().into_owned();
        for args in [&["rm", "alpha"][..], &["edit", "alpha", "--file", &body], &["edit", "alpha", "--append", "--file", &body]] {
            let err = run(&dir, args).unwrap_err().to_string();
            assert!(err.contains("2 notes are called") && err.contains("plans/alpha.md") && err.contains("work/alpha.md"), "{err}");
        }
        assert_eq!(files(&dir), ["plans/alpha.md", "work/alpha.md"], "nothing deleted");
        for file in files(&dir) {
            assert_eq!(notes::read(&dir, &file).unwrap(), "# Alpha\n", "{file}");
        }
        assert_eq!(run(&dir, &["rm", "plans/alpha"]).unwrap(), 0);
        assert_eq!(files(&dir), ["work/alpha.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bare_name_shared_with_a_note_at_the_top_is_refused() {
        let dir = scratch("folders-and-top");
        filed(&dir, "Alpha", "plans", 1);
        notes::create(&dir, "Alpha", "", &notes::Author::You, 2).unwrap();
        let body = dir.join("body.txt");
        std::fs::write(&body, "# Alpha\n\nreplaced\n").unwrap();
        let body = body.to_string_lossy().into_owned();
        // Twice: a first one that worked would leave the second a single note to take.
        for args in [&["rm", "alpha"][..], &["rm", "alpha"], &["edit", "alpha", "--file", &body]] {
            let err = run(&dir, args).unwrap_err().to_string();
            assert!(
                err.contains("2 notes are called") && err.contains("(alpha.md, plans/alpha.md)") | err.contains("(plans/alpha.md, alpha.md)"),
                "{err}"
            );
        }
        assert_eq!(files(&dir), ["alpha.md", "plans/alpha.md"], "nothing deleted");
        // With `.md` it is the one at the top.
        assert_eq!(run(&dir, &["edit", "alpha.md", "--file", &body]).unwrap(), 0);
        assert_eq!(notes::read(&dir, "plans/alpha.md").unwrap(), "# Alpha\n");
        assert_eq!(run(&dir, &["rm", "alpha.md"]).unwrap(), 0);
        assert_eq!(files(&dir), ["plans/alpha.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_with_md_never_reaches_into_a_folder() {
        let dir = scratch("folder-md");
        filed(&dir, "Plan", "archive", 1);
        let body = dir.join("body.txt");
        std::fs::write(&body, "replaced\n").unwrap();
        let body = body.to_string_lossy().into_owned();
        let err = run(&dir, &["edit", "plan.md", "--file", &body]).unwrap_err().to_string();
        assert!(err.contains("no note"), "{err}");
        assert_eq!(notes::read(&dir, "archive/plan.md").unwrap(), "# Plan\n");
        // Deleted twice by the same name: the second finds nothing.
        filed(&dir, "Alpha", "plans", 2);
        notes::create(&dir, "Alpha", "", &notes::Author::You, 3).unwrap();
        assert_eq!(run(&dir, &["rm", "alpha.md"]).unwrap(), 0);
        let err = run(&dir, &["rm", "alpha.md"]).unwrap_err().to_string();
        assert!(err.contains("no note"), "{err}");
        assert_eq!(files(&dir), ["archive/plan.md", "plans/alpha.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_with_a_new_title_keeps_the_note_in_its_folder() {
        let dir = scratch("folder-retitle");
        filed(&dir, "Alpha", "plans", 1);
        let body = dir.join("body.txt");
        std::fs::write(&body, "# Beta\n").unwrap();
        assert_eq!(run(&dir, &["edit", "plans/alpha", "--file", &body.to_string_lossy()]).unwrap(), 0);
        assert_eq!(files(&dir), ["plans/beta.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A session of `kind`, with `running` typed at its prompt.
    fn session(kind: &str, running: Option<&str>) -> Session {
        serde_json::from_value(serde_json::json!({
            "id": "a1b2c3d4", "kind": kind, "name": "builder", "cwd": "/", "argv": [], "pid": 1, "started": 0,
            "last_output": 0, "last_input": 0, "status": "idle", "running": running,
        }))
        .unwrap()
    }

    fn agent(name: &str, kind: &str) -> Author {
        Author::Agent { name: name.into(), cli: Some(kind.into()) }
    }

    #[test]
    fn what_you_type_in_a_shell_nex_host_runs_is_yours() {
        assert_eq!(author_in(Some(&session(SHELL_KIND, None)), None), Author::You);
        for shell in SHELLS.into_iter().chain(["nu"]) {
            assert_eq!(author_in(Some(&session(shell, None)), None), Author::You, "{shell}");
        }
        assert_eq!(author_in(None, None), Author::You, "a terminal of your own");
    }

    #[test]
    fn an_agent_is_the_author_wherever_it_runs() {
        assert_eq!(author_in(Some(&session("claude", None)), Some(CLAUDE)), agent("builder", "claude"));
        assert_eq!(author_in(Some(&session("gemini", None)), None), agent("builder", "gemini"), "one nex-host has no tell for");
        // Typed at a shell's prompt, or in a terminal nex-host doesn't run.
        assert_eq!(author_in(Some(&session(SHELL_KIND, None)), Some(CLAUDE)), agent("Claude Code", "claude"));
        assert_eq!(author_in(Some(&session(SHELL_KIND, Some("codex"))), None), agent("Codex", "codex"));
        assert_eq!(author_in(None, Some(CODEX)), agent("Codex", "codex"));
    }

    #[test]
    fn ages() {
        assert_eq!(age(10_000), "just now");
        assert_eq!(age(5 * 60_000), "5m ago");
        assert_eq!(age(3 * 3_600_000), "3h ago");
        assert_eq!(age(2 * 86_400_000), "2d ago");
    }
}
