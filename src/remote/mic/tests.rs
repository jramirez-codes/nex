//! Tests for the host scripts, run with a local `sh`, and for the pieces of sharing.

use super::*;
use crate::remote::SshTarget;
use crate::remote::mic::scripts::{install_script, wait_script};
use crate::remote::mic::share::{Links, silence};
#[cfg(target_os = "linux")]
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(target_os = "linux")]
use std::process::{Child, Stdio};
#[cfg(target_os = "linux")]
use std::time::Instant;

fn home(name: &str) -> PathBuf {
    let h = std::env::temp_dir().join(format!("nex-mic-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&h);
    std::fs::create_dir_all(&h).unwrap();
    h
}

fn sh(home: &Path, script: &str) -> String {
    let out = Command::new("sh").args(["-c", script]).env("HOME", home).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn install_and_remove_keep_the_users_config() {
    let h = home("rc");
    let rc = h.join(".asoundrc");
    let mine = "pcm.mine {\n  type hw\n  card 1\n}\n";
    std::fs::write(&rc, mine).unwrap();
    assert_eq!(sh(&h, &install_script()).trim(), "ok");
    assert_eq!(sh(&h, &install_script()).trim(), "ok");
    let installed = std::fs::read_to_string(&rc).unwrap();
    assert!(installed.starts_with(mine));
    assert_eq!(installed.matches(MARK).count(), 1, "{installed}");
    assert!(installed.contains(&format!("infile \"{}/.nex/mic.fifo\"", h.display())), "{installed}");
    assert!(installed.contains(&format!("rate {}", audio::RATE)));
    assert!(h.join(".nex").is_dir());
    sh(&h, &remove_script());
    assert_eq!(std::fs::read_to_string(&rc).unwrap().trim_end(), mine.trim_end());
    std::fs::remove_dir_all(&h).unwrap();
}

/// The setup's early exits (an older version's ALSA check exited 0 when it passed) must
/// not stop it before it says what the host has.
#[test]
fn setup_reports_a_mode() {
    let h = home("setup");
    let out = sh(&h, &setup_script());
    match parse_setup(&out) {
        Ok(Mode::Alsa) => assert!(h.join(".asoundrc").exists()),
        // PipeWire takes out a block left by an ALSA share.
        Ok(Mode::PipeWire) => {
            std::fs::create_dir_all(h.join(".nex")).unwrap();
            sh(&h, &install_script());
            assert_eq!(parse_setup(&sh(&h, &setup_script())), Ok(Mode::PipeWire));
            assert!(!h.join(".asoundrc").exists());
        }
        Err(MicError::NotLinux | MicError::NoAlsa) => assert!(!cfg!(target_os = "linux") || out.contains("no-alsa")),
        Err(e) => panic!("{e}: {out}"),
    }
    std::fs::remove_dir_all(&h).unwrap();
}

#[test]
fn remove_deletes_a_file_it_made() {
    let h = home("made");
    sh(&h, &install_script());
    sh(&h, &remove_script());
    assert!(!h.join(".asoundrc").exists());
    sh(&h, &remove_script());
    std::fs::remove_dir_all(&h).unwrap();
}

#[cfg(target_os = "linux")]
fn start_waiting(h: &Path) -> Child {
    Command::new("sh").args(["-c", &wait_script()]).env("HOME", h).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
}

#[cfg(target_os = "linux")]
fn wait_for(path: &Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(start.elapsed() < Duration::from_secs(5), "no {}", path.display());
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The waiting session, run here with a local `sh` standing in for ssh and a reader
/// standing in for a program opening the mic. Linux only, as the hosts it runs on are:
/// `remove_script` finds a waiting session through `/proc`, so elsewhere the next one is
/// never ended and this waits forever (it hung the v0.11.0 macOS release).
#[test]
#[cfg(target_os = "linux")]
fn wait_script_streams_whole_blocks_until_the_reader_closes() {
    let h = home("wait");
    std::fs::create_dir_all(h.join(".nex")).unwrap();
    let fifo = h.join(".nex").join("mic.fifo");
    let mut child = start_waiting(&h);
    wait_for(&fifo);
    let mut reader = std::fs::File::open(&fifo).unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    // Its name is gone once a program has it open, ready for the next session.
    assert!(!fifo.exists());
    let mut next = start_waiting(&h);
    wait_for(&fifo);
    let mut stdin = child.stdin.take().unwrap();
    // Written in odd pieces, read in whole blocks: ALSA would pad a short read.
    let audio: Vec<u8> = (0..BLOCK).map(|i| i as u8).collect();
    for piece in audio.chunks(333) {
        stdin.write_all(piece).unwrap();
        stdin.flush().unwrap();
    }
    let mut got = vec![0u8; BLOCK as usize];
    assert_eq!(reader.read(&mut got).unwrap(), BLOCK as usize);
    assert_eq!(got, audio);
    drop(reader);
    // The next write hits the closed pipe and the session ends, leaving the next
    // session's FIFO in place.
    let _ = stdin.write_all(&vec![0u8; 65536]);
    let _ = stdin.flush();
    drop(stdin);
    assert!(!child.wait().unwrap().success());
    assert!(fifo.exists());
    // Its ssh gone, the next session would wait forever: removing ends it.
    sh(&h, &remove_script());
    assert!(!next.wait().unwrap().success());
    assert!(std::fs::read_dir(h.join(".nex")).unwrap().next().is_none());
    std::fs::remove_dir_all(&h).unwrap();
}

#[test]
fn links_follow_programs_recording_from_the_node() {
    // `pw-link -m -l -o` as a recorder comes and goes.
    let lines = [
        ("+alsa_output.pci:monitor_FL", false),
        ("+  |-> pw-record:input_FL", false),
        ("+nex_mic:capture_MONO", false),
        ("+pw-record:monitor_MONO", false),
        ("*nex_mic:capture_MONO", false),
        ("+  |-> pw-record:input_MONO", true),
        ("*nex_mic:capture_MONO", true),
        ("   |-> pw-record:input_MONO", true),
        ("*nex_mic:capture_MONO", true),
        ("+  |-> arecord:input_MONO", true),
        ("-  |-> pw-record:input_MONO", true),
        ("-pw-record:monitor_MONO", true),
        ("*nex_mic:capture_MONO", true),
        ("-  |-> arecord:input_MONO", false),
        ("*nex_mic_other:capture_MONO", false),
        ("+  |-> pw-record:input_MONO", false),
    ];
    let mut links = Links::default();
    for (line, live) in lines {
        assert_eq!(links.line(line), live, "{line}");
    }
}

#[test]
fn scripts_go_through_ssh_as_one_word() {
    let t = SshTarget { opts: vec!["-p".into(), "2222".into()], destination: "me@host".into() };
    let args = t.batch_args(&wait_script());
    assert_eq!(&args[args.len() - 3..args.len() - 1], ["--", "me@host"]);
    let last = args.last().unwrap();
    assert!(last.starts_with("sh -c 'f=\"$HOME/.nex/mic.fifo\""), "{last}");
    assert!(args.iter().any(|a| a == "BatchMode=yes"));
}

/// Over nex's own connection a script goes through the login shell as one `sh -c` word.
#[test]
fn direct_scripts_reach_sh_whole() {
    let h = home("direct");
    let script = wait_script();
    // The login shell (here `sh`) hands the script, quotes and all, to the `sh` it runs.
    let echo = crate::remote::ssh::sh_command(&format!("cat <<'NEX_EOF'\n{script}\nNEX_EOF"));
    assert_eq!(sh(&h, &echo).trim_end(), script);
    std::fs::remove_dir_all(&h).unwrap();
}

#[test]
fn lead_is_whole_samples() {
    assert_eq!(silence(LEAD).len(), (audio::RATE as usize * LEAD.as_millis() as usize / 1000) * 2);
    assert_eq!(BLOCK, 4000);
}
