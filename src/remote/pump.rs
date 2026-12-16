//! Reader threads for a pipe or a command's output: each reads `from` to its end on a thread
//! of its own and hands what it read over a channel, so the caller can wait on the channel
//! (with a timeout, or next to a Cancel) instead of blocking in `read`.
//!
//! These are blocking-I/O pump threads that live as long as the pipe does, not UI jobs: they
//! don't go through `crate::jobs`.
//!
//! A thread that can't be started is an error for the caller to pass on: a receiver that
//! ended at once would read as a script that printed nothing.

use std::io::{self, BufRead, BufReader, ErrorKind, Read};
use std::sync::mpsc::{self, Receiver};

/// How much a chunk reader reads at a time.
const CHUNK: usize = 64 * 1024;

/// Read `from` line by line (without the newline) on a thread named `name`, until it ends,
/// fails, or the receiver is dropped. A line that isn't UTF-8 ends it.
pub fn spawn_lines(name: &str, from: impl Read + Send + 'static) -> io::Result<Receiver<String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name(name.into()).spawn(move || {
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    })?;
    Ok(rx)
}

/// Read `from` a chunk at a time on a thread named `name`, until it ends, fails, or the
/// receiver is dropped. At most `bound` chunks wait in the channel: past that the thread stops
/// reading until the receiver catches up, so a slow receiver slows the read instead of
/// filling memory.
pub fn spawn_chunks(name: &str, mut from: impl Read + Send + 'static, bound: usize) -> io::Result<Receiver<Vec<u8>>> {
    let (tx, rx) = mpsc::sync_channel(bound);
    std::thread::Builder::new().name(name.into()).spawn(move || {
        let mut buf = vec![0u8; CHUNK];
        loop {
            match from.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    })?;
    Ok(rx)
}

/// Read `from` to its end on a thread named `name`: the receiver gets it all, as text, once
/// it has ended (`ssh`'s stderr, so it never blocks `ssh`).
pub fn drain(name: &str, mut from: impl Read + Send + 'static) -> io::Result<Receiver<String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name(name.into()).spawn(move || {
        let mut text = String::new();
        let _ = from.read_to_string(&mut text);
        let _ = tx.send(text);
    })?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_one_at_a_time_then_end() {
        let lines = spawn_lines("test lines", &b"one\ntwo\nthree"[..]).unwrap();
        assert_eq!(lines.iter().collect::<Vec<_>>(), ["one", "two", "three"]);
    }

    #[test]
    fn chunks_carry_every_byte_then_end() {
        let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let chunks = spawn_chunks("test chunks", std::io::Cursor::new(data.clone()), 2).unwrap();
        let got: Vec<u8> = chunks.iter().flatten().collect();
        assert_eq!(got, data);
    }

    /// The reader stays at most `bound` chunks ahead of a receiver that doesn't take them.
    #[test]
    fn chunks_wait_for_a_slow_receiver() {
        struct Counted(std::sync::Arc<std::sync::atomic::AtomicUsize>);
        impl Read for Counted {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                buf[0] = b'x';
                Ok(1)
            }
        }
        let reads = std::sync::Arc::default();
        let chunks = spawn_chunks("test bound", Counted(std::sync::Arc::clone(&reads)), 2).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        // Two waiting in the channel, and one read held until there is room.
        assert!(reads.load(std::sync::atomic::Ordering::Relaxed) <= 3);
        drop(chunks);
    }

    #[test]
    fn drain_hands_over_everything_once_ended() {
        let text = drain("test drain", &b"err\nmore\n"[..]).unwrap();
        assert_eq!(text.recv().unwrap(), "err\nmore\n");
    }
}
