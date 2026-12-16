//! The pane an agent is shown on: attaching and letting go, its keys and its size, and what
//! it is sent when it has fallen behind.

use std::io::Write;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use alacritty_terminal::term::test::TermSize;
use nex_host::proto;

use super::{Agent, Client, Inner, Out, Phase};
use crate::daemon::{pty, redraw};
use crate::util::{Locked, now_ms};

/// What a pane that fell behind is reset with, after [`proto::RESET_MODES`], before its
/// screen is drawn again: the scroll region, insert mode off, wrap on, origin mode off, and
/// the G0/G1 character sets back to ASCII with G0 in use (the dropped output may have left
/// it in DEC line drawing, which would draw letters as box pieces). The redraw that follows
/// doesn't restore them: a program that had its own scroll region, insert mode or origin
/// mode on finds them reset, and `RESET_MODES` doesn't touch them.
const RESYNC_MODES: &str = "\x1b[r\x1b[4l\x1b[?7h\x1b[?6l\x1b(B\x1b)B\x0f";

impl Agent {
    /// Show this agent on a pane's connection, `cols` by `rows`: the pane it was on (if any)
    /// is let go, `ack` (the reply to the pane's request) is sent, the screen is resized to
    /// fit and sent, then output flows. Returns the token that identifies this attachment,
    /// or `None` (with nothing sent) if the agent has ended.
    ///
    /// `ack` goes out under the same lock as the takeover, so once a pane has its reply it
    /// is the one attached: a pane attaching after it takes over from it, never the reverse.
    pub fn attach(self: &Arc<Self>, tx: &pty::Writer, ack: Vec<u8>, token: u64, cols: u16, rows: u16) -> Option<u64> {
        let mut inner = self.inner.locked();
        if inner.exit.is_some() || inner.phase != Phase::Awake {
            return None;
        }
        self.idle_since.store(0, Ordering::Relaxed);
        if let Some(old) = inner.client.take() {
            let _ = old.tx.send(Out::Close("[attached in another pane]".into()));
        }
        let _ = tx.send(Out::Bytes(ack));
        self.resize_locked(&mut inner, cols, rows);
        let title = self.meta.locked().title.clone();
        let _ = tx.send(Out::Bytes(redraw::screen(&inner.screen.term, title.as_deref())));
        let me = Arc::downgrade(self);
        tx.on_resync(move || me.upgrade()?.resync(token));
        inner.client = Some(Client { token, tx: tx.clone() });
        self.attached.store(true, Ordering::Relaxed);
        self.meta.locked().bell = false;
        Some(token)
    }

    /// What the pane attached with `token` is sent once it has caught up after its output was
    /// dropped (see [`pty::Writer`]): modes reset (the dropped output may have turned some
    /// off) and the scroll region, then the whole screen. `None` if it isn't attached any more.
    fn resync(&self, token: u64) -> Option<Vec<u8>> {
        let inner = self.inner.locked();
        let c = inner.client.as_ref().filter(|c| c.token == token)?;
        // Under the lock, so output queued after this goes out after it.
        c.tx.caught_up();
        let title = self.meta.locked().title.clone();
        let mut out = format!("{}{RESYNC_MODES}", proto::RESET_MODES).into_bytes();
        out.extend(redraw::screen(&inner.screen.term, title.as_deref()));
        Some(out)
    }

    /// Let go of the pane attached with `token`, if it still is.
    pub fn detach(&self, token: u64) {
        let mut inner = self.inner.locked();
        if inner.client.as_ref().is_some_and(|c| c.token == token) {
            inner.client = None;
            self.attached.store(false, Ordering::Relaxed);
            self.idle_since.store(0, Ordering::Relaxed);
        }
    }

    /// Keys from the pane attached with `token` (a pane that has been taken over is ignored).
    pub fn input(&self, token: u64, bytes: &[u8]) {
        if !self.is_current(token) {
            return;
        }
        let _ = (&*self.pty()).write_all(bytes);
        self.last_input.store(now_ms(), Ordering::Relaxed);
        self.idle_since.store(0, Ordering::Relaxed);
    }

    pub fn resize(&self, token: u64, cols: u16, rows: u16) {
        let mut inner = self.inner.locked();
        if inner.client.as_ref().is_some_and(|c| c.token == token) {
            self.resize_locked(&mut inner, cols, rows);
        }
    }

    fn is_current(&self, token: u64) -> bool {
        self.inner.locked().client.as_ref().is_some_and(|c| c.token == token)
    }

    fn resize_locked(&self, inner: &mut Inner, cols: u16, rows: u16) {
        let (cols, rows) = (cols.max(2), rows.max(1));
        if (cols, rows) == (inner.screen.cols, inner.screen.rows) {
            return;
        }
        inner.screen.term.resize(TermSize::new(cols as usize, rows as usize));
        inner.screen.cols = cols;
        inner.screen.rows = rows;
        pty::set_size(self.pty().as_raw_fd(), cols, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::{self, Term};
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    #[test]
    fn a_resync_leaves_line_drawing_and_insert_mode() {
        use alacritty_terminal::event::VoidListener;
        // Output cut off in DEC line drawing (G0 directly, or G1 shifted in), and in insert mode.
        for cut in ["\x1b(0", "\x1b)0\x0e", "\x1b[4h"] {
            let mut term = Term::new(term::Config::default(), &TermSize::new(20, 5), VoidListener);
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            parser.advance(&mut term, cut.as_bytes());
            parser.advance(&mut term, format!("{}{RESYNC_MODES}\x1b[Hqx\x1b[Hy", proto::RESET_MODES).as_bytes());
            let row = &term.grid()[Line(0)];
            assert_eq!((row[Column(0)].c, row[Column(1)].c), ('y', 'x'), "{cut:?}");
        }
    }
}
