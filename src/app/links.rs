//! Opening a `nex://agent/<host>/<agent-id>` link (`crate::link`): connect to the host if the
//! window works on one and isn't connected yet (the connect screen, with its login prompts; a
//! host the link chose waits for the user to tap Connect), show the Agents pane, then the
//! agent's pane, as tapping its card does. The platform hands the links over
//! (`platform::opened_links`); this is the same for every OS. A link whose host or agent turns
//! out not to exist, that the host doesn't answer for, or whose login fails or is given up,
//! ends in a toast.

use std::time::{Duration, Instant};

use crate::agents::model::{AgentKey, Source};
use crate::app::App;
use crate::app::ssh::hosts::direct_target;
use crate::link::AgentLink;
use crate::remote::RemoteError;
use crate::remote::SshTarget;
use crate::remote::host::{HostError, State};

/// How long (egui seconds) a link waits for its host to list its agents, or to send a list
/// newer than the link, before giving up.
const LINK_WAIT_SECS: f64 = 20.0;
/// How soon a link that is still waiting for its host's agents looks again.
const LINK_RECHECK: Duration = Duration::from_millis(250);

/// A link still being opened: waiting for its host to connect, or for the host's agents to
/// come in.
#[derive(Clone, Debug)]
pub(in crate::app) struct PendingLink {
    pub(in crate::app) link: AgentLink,
    /// The connect screen was pointed at the link's host (once only).
    pub(in crate::app) asked_connect: bool,
    /// A login has been under way since the link asked for the host.
    pub(in crate::app) login_seen: bool,
    /// When (egui seconds, `ctx.input(|i| i.time)`) the host was found and its agents were
    /// first looked for.
    pub(in crate::app) waiting_since: Option<f64>,
    /// When it arrived: a host's list from before then may not have the agent yet (one just
    /// started, whose notification was tapped at once).
    pub(in crate::app) arrived: Instant,
}

impl App {
    /// Act on the links the platform opened nex with since the last frame, and carry on with
    /// one still being opened. Runs every frame, the connect screen's too.
    pub(in crate::app) fn handle_links(&mut self, ctx: &egui::Context) {
        for text in crate::platform::opened_links(ctx) {
            self.open_link(ctx, &text);
        }
        self.advance_link(ctx);
    }

    /// Start opening the link `text` (it replaces one still being opened). A text that isn't
    /// a link nex opens says why in a toast.
    pub(in crate::app) fn open_link(&mut self, ctx: &egui::Context, text: &str) {
        let link = match AgentLink::parse(text) {
            Ok(link) => link,
            Err(e) => return self.drop_link(ctx, format!("Can't open that link: {e}")),
        };
        if link.is_local() {
            return self.drop_link(ctx, "nex links open agents on ssh hosts; this one names this device".into());
        }
        // Without watching the hosts' agents there is no list to find it in.
        if !self.cfg.ssh_agents {
            return self
                .drop_link(ctx, format!("Can't open agent {}: watching agents on ssh hosts is off (ssh-agents = false in the config)", link.agent));
        }
        // A destination (`user@host…`) that doesn't read as one can't be filled into the form.
        if link.host.contains('@') && crate::app::connect::parse_destination(&link.host).is_none() {
            return self.drop_link(ctx, format!("Can't open that link: {}", crate::link::LinkError::BadHost));
        }
        eprintln!("nex: links: looking for agent {} on {}", link.agent, link.host);
        self.launch.link = Some(PendingLink { link, asked_connect: false, login_seen: false, waiting_since: None, arrived: Instant::now() });
    }

    /// Take the pending link (`launch.link`) a step further: connect, wait, or show the agent.
    fn advance_link(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.launch.link.clone() else { return };
        let PendingLink { link, asked_connect, login_seen, waiting_since, arrived } = pending;
        let now = ctx.input(|i| i.time);

        let Some(target) = self.link_target(ctx, &link, asked_connect, login_seen) else { return };
        let waiting_since = self.wait_in_agents_pane(waiting_since, now);
        if let Some(pane) = self.linked_agent(&target, &link.agent) {
            eprintln!("nex: links: showing agent {} on {}", link.agent, link.host);
            self.launch.link = None;
            return self.focus_agent(ctx, pane);
        }
        match self.why_no_agent(&target, &link, arrived, now - waiting_since > LINK_WAIT_SECS) {
            Some(text) => self.drop_link(ctx, text),
            // Waiting for the host's (newer) list: look again soon.
            None => ctx.request_repaint_after(LINK_RECHECK),
        }
    }

    /// The host `link` names. `None` when there is nothing more to do this frame: a login was
    /// followed (the thin client isn't connected yet), or the link was dropped.
    fn link_target(&mut self, ctx: &egui::Context, link: &AgentLink, asked_connect: bool, login_seen: bool) -> Option<SshTarget> {
        if !self.connect.active {
            let found = self.watched_host_named(link);
            if found.is_none() {
                self.drop_link(ctx, format!("No host {} in nex: open a pane on it first", link.host));
            }
            return found;
        }
        let Some(host) = self.connect.host.clone() else {
            self.follow_login(ctx, link, asked_connect, login_seen);
            return None;
        };
        // Connected, with no tabs: the shell ended at once and the connect screen is back
        // (`App::replace_ended_tab`), waiting for a tap. Nothing to open the agent in.
        if self.tabs.is_empty() {
            self.drop_link(ctx, format!("The shell on {} ended, so agent {} wasn't opened", host.server.host, link.agent));
            return None;
        }
        if !self.connect.is_connected_to(&link.host) {
            eprintln!("nex: links: {} also goes by: {}", host.server, host.names.join(" "));
            self.drop_link(ctx, format!("nex is connected to {}, not {}", host.server, link.host));
            return None;
        }
        Some(direct_target(&host))
    }

    /// The watched host by the name the link gives it, else by another of its names (a short
    /// one for a full one).
    fn watched_host_named(&self, link: &AgentLink) -> Option<SshTarget> {
        let hosts: Vec<SshTarget> = {
            let mut v = Vec::new();
            self.ssh.remote_hosts.for_each_snapshot(|t, _| v.push(t.clone()));
            v
        };
        let found = hosts.iter().find(|t| link.names_host([t.host(), t.destination.as_str()])).or_else(|| {
            hosts.iter().find(|t| {
                let bare = link.host.rsplit('@').next().unwrap_or(&link.host);
                crate::link::same_machine(bare, [t.host()]) && (!link.host.contains('@') || link.names_host([t.destination.as_str()]))
            })
        });
        found.cloned()
    }

    /// Show the Agents pane, once: the first time the link's host is found (`waiting_since` is
    /// still `None`). Returns when the wait for the agent began.
    fn wait_in_agents_pane(&mut self, waiting_since: Option<f64>, now: f64) -> f64 {
        if waiting_since.is_none() {
            if !self.tabs.home_shown() && !self.home_is_files() {
                self.toggle_agents_tab();
            }
            if let Some(p) = self.launch.link.as_mut() {
                p.waiting_since = Some(now);
            }
        }
        waiting_since.unwrap_or(now)
    }

    /// The card of the agent with id `agent` on `target`, if the tracker has it.
    fn linked_agent(&mut self, target: &SshTarget, agent: &str) -> Option<AgentKey> {
        self.track_agents();
        self.agents.tracker.agents().iter().find_map(|a| match &a.source {
            Source::Remote { target: t, session, .. } if t == target && session.eq_ignore_ascii_case(agent) => Some(a.pane),
            _ => None,
        })
    }

    /// Why the agent isn't there, as the text to drop the link with, or `None` to keep waiting
    /// for the host's list. A live host's list only counts once it is newer than the link
    /// (`arrived`; the host sends one at least every 15 s).
    fn why_no_agent(&self, target: &SshTarget, link: &AgentLink, arrived: Instant, timed_out: bool) -> Option<String> {
        // The list is read once: whether it is newer than the link and whether it has the agent
        // come from the same one (a list newer than the one the tracker had may have it: the
        // tracker catches up next frame).
        let (state, updated, listed) = self
            .ssh
            .remote_hosts
            .with_snapshot_of(target, |s| (s.state.clone(), s.updated, s.sessions.iter().any(|x| x.id.eq_ignore_ascii_case(&link.agent))))
            .unwrap_or((State::Connecting, None, false));
        match state {
            State::Live if timed_out || (!listed && updated.is_some_and(|u| u >= arrived)) => {
                Some(format!("No agent {} on {}", link.agent, link.host))
            }
            State::Live => None,
            // Nothing will change without the user: say so at once.
            State::Failed(e @ (HostError::Remote(RemoteError::NeedsLogin) | HostError::Unsupported(_))) => {
                Some(format!("Couldn't reach {} to find agent {}: {e}", link.host, link.agent))
            }
            // The watch tries again after a pause (`watch`'s backoff): wait for it, as for a
            // host still connecting.
            State::Failed(e) if timed_out => Some(format!("Couldn't reach {} to find agent {}: {e}", link.host, link.agent)),
            State::Failed(_) => None,
            State::Connecting if timed_out => Some(format!("{} didn't list its agents in time, so agent {} can't be shown", link.host, link.agent)),
            State::Connecting => None,
        }
    }

    /// The thin client isn't connected: point the connect screen at the link's host (unless a
    /// login has already started: that one is the link's), then watch the login it leads to. One that fails, or is given up, drops the link with a
    /// toast; one that stopped for the password keeps it (the user types it and taps Connect).
    /// A form waiting for the tap needs no repaints.
    fn follow_login(&mut self, ctx: &egui::Context, link: &AgentLink, asked_connect: bool, login_seen: bool) {
        let Some(pending) = self.launch.link.as_mut() else { return };
        if !asked_connect {
            if self.connect.login_started() {
                // A login already under way is the link's own: it is followed as one the link
                // asked for, and its end (connected, failed, or the trust prompt turned down)
                // settles the link, without pointing the form anywhere else. One only about to
                // start (a saved profile's form, on a cold start) isn't: `connect_to` below
                // keeps it for the same host and stops it for another.
                pending.asked_connect = true;
                pending.login_seen = true;
            } else {
                pending.asked_connect = self.connect.connect_to(&link.host);
            }
        } else if self.connect.logging_in() {
            pending.login_seen = true;
        } else if login_seen {
            if self.connect.wants_password() && self.connect.form_names(&link.host) {
                pending.login_seen = false;
            } else {
                self.drop_link(ctx, format!("Couldn't connect to {}, so agent {} wasn't opened", link.host, link.agent));
            }
        }
    }

    /// Give up on the link being opened, if any, saying why in a toast and on the log.
    fn drop_link(&mut self, ctx: &egui::Context, why: String) {
        eprintln!("nex: links: not opened: {why}");
        self.launch.link = None;
        self.toast_long(ctx, why);
    }
}
