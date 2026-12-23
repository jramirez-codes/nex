//! The messages agents send each other, and sub-agents starting and finishing, as the Agents
//! pane shows them: a ball along the line between the two ([`Event`]).
//!
//! Every poll the app reports what each host and each agent with sub-agents says now;
//! [`Traffic`] remembers what it has seen, and turns what's new into events.

use std::collections::VecDeque;
use std::time::Instant;

use nex_host::proto::{Sent, SubAgent};

use crate::agents::model::AgentKey;

/// The most events kept: more than a view could still be about to draw.
const EVENTS_KEEP: usize = 64;

/// What an event is about, which is its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A task, a note, a sub-agent starting, or a kind this version doesn't know.
    Plain,
    /// A question.
    Ask,
    /// An answer, a report that's approved or has no verdict, a sub-agent finishing.
    Good,
    /// A report asking for changes.
    Changes,
    /// A report of a failure.
    Failed,
}

/// Something that went from one agent to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Counts up, never reused: a view draws each once by keeping the last it saw.
    pub serial: u64,
    pub from: AgentKey,
    pub to: AgentKey,
    pub tone: Tone,
    /// When it was noticed here (the hosts' clocks aren't this machine's).
    pub at: Instant,
}

/// What has been seen of the agents' messages, and the latest of them. Kept by the app, read
/// by every Agents pane.
///
/// A poll is one round: [`Traffic::host`] for each host heard from, [`Traffic::subs`] for
/// each agent whose sub-agents are known, then [`Traffic::end_round`].
#[derive(Debug, Default)]
pub struct Traffic {
    events: VecDeque<Event>,
    /// The last event's serial.
    serial: u64,
}

impl Traffic {
    /// The latest events, oldest first (their serials rise).
    pub fn events(&self) -> impl DoubleEndedIterator<Item = &Event> {
        self.events.iter()
    }

    /// Add an event, dropping the oldest beyond [`EVENTS_KEEP`].
    pub(in crate::agents) fn push(&mut self, from: AgentKey, to: AgentKey, tone: Tone, at: Instant) {
        self.serial += 1;
        self.events.push_back(Event { serial: self.serial, from, to, tone, at });
        if self.events.len() > EVENTS_KEEP {
            self.events.pop_front();
        }
    }

    /// What `host` (as [`remote_key`](crate::agents::model::remote_key) takes it) says was
    /// sent there lately. Its first report only marks its messages as seen.
    pub fn host(&mut self, _host: &str, _mail: &[Sent], _now: Instant) {}

    /// The sub-agents `lead` has now. Its first report only marks them as seen.
    pub fn subs(&mut self, _lead: AgentKey, _subs: &[SubAgent], _now: Instant) {}

    /// Every host and lead has reported: forget those that didn't, and what those that did
    /// no longer list.
    pub fn end_round(&mut self) {}

    /// Nothing shows the agents: forget everything seen, so the next reports are first ones.
    /// Serials go on from where they were.
    pub fn reset(&mut self) {
        self.events.clear();
    }
}
