//! A command running on the host, its input and output as plain `Read` / `Write`, moved to
//! and from its channel by a task on the ssh runtime.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use nex_host::util::Locked;
use russh::ChannelMsg;
use russh::client;

use super::wake::runtime;

/// How many chunks of a [`Output::Held`] command's output may wait for its reader.
const OUTPUT_AHEAD: usize = 16;

/// How a command's output waits for its reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// Kept until it's read, however much there is: a reader that falls behind never holds
    /// anything else back (a terminal pane, which may print faster than it's drawn).
    Kept,
    /// At most [`OUTPUT_AHEAD`] chunks ahead of its reader; past that the channel isn't read,
    /// so the host is held back instead of output piling up in memory (a download). russh
    /// reads every channel of a connection in one loop, so while such a reader lags, the
    /// connection's other channels wait too: only for a reader that keeps up, such as one
    /// writing to a file. Nor can it answer the check after a wake ([`super::woke`]), which
    /// then leaves it to its keepalives.
    Held,
}

/// A command running on the host: what it prints ([`ExecReader`]), what it reads
/// ([`ExecWriter`]; dropping it ends its input), its exit status once it has ended, and a way
/// to end it from outside ([`ExecCloser`]).
pub struct Exec {
    pub reader: ExecReader,
    pub writer: ExecWriter,
    pub status: Arc<Mutex<Option<u32>>>,
    pub closer: ExecCloser,
}

/// Ends a command from outside: sends it `SIGTERM` and closes its channel. Ending its input
/// isn't always enough (a command blocked opening a FIFO never reads it). Cheap to clone.
#[derive(Clone)]
pub struct ExecCloser {
    close: Arc<tokio::sync::Notify>,
}

impl ExecCloser {
    /// End the command. Returns at once; does nothing once it has ended.
    pub fn close(&self) {
        // A permit is kept if the task isn't waiting right now, so this is never missed.
        self.close.notify_one();
    }
}

impl Exec {
    /// Start the tasks that move the channel's data to `reader` (as `output` says) and
    /// `writer`'s data to it, until the channel closes, `killed` says the connection is dead,
    /// or the closer is used. A held channel counts itself in `backed_up` (its connection's)
    /// while it waits for its reader.
    pub(super) fn start(
        channel: russh::Channel<client::Msg>,
        mut killed: tokio::sync::watch::Receiver<bool>,
        output: Output,
        backed_up: Arc<AtomicUsize>,
    ) -> Exec {
        let ahead = match output {
            Output::Kept => tokio::sync::Semaphore::MAX_PERMITS,
            Output::Held => OUTPUT_AHEAD,
        };
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(ahead);
        let (in_tx, mut in_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let status = Arc::new(Mutex::new(None));
        let exit = status.clone();
        let (mut read, write) = channel.split();
        let write = Arc::new(write);
        let close = Arc::new(tokio::sync::Notify::new());
        let closing = close.clone();
        // Input goes on a task of its own: sending it can wait for the host to open its window,
        // which takes russh reading the connection, which may be waiting for the output task
        // below to take this channel's output.
        let input = {
            let write = write.clone();
            runtime().spawn(async move {
                while let Some(bytes) = in_rx.recv().await {
                    if write.data_bytes(bytes).await.is_err() {
                        return;
                    }
                }
                let _ = write.eof().await;
            })
        };
        runtime().spawn(async move {
            // Ends only when the connection is found dead (not when the client is dropped).
            let dead = async move {
                if killed.wait_for(|dead| *dead).await.is_err() {
                    std::future::pending::<()>().await;
                }
            };
            tokio::pin!(dead);
            // The closer was used: the command is ended once the loop is left.
            let mut closed = false;
            // A chunk of output waiting for room, the channel unread meanwhile.
            let mut pending: Option<Vec<u8>> = None;
            let mut waiting = Waiting { count: backed_up, on: false };
            loop {
                waiting.set(output == Output::Held && pending.is_some());
                tokio::select! {
                    () = &mut dead => break,
                    () = closing.notified() => {
                        closed = true;
                        break;
                    }
                    permit = out_tx.reserve(), if pending.is_some() => match permit {
                        Ok(permit) => {
                            if let Some(chunk) = pending.take() {
                                permit.send(chunk);
                            }
                        }
                        // Once the reader is gone, output is just dropped until the end.
                        Err(_) => pending = None,
                    },
                    msg = read.wait(), if pending.is_none() => match msg {
                        Some(ChannelMsg::Data { data }) => pending = Some(data.to_vec()),
                        Some(ChannelMsg::ExitStatus { exit_status }) => {
                            *exit.locked() = Some(exit_status);
                        }
                        Some(ChannelMsg::Close) | None => break,
                        Some(_) => {}
                    },
                }
            }
            input.abort();
            if closed {
                // Let go of the output first: russh may be stuck handing this channel more of
                // it (its loop waits while the channel's buffer is full), and until it moves on
                // it takes nothing else, this signal included, once its own queue is full.
                drop(read);
                drop(pending);
                let _ = write.signal(russh::Sig::TERM).await;
                let _ = write.close().await;
            }
            // Dropping `out_tx` ends the reader.
        });
        Exec { reader: ExecReader { rx: out_rx, pending: Vec::new(), at: 0 }, writer: ExecWriter { tx: in_tx }, status, closer: ExecCloser { close } }
    }
}

/// Counts a held channel among its connection's backed-up ones while it waits for its
/// reader (see [`Output::Held`]), and stops counting it when dropped.
struct Waiting {
    count: Arc<AtomicUsize>,
    on: bool,
}

impl Waiting {
    fn set(&mut self, on: bool) {
        if on != self.on {
            if on {
                self.count.fetch_add(1, Ordering::Relaxed);
            } else {
                self.count.fetch_sub(1, Ordering::Relaxed);
            }
            self.on = on;
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.set(false);
    }
}

#[cfg(test)]
impl Exec {
    /// A command with no connection behind it, for tests: it prints `output` and then runs
    /// until its closer is used, as one that never ends by itself would.
    pub fn hanging(output: &[u8]) -> Exec {
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(OUTPUT_AHEAD);
        let (in_tx, _) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let close = Arc::new(tokio::sync::Notify::new());
        let closing = close.clone();
        let _ = out_tx.try_send(output.to_vec());
        runtime().spawn(async move {
            closing.notified().await;
            // Dropping `out_tx` ends the reader, as the closed channel does.
            drop(out_tx);
        });
        Exec {
            reader: ExecReader { rx: out_rx, pending: Vec::new(), at: 0 },
            writer: ExecWriter { tx: in_tx },
            status: Arc::default(),
            closer: ExecCloser { close },
        }
    }
}

/// A command's output. Reads block until something arrives, and return 0 once it has ended.
/// They must not happen on the ssh runtime's own threads (they panic there).
pub struct ExecReader {
    rx: tokio::sync::mpsc::Receiver<Vec<u8>>,
    pending: Vec<u8>,
    at: usize,
}

impl Read for ExecReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.pending.len() {
            match self.rx.blocking_recv() {
                Some(data) => {
                    self.pending = data;
                    self.at = 0;
                }
                None => return Ok(0),
            }
        }
        let n = buf.len().min(self.pending.len() - self.at);
        buf[..n].copy_from_slice(&self.pending[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// A command's input. Writes never block (they queue for the channel); one fails once the
/// command has ended.
#[derive(Clone)]
pub struct ExecWriter {
    tx: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}

impl Write for ExecWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tx.send(buf.to_vec()).map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the command has ended"))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hanging_command_ends_when_closed() {
        let Exec { mut reader, closer, .. } = Exec::hanging(b"hi\n");
        let mut buf = [0u8; 8];
        assert_eq!(reader.read(&mut buf).unwrap(), 3);
        closer.close();
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn exec_reader_hands_out_chunks_then_ends() {
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let mut r = ExecReader { rx, pending: Vec::new(), at: 0 };
        tx.try_send(b"hello".to_vec()).unwrap();
        tx.try_send(b" world".to_vec()).unwrap();
        drop(tx);
        let mut buf = [0u8; 3];
        assert_eq!(r.read(&mut buf).unwrap(), 3);
        assert_eq!(&buf, b"hel");
        let mut rest = Vec::new();
        r.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"lo world");
    }
}
