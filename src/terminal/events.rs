//! What comes from the PTY thread: the [`EventProxy`] that forwards the emulator's events
//! and wakes the UI, and the [`Terminal`] methods that act on them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::vte::ansi::Rgb;

use super::{Terminal, osc7, window_size};
use crate::config::Config;
use crate::render;

/// Forwards terminal events from the PTY thread to the UI thread and wakes egui up.
#[derive(Clone)]
pub struct EventProxy {
    pub(super) tx: Sender<Event>,
    /// Set once the window exists (the first shell is started before it; see
    /// [`Terminal::spawn_early`]). Until then events just queue up for the first frame.
    pub(super) ctx: Arc<OnceLock<egui::Context>>,
    /// Whether the pane is on screen. New output in a hidden pane (a background tab) doesn't
    /// repaint the window; it's picked up whenever the next frame runs anyway.
    pub(super) visible: Arc<AtomicBool>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let visible = self.visible.load(Ordering::Relaxed);
        // Bells, replies the program waits on and exit are handled promptly even when hidden;
        // plain output isn't repainted for at all, and a title only shows in the tab strip, so
        // a quarter second late is fine (Claude Code retitles several times a second, which
        // N background agents would turn into a window that never stops repainting).
        let repaint = match &event {
            Event::Wakeup => visible.then_some(Duration::ZERO),
            Event::Title(_) | Event::ResetTitle | Event::MouseCursorDirty | Event::CursorBlinkingChange => {
                Some(if visible { Duration::ZERO } else { HIDDEN_TITLE_REPAINT })
            }
            _ => Some(Duration::ZERO),
        };
        let _ = self.tx.send(event);
        if let Some(delay) = repaint
            && let Some(ctx) = self.ctx.get()
        {
            if delay.is_zero() {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(delay);
            }
        }
    }
}

/// How soon a hidden pane's new title is drawn: it shows in the tab strip, but a quarter
/// second late is fine.
const HIDDEN_TITLE_REPAINT: Duration = Duration::from_millis(250);

/// How long a frame that sent keys to a shell waits for their echo, so it is drawn in that
/// same frame instead of the next one (see [`Terminal::await_echo`]).
pub const ECHO_WAIT: Duration = Duration::from_millis(3);

impl Terminal {
    /// Act on one event from the PTY thread.
    fn handle_event(&mut self, ctx: &egui::Context, cfg: &Config, event: Event) {
        if matches!(event, Event::Wakeup) {
            self.generation += 1;
            self.last_output = Instant::now();
        }
        match event {
            Event::Title(title) if self.run_marker(&title) => {}
            Event::Title(title) => {
                self.refresh_process_info_for_title();
                self.osc_title_owner.clone_from(&self.process);
                if self.in_remote_session()
                    && let Some(dir) = osc7::title_dir(&title)
                {
                    self.title_dir = Some((self.foreground_pid(), dir.to_string()));
                }
                self.osc_title = Some(title);
                self.rebuild_title();
            }
            Event::ResetTitle => {
                self.osc_title = None;
                self.rebuild_title();
            }
            Event::ClipboardStore(_, text) => ctx.copy_text(text),
            Event::ClipboardLoad(..) => {} // Reading the clipboard via OSC 52 is not allowed.
            Event::ColorRequest(index, format) => {
                let color = {
                    let term = self.term.lock();
                    term.colors()[index]
                };
                let rgb = color.unwrap_or_else(|| {
                    let c = render::default_indexed_color(index, cfg);
                    Rgb { r: c.r(), g: c.g(), b: c.b() }
                });
                self.write(format(rgb).into_bytes());
            }
            Event::PtyWrite(text) => self.write(text.into_bytes()),
            Event::TextAreaSizeRequest(format) => {
                let text = format(window_size(self.size, self.cell_px));
                self.write(text.into_bytes());
            }
            Event::Bell => {
                self.bell_at = Some(Instant::now());
                self.attention = true;
            }
            Event::ChildExit(_) | Event::Exit => self.exited = true,
            Event::MouseCursorDirty | Event::CursorBlinkingChange | Event::Wakeup => {}
        }
    }

    /// Drain events produced by the PTY thread since the last frame.
    pub fn process_events(&mut self, ctx: &egui::Context, cfg: &Config) {
        while let Ok(event) = self.events.try_recv() {
            self.handle_event(ctx, cfg, event);
        }
        if self.alert.take() {
            self.attention = true;
        }
        self.flush_pending_command();
    }

    /// If input was sent since the last call, wait up to `timeout` for the program's output
    /// (its echo) and handle it as [`Terminal::process_events`] does, so the frame that sent
    /// a key also draws what it typed. Returns whether output arrived. Returns at once when
    /// nothing was typed.
    pub fn await_echo(&mut self, ctx: &egui::Context, cfg: &Config, timeout: Duration) -> bool {
        if !std::mem::take(&mut self.awaiting_echo) {
            return false;
        }
        // The PTY thread sends `Wakeup` after it has parsed new output into the grid, so once
        // one is here the echo is drawable.
        let deadline = Instant::now() + timeout;
        let mut woke = false;
        while !woke {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else { break };
            let Ok(event) = self.events.recv_timeout(left) else { break };
            woke = matches!(event, Event::Wakeup);
            self.handle_event(ctx, cfg, event);
        }
        self.process_events(ctx, cfg);
        woke
    }
}
