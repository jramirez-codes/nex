//! Sharing at runtime: [`Share`], its [`Worker`] thread, the sessions it runs on the host and
//! the recordings it streams into them.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::remote::audio::{self, Capture};
use crate::remote::error::{last_line, needs_login};
use crate::remote::mic::scripts::{pipewire_script, wait_script};
use crate::remote::mic::{LEAD, MicError, Mode, NODE, remove, setup};
use crate::remote::ssh::host::RemoteHost;
use crate::remote::transport::{Process, Running, Transport};
use crate::remote::{RemoteError, SshTarget};

/// Follows `pw-link -m -l -o`: is any program linked to (recording from) nex's node?
///
/// Each line starts with a mark (`+` added, `-` removed, `*` changed, ` ` as it was), then
/// either an output port, `node:port`, or a link from the port above it, `  |-> node:port`.
#[derive(Default)]
pub(super) struct Links {
    /// The port above is one of nex's node's.
    ours: bool,
    peers: HashSet<String>,
}

impl Links {
    /// Read one line of `pw-link`'s output; returns whether anything is recording now.
    pub(super) fn line(&mut self, line: &str) -> bool {
        let (mark, rest) = match line.chars().next() {
            Some(c @ ('+' | '-' | '*' | '=' | ' ')) => (c, &line[1..]),
            _ => (' ', line),
        };
        let body = rest.trim_start();
        if let Some(peer) = body.strip_prefix("|->") {
            if self.ours {
                let peer = peer.trim().to_string();
                if mark == '-' {
                    self.peers.remove(&peer);
                } else {
                    self.peers.insert(peer);
                }
            }
        } else if !body.starts_with("|<-") && !body.is_empty() {
            self.ours = body.strip_prefix(NODE).is_some_and(|p| p.starts_with(':'));
            if self.ours && mark == '-' {
                self.peers.clear();
            }
        }
        !self.peers.is_empty()
    }
}

/// What a [`Share`] reports, in order.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// The host is set up and waiting for a program to open the mic.
    Waiting,
    /// A program there opened the mic: this machine's mic is recording and streaming.
    Live,
    /// Sharing stopped for good (it doesn't retry). Not sent when stopped with [`Share::stop`].
    Failed(MicError),
}

/// The sessions running now (each with its [`Session::key`]), to end when stopping.
type Sessions = Arc<Mutex<Vec<(u64, Running)>>>;

/// Tells sessions apart in [`Sessions`].
static NEXT_KEY: AtomicU64 = AtomicU64::new(0);

/// The microphone shared with one host, from a worker thread, until stopped or dropped.
pub struct Share {
    stop: Arc<AtomicBool>,
    sessions: Sessions,
    pub events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
}

impl Share {
    /// Set up `target` and start waiting for programs there to open the mic. `wake` is called
    /// after each event, to repaint the window.
    pub fn start(target: SshTarget, wake: impl Fn() + Send + 'static) -> Self {
        Self::start_via(Transport::Ssh(target), wake)
    }

    /// Like [`start`](Self::start), for the host the window is connected to itself, over
    /// nex's own connection to it.
    pub fn start_direct(host: Arc<RemoteHost>, wake: impl Fn() + Send + 'static) -> Self {
        Self::start_via(Transport::Nex(host), wake)
    }

    fn start_via(transport: Transport, wake: impl Fn() + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let sessions = Sessions::default();
        let (tx, events) = mpsc::channel();
        let worker = Worker { transport, stop: stop.clone(), sessions: sessions.clone(), tx, wake: Box::new(wake) };
        match std::thread::Builder::new().name("nex-mic-share".into()).spawn(move || worker.run()) {
            Ok(thread) => Self { stop, sessions, events, thread: Some(thread) },
            Err(e) => {
                let (tx, rx) = mpsc::channel();
                let _ = tx.send(Event::Failed(RemoteError::Other(e.to_string()).into()));
                Self { stop, sessions, events: rx, thread: None }
            }
        }
    }

    /// Stop sharing: end the sessions (and with them any recording). The worker then takes
    /// nex's block back out of the host's `~/.asoundrc` and finishes; dropping the `Share`
    /// does this too.
    pub fn halt(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut sessions) = self.sessions.lock() {
            for (_, running) in sessions.iter_mut() {
                running.end();
            }
        }
    }

    /// The worker has finished, host cleaned up (after [`halt`](Self::halt)).
    pub fn done(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.halt();
    }
}

/// One session running a script on the host. Dropping it ends it.
struct Session {
    /// Its entry in [`Sessions`].
    key: u64,
    sessions: Sessions,
    stdin: Option<Box<dyn Write + Send>>,
    stdout: Option<Box<dyn Read + Send>>,
    /// Everything it writes to stderr, once it has ended (`ssh` only: a command on nex's own
    /// connection has none).
    stderr: Option<Receiver<String>>,
}

impl Session {
    fn kill(&mut self) {
        self.stdin.take();
        let running = self.sessions.lock().ok().and_then(|mut s| {
            let at = s.iter().position(|(k, _)| *k == self.key)?;
            Some(s.swap_remove(at).1)
        });
        if let Some(running) = running {
            running.stop();
        }
    }

    /// End the session and return what it wrote to stderr. That ends when the host ends the
    /// session, which a host that has stopped answering never does: it isn't waited for long.
    fn finish(mut self) -> String {
        self.kill();
        self.stderr.take().and_then(|r| r.recv_timeout(Duration::from_secs(2)).ok()).unwrap_or_default()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Why a session ended before it was asked to. One that ran a long time and then ended with
/// nothing to say (the connection dropped, say) isn't a failure to count against retrying.
fn ended(session: Session, started: Instant, fallback: &str) -> Result<(), MicError> {
    let err = session.finish();
    if needs_login(&err) {
        return Err(RemoteError::NeedsLogin.into());
    }
    match last_line(&err) {
        None if started.elapsed() > Duration::from_secs(30) => Ok(()),
        why => Err(RemoteError::Other(why.unwrap_or_else(|| fallback.into())).into()),
    }
}

/// This machine's mic, recording, and the audio it sends.
struct Recording {
    capture: Capture,
    audio: Receiver<Vec<u8>>,
}

impl Recording {
    fn start() -> Result<Self, MicError> {
        let (tx, audio) = mpsc::channel();
        Ok(Self { capture: Capture::start(tx).map_err(MicError::Capture)?, audio })
    }

    /// The next chunk of audio, waiting up to `wait`. A mic that stopped (unplugged, or
    /// switched) is opened again.
    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, MicError> {
        if self.capture.failed() {
            std::thread::sleep(Duration::from_millis(200));
            *self = Self::start()?;
        }
        match self.audio.recv_timeout(wait) {
            Ok(chunk) => Ok(Some(chunk)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                *self = Self::start()?;
                Ok(None)
            }
        }
    }
}

/// `d` of silence in the wire format.
pub(super) fn silence(d: Duration) -> Vec<u8> {
    vec![0; (u128::from(audio::RATE) * d.as_millis() / 1000) as usize * 2]
}

struct Worker {
    transport: Transport,
    stop: Arc<AtomicBool>,
    sessions: Sessions,
    tx: Sender<Event>,
    wake: Box<dyn Fn() + Send>,
}

/// Sessions that end without a program opening the mic, in a row, before giving up.
const MAX_FAILURES: u32 = 3;

impl Worker {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        (self.wake)();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn run(self) {
        let mode = match setup(&self.transport) {
            Ok(mode) => mode,
            Err(e) => {
                if !self.stopped() {
                    self.send(Event::Failed(e));
                }
                return;
            }
        };
        let mut failures = 0;
        // ALSA: the session waiting for the next program, started while one records.
        let mut next = None;
        while !self.stopped() {
            let result = match mode {
                Mode::PipeWire => self.serve_pipewire(),
                Mode::Alsa => self.serve_alsa(&mut next),
            };
            match result {
                Ok(()) => failures = 0,
                Err(_) if self.stopped() => break,
                Err(e @ (MicError::Remote(RemoteError::NeedsLogin) | MicError::Capture(_))) => {
                    self.send(Event::Failed(e));
                    break;
                }
                Err(e) => {
                    failures += 1;
                    if failures >= MAX_FAILURES {
                        self.send(Event::Failed(e));
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
        drop(next);
        let _ = remove(&self.transport);
    }

    /// Start `script` on the host, with its stdin and stdout for us and its stderr collected.
    fn spawn(&self, script: &str) -> Result<Session, MicError> {
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        let Process { stdin, stdout, stderr, running } = self.transport.spawn(script, true)?;
        let session = Session { key, sessions: self.sessions.clone(), stdin, stdout: Some(stdout), stderr };
        if let Ok(mut s) = self.sessions.lock() {
            s.push((key, running));
        }
        // `Share::halt` sets the flag before ending the sessions, so if it ran before this
        // one was stored, the flag shows it here.
        if self.stopped() {
            drop(session);
            return Err(RemoteError::from("stopped").into());
        }
        if session.stdin.is_none() || session.stdout.is_none() {
            return Err(RemoteError::from("couldn't talk to ssh").into());
        }
        Ok(session)
    }

    /// One PipeWire session: the source stays up, and the mic records while something
    /// records from it, until the session ends.
    fn serve_pipewire(&self) -> Result<(), MicError> {
        let mut session = self.spawn(&pipewire_script())?;
        let started = Instant::now();
        let stdout = session.stdout.take().expect("spawn checks stdout");
        let (line_tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line_tx.send(line).is_err() {
                    break;
                }
            }
        });
        let fallback = "the host stopped sharing the microphone";
        let mut links = Links::default();
        let mut live = false;
        // Until `ready`, `pw-link`'s first listing may come first.
        loop {
            match lines.recv_timeout(Duration::from_millis(200)) {
                Ok(l) if l.trim() == "ready" => break,
                Ok(l) => live = links.line(&l),
                Err(RecvTimeoutError::Timeout) if self.stopped() => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return ended(session, started, fallback),
            }
        }
        self.send(Event::Waiting);
        let mut stdin = session.stdin.take().expect("spawn checks stdin");
        let mut recording: Option<Recording> = None;
        // [`LEAD`] is still to be sent ahead of the recording's first audio.
        let mut lead = false;
        loop {
            if self.stopped() {
                return Ok(());
            }
            // While recording, only look; otherwise wait here for something to link. Then take
            // every line that's waiting before acting on where they leave things.
            let mut line = if recording.is_some() {
                lines.try_recv()
            } else {
                lines.recv_timeout(Duration::from_millis(200)).map_err(|e| match e {
                    RecvTimeoutError::Timeout => TryRecvError::Empty,
                    RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                })
            };
            loop {
                match line {
                    Ok(l) => live = links.line(&l),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        drop(stdin);
                        return ended(session, started, fallback);
                    }
                }
                line = lines.try_recv();
            }
            match (&mut recording, live) {
                (None, true) => {
                    recording = Some(Recording::start()?);
                    lead = true;
                    self.send(Event::Live);
                }
                (Some(_), false) => {
                    recording = None;
                    self.send(Event::Waiting);
                }
                (Some(r), true) => {
                    // Everything that's ready, then back to look at the links.
                    let mut wait = Duration::from_millis(20);
                    while let Some(mut chunk) = r.next(wait)? {
                        // The cushion goes with the first audio, not when the mic opens: the
                        // time it takes to open would use it up.
                        if std::mem::take(&mut lead) {
                            chunk.splice(0..0, silence(LEAD));
                        }
                        if stdin.write_all(&chunk).and_then(|()| stdin.flush()).is_err() {
                            drop(stdin);
                            return ended(session, started, fallback);
                        }
                        wait = Duration::ZERO;
                    }
                }
                (None, false) => {}
            }
        }
    }

    /// One ALSA waiting session: wait for a program to open the mic, then stream until it
    /// closes it. `next` is the session waiting for the program after it, if one was started.
    fn serve_alsa(&self, next: &mut Option<Session>) -> Result<(), MicError> {
        let mut session = match next.take() {
            Some(s) => s,
            None => self.spawn(&wait_script())?,
        };
        self.send(Event::Waiting);
        let started = Instant::now();
        let mut line = String::new();
        let read = BufReader::new(session.stdout.take().expect("spawn checks stdout")).read_line(&mut line);
        if line.trim() != "ready" {
            let fallback = read.err().map_or_else(|| "the host stopped waiting for the microphone".into(), |e| e.to_string());
            return ended(session, started, &fallback);
        }
        if self.stopped() {
            return Ok(());
        }
        // The program may close the mic and open it again straight away (a probe first, say):
        // the next FIFO is ready for it.
        *next = self.spawn(&wait_script()).ok();
        let mut stdin = session.stdin.take().expect("spawn checks stdin");
        let mut recording = Recording::start()?;
        self.send(Event::Live);
        let mut last = Instant::now();
        loop {
            if self.stopped() {
                return Ok(());
            }
            let chunk = match recording.next(Duration::from_millis(100))? {
                Some(chunk) => chunk,
                // The mic has gone quiet (it's being opened again): keep the program's reads
                // moving with silence, and find out when it closes the mic.
                None if last.elapsed() > Duration::from_millis(300) => silence(Duration::from_millis(100)),
                None => continue,
            };
            last = Instant::now();
            // The program closed the mic: the session is ending.
            if stdin.write_all(&chunk).and_then(|()| stdin.flush()).is_err() {
                return Ok(());
            }
        }
    }
}
