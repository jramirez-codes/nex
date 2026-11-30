//! This machine's microphone, shared with the host a pane's `ssh` is connected to, as that
//! host's default microphone. Programs there that record from the default mic (Claude Code's
//! voice mode, `arecord`, SoX) then hear this machine's mic. The host needs nothing installed.
//!
//! The host's ALSA has no clock of its own to read a FIFO by, so where it can, nex makes the
//! mic a real source in the host's sound server instead:
//!
//! ```text
//! PipeWire:  mic ─(audio.rs)─▶ nex ─▶ ssh ─▶ pw-cat (an Audio/Source node, made the default)
//!                                          ─▶ PipeWire ─▶ the program (ALSA, Pulse or PipeWire)
//! ALSA only: mic ─(audio.rs)─▶ nex ─▶ ssh ─▶ dd ─▶ ~/.nex/mic.fifo
//!                                          ─▶ ALSA "file" plugin (pcm.!default capture) ─▶ the program
//! ```
//!
//! **PipeWire** ([`pipewire_script`](scripts::pipewire_script)): one session runs `pw-cat`, which PipeWire reads at the
//! graph's pace (silence when nex sends nothing), and `pw-link -m`, whose output tells nex
//! when a program links to the source. nex records only while one is linked, and starts each
//! recording with [`LEAD`] of silence, a cushion against the network's jitter.
//!
//! **ALSA** ([`wait_script`](scripts::wait_script)), for hosts without PipeWire: a *waiting* session makes the FIFO
//! and opens it for writing, which blocks until a program opens the mic. Then it removes the
//! FIFO's name, says `ready`, and copies its stdin into it; only then does nex start recording
//! (and start the next waiting session, so the program can open the mic again right away).
//! When the program closes the mic, `dd` gets a broken pipe and the session ends. ALSA's file
//! plugin doesn't wait for a full read: what the FIFO lacks it fills with silence. So `dd`
//! writes whole [`BLOCK`]s, `arecord`'s own read size, which ALSA gets in one read.
//!
//! Each script runs over one of two connections ([`Transport`]): the system `ssh` with the
//! pane's options, or, for the host the window connects to itself (Android, which has no
//! `ssh`), a channel of nex's own client (`remote::ssh`).
//!
//! - `scripts.rs`: the shell scripts run on the host (setup, install/remove the `~/.asoundrc`
//!   block, the PipeWire and ALSA sessions).
//! - `share.rs`: sharing at runtime: [`Share`], its `Worker` thread, sessions and recordings.

mod scripts;
mod share;
#[cfg(test)]
mod tests;

pub use share::{Event, Share};

use std::time::Duration;

use crate::remote::RemoteError;
use crate::remote::audio::{self, CaptureError};
use crate::remote::mic::scripts::{remove_script, setup_script};
use crate::remote::transport::Transport;

/// The first line of nex's block in `~/.asoundrc`, and the last.
const MARK: &str = "# Added by nex: microphone";
const END_MARK: &str = "# End of nex microphone";

/// The PipeWire node nex's microphone is on the host.
const NODE: &str = "nex_mic";

/// Bytes `dd` writes into the FIFO at a time: 125 ms, the period `arecord` reads by default
/// (a quarter of its 500 ms buffer). Under `PIPE_BUF`, so each one arrives whole.
const BLOCK: u32 = audio::RATE / 8 * 2;

/// Silence sent ahead of each recording on PipeWire, so audio arriving a little late (the
/// network) is already queued when PipeWire reads it, rather than replaced by silence. It
/// delays the whole recording by as much, so this much at its end is still on the way when
/// the program stops. 120 ms still had drops on a LAN; 200 ms had none.
const LEAD: Duration = Duration::from_millis(200);

/// What the remote host can't do, or why sharing stopped.
#[derive(Debug, PartialEq, Eq)]
pub enum MicError {
    /// The connection failed, or the host wants a password nex's connection can't answer.
    Remote(RemoteError),
    /// Only Linux hosts have ALSA.
    NotLinux,
    /// The host has no ALSA library (`libasound.so.2`), so no program there can record.
    NoAlsa,
    /// This machine's microphone couldn't be opened.
    Capture(CaptureError),
}

impl From<RemoteError> for MicError {
    fn from(e: RemoteError) -> Self {
        MicError::Remote(e)
    }
}

impl std::fmt::Display for MicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Remote(RemoteError::NeedsLogin) => f.write_str("the host wants a password"),
            Self::Remote(RemoteError::Other(e)) => f.write_str(e),
            Self::NotLinux => f.write_str("only Linux hosts can use a shared microphone"),
            Self::NoAlsa => f.write_str("the host has no ALSA library (libasound2)"),
            Self::Capture(e) => write!(f, "{e}"),
        }
    }
}

/// How the host gets the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    PipeWire,
    Alsa,
}

/// Runs a short script on the host and returns its output.
fn run(transport: &Transport, script: &str) -> Result<String, MicError> {
    Ok(String::from_utf8_lossy(&transport.output(script, None)?).into_owned())
}

/// Check the host and get it ready. Blocks: run it on a worker thread.
fn setup(transport: &Transport) -> Result<Mode, MicError> {
    parse_setup(&run(transport, &setup_script())?)
}

fn parse_setup(out: &str) -> Result<Mode, MicError> {
    match out.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some("pipewire") => Ok(Mode::PipeWire),
        Some("ok") => Ok(Mode::Alsa),
        Some("not-linux") => Err(MicError::NotLinux),
        Some("no-alsa") => Err(MicError::NoAlsa),
        _ => Err(RemoteError::from("the host didn't finish setting up the microphone").into()),
    }
}

/// Take nex's block back out of the host's `~/.asoundrc`. Blocks: run it on a worker thread.
pub fn remove(transport: &Transport) -> Result<(), MicError> {
    run(transport, &remove_script()).map(|_| ())
}
