//! nex's own links: `nex://agent/<host>/<agent-id>` names an agent's pane, so that a tap on
//! one anywhere (a notification, a browser, a chat) opens nex on it. `<host>` names the
//! machine the way nex does (an ssh host as its panes, the config or the connect screen name
//! it; `local` for this machine), `<agent-id>` is the `nex-host` session id (`nex-host ls`).
//! Both are percent-decoded. This is only the reading of the text, and of what the OS opened
//! nex with ([`link_in_launch`]); the platform hands links over (`crate::platform::opened_links`)
//! and the app acts on them (`app/links.rs`).

use std::fmt;

use crate::uri::percent_decode;

/// The scheme, without `://`.
pub const SCHEME: &str = "nex";

/// The name a link gives this machine, rather than an ssh host.
pub const LOCAL_HOST: &str = "local";

/// `nex://agent/<host>/<agent-id>`: show that agent's pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentLink {
    /// The machine, decoded: `devbox`, `jr@devbox`, `jr@devbox:2222`, or [`LOCAL_HOST`].
    pub host: String,
    /// The `nex-host` session id, decoded (`81ed8fb6`).
    pub agent: String,
}

/// Why a text isn't a link nex can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// Not a `nex://` link at all.
    OtherScheme,
    /// A `nex://` link to something other than an agent (the part after `nex://`).
    UnknownKind(String),
    /// No host after `nex://agent/`.
    MissingHost,
    /// No agent id after the host.
    MissingAgent,
    /// More path after the agent id.
    ExtraPath,
    /// The host, decoded, has a slash, a space or a control character in it, or (with no
    /// `user@`) a port or an unbracketed IPv6 address: a port needs a user (`jr@devbox:2222`).
    /// The `user@host:port` form is checked by the app.
    BadHost,
    /// The agent id, decoded, isn't letters, digits, `-`, `_` and `.`.
    BadAgent,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::OtherScheme => write!(f, "not a nex:// link"),
            LinkError::UnknownKind(kind) => write!(f, "nex can't open nex://{kind} links"),
            LinkError::MissingHost => write!(f, "the link names no host"),
            LinkError::MissingAgent => write!(f, "the link names no agent"),
            LinkError::ExtraPath => write!(f, "the link has more after the agent"),
            LinkError::BadHost => write!(f, "the link's host isn't a host name"),
            LinkError::BadAgent => write!(f, "the link's agent isn't an agent id"),
        }
    }
}

impl std::error::Error for LinkError {}

impl AgentLink {
    /// Read `nex://agent/<host>/<agent-id>`. The scheme and `agent` are matched without
    /// regard to case; a trailing `/`, a `?query` and a `#fragment` are ignored.
    pub fn parse(text: &str) -> Result<AgentLink, LinkError> {
        let text = text.trim();
        let rest =
            text.split_once("://").filter(|(scheme, _)| scheme.eq_ignore_ascii_case(SCHEME)).map(|(_, rest)| rest).ok_or(LinkError::OtherScheme)?;
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        let mut parts = rest.split('/');
        let kind = parts.next().unwrap_or_default();
        if !kind.eq_ignore_ascii_case("agent") {
            return Err(LinkError::UnknownKind(kind.to_string()));
        }
        let host = parts.next().filter(|h| !h.is_empty()).ok_or(LinkError::MissingHost)?;
        let agent = parts.next().filter(|a| !a.is_empty()).ok_or(LinkError::MissingAgent)?;
        if parts.next().is_some() {
            return Err(LinkError::ExtraPath);
        }
        let (host, agent) = (percent_decode(host), percent_decode(agent));
        if host.is_empty() || host.chars().any(|c| c == '/' || c.is_whitespace() || c.is_control()) {
            return Err(LinkError::BadHost);
        }
        if agent.is_empty() || !agent.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            return Err(LinkError::BadAgent);
        }
        let host = if host.contains('@') {
            host
        } else if let Some(v6) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
            // A bracketed IPv6 address: the form takes it without the brackets.
            v6.to_string()
        } else if host.contains(':') {
            return Err(LinkError::BadHost);
        } else {
            host
        };
        Ok(AgentLink { host, agent })
    }

    /// Whether the link names this machine rather than an ssh host.
    pub fn is_local(&self) -> bool {
        self.host.eq_ignore_ascii_case(LOCAL_HOST)
    }

    /// Whether the link's host is one of `names` (what nex calls a host: `devbox`,
    /// `jr@devbox`, `jr@devbox:2222`), case aside.
    pub fn names_host<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> bool {
        names.into_iter().any(|n| !n.is_empty() && n.eq_ignore_ascii_case(&self.host))
    }
}

/// Whether `host` (a host name or address, without user or port) names the same machine as
/// one of `names` (what nex knows the machine as: the name it connected to, the hostname the
/// machine gives itself, its addresses). A machine has many names: `devbox`,
/// `devbox.example.ts.net` (Tailscale's MagicDNS), `DevBox` (its hostname),
/// `100.64.0.7`. Names match without regard to case. A short name (no dot) matches a full one
/// that starts with it (`devbox` and `devbox.lan`, as DNS search domains do), but two full
/// names must be the same (`web.prod.example.com` isn't `web.staging.example.com`).
/// Addresses match only themselves (`::1` and `0:0::1` alike).
pub fn same_machine<'a>(host: &str, names: impl IntoIterator<Item = &'a str>) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let ip = host.parse::<std::net::IpAddr>().ok();
    names.into_iter().map(|n| n.trim_start_matches('[').trim_end_matches(']')).filter(|n| !n.is_empty()).any(|name| {
        match (ip, name.parse::<std::net::IpAddr>().ok()) {
            (Some(a), Some(b)) => a == b,
            (None, None) => {
                host.eq_ignore_ascii_case(name)
                    || ((!host.contains('.') || !name.contains('.')) && first_label(host).eq_ignore_ascii_case(first_label(name)))
            }
            _ => false,
        }
    })
}

/// A host name's first label: `devbox` of `devbox.lan`.
fn first_label(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// The `nex://` link in what the OS opened nex with (on Android, an intent): `view` is whether
/// it asks to view something (`ACTION_VIEW`), `data` its URI, and `from_history` whether it is
/// only a reopen from the recent apps, which is never a new tap. Otherwise, why there is no
/// link, for the log.
// Only Android hands nex its launches so far (`platform/android/links.rs`).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn link_in_launch(view: bool, data: Option<&str>, from_history: bool) -> Result<&str, &'static str> {
    if from_history {
        return Err("a reopen from recent apps");
    }
    if !view {
        return Err("not a link (no VIEW action)");
    }
    let data = data.ok_or("a VIEW with no URI")?;
    match data.split_once(':') {
        Some((scheme, _)) if scheme.eq_ignore_ascii_case(SCHEME) => Ok(data),
        _ => Err("not a nex: URI"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(host: &str, agent: &str) -> AgentLink {
        AgentLink { host: host.into(), agent: agent.into() }
    }

    #[test]
    fn reads_an_agent_link() {
        assert_eq!(AgentLink::parse("nex://agent/devbox/81ed8fb6"), Ok(link("devbox", "81ed8fb6")));
        assert_eq!(AgentLink::parse("  NEX://Agent/devbox/81ed8fb6/  "), Ok(link("devbox", "81ed8fb6")));
        assert_eq!(AgentLink::parse("nex://agent/jr@devbox:2222/81ed8fb6"), Ok(link("jr@devbox:2222", "81ed8fb6")));
        assert_eq!(AgentLink::parse("nex://agent/local/a00b7a74?from=widget#x"), Ok(link("local", "a00b7a74")));
    }

    #[test]
    fn a_bare_host_has_no_port() {
        assert_eq!(AgentLink::parse("nex://agent/devbox:2222/x"), Err(LinkError::BadHost));
        assert_eq!(AgentLink::parse("nex://agent/::1/x"), Err(LinkError::BadHost));
        assert_eq!(AgentLink::parse("nex://agent/[::1]:2222/x"), Err(LinkError::BadHost));
        assert_eq!(AgentLink::parse("nex://agent/[::1]/x"), Ok(link("::1", "x")));
        assert_eq!(AgentLink::parse("nex://agent/%5B::1%5D/x"), Ok(link("::1", "x")));
        assert_eq!(AgentLink::parse("nex://agent/jr@devbox:2222/x"), Ok(link("jr@devbox:2222", "x")));
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(AgentLink::parse("nex://agent/jr%40devbox/81ed%2Dfb6"), Ok(link("jr@devbox", "81ed-fb6")));
        // A bad escape is kept as it is, and then isn't an agent id.
        assert_eq!(AgentLink::parse("nex://agent/devbox/81%zz"), Err(LinkError::BadAgent));
    }

    #[test]
    fn other_schemes_are_not_nex_links() {
        for text in ["https://agent/devbox/81ed8fb6", "file:///tmp/x", "nex:agent/devbox/81ed8fb6", "nexx://agent/a/b", "", "agent/devbox/81ed8fb6"] {
            assert_eq!(AgentLink::parse(text), Err(LinkError::OtherScheme), "{text:?}");
        }
    }

    #[test]
    fn partial_links_say_what_is_missing() {
        assert_eq!(AgentLink::parse("nex://"), Err(LinkError::UnknownKind(String::new())));
        assert_eq!(AgentLink::parse("nex://pane/devbox/1"), Err(LinkError::UnknownKind("pane".into())));
        assert_eq!(AgentLink::parse("nex://agent"), Err(LinkError::MissingHost));
        assert_eq!(AgentLink::parse("nex://agent/"), Err(LinkError::MissingHost));
        assert_eq!(AgentLink::parse("nex://agent//81ed8fb6"), Err(LinkError::MissingHost));
        assert_eq!(AgentLink::parse("nex://agent/devbox"), Err(LinkError::MissingAgent));
        assert_eq!(AgentLink::parse("nex://agent/devbox/"), Err(LinkError::MissingAgent));
        assert_eq!(AgentLink::parse("nex://agent/devbox/81ed8fb6/more"), Err(LinkError::ExtraPath));
    }

    #[test]
    fn bad_parts_are_refused() {
        assert_eq!(AgentLink::parse("nex://agent/dev%20box/81ed8fb6"), Err(LinkError::BadHost));
        assert_eq!(AgentLink::parse("nex://agent/dev%2Fbox/81ed8fb6"), Err(LinkError::BadHost));
        assert_eq!(AgentLink::parse("nex://agent/devbox/81ed%2F8fb6"), Err(LinkError::BadAgent));
        assert_eq!(AgentLink::parse("nex://agent/devbox/rm%20-rf"), Err(LinkError::BadAgent));
    }

    #[test]
    fn matches_hosts_by_any_name() {
        let l = link("DevBox", "81ed8fb6");
        assert!(l.names_host(["jr@devbox", "devbox"]));
        // An unknown host matches nothing.
        assert!(!l.names_host(["prod", "jr@prod"]));
        assert!(!l.names_host([""]));
        assert!(!l.is_local());
        assert!(link("Local", "x").is_local());
    }

    #[test]
    fn finds_the_link_in_a_launch() {
        assert_eq!(link_in_launch(true, Some("nex://agent/devbox/81ed8fb6"), false), Ok("nex://agent/devbox/81ed8fb6"));
        assert_eq!(link_in_launch(true, Some("NEX://agent/a/b"), false), Ok("NEX://agent/a/b"));
        // A reopen from recents is never a new tap, whatever it carries.
        assert!(link_in_launch(true, Some("nex://agent/devbox/81ed8fb6"), true).is_err());
        // The launcher's MAIN intent, a VIEW of something else, a VIEW of nothing.
        assert!(link_in_launch(false, None, false).is_err());
        assert!(link_in_launch(true, Some("https://example.com"), false).is_err());
        assert!(link_in_launch(true, Some("nexx://agent/a/b"), false).is_err());
        assert!(link_in_launch(true, None, false).is_err());
    }

    #[test]
    fn errors_say_why() {
        for e in [LinkError::OtherScheme, LinkError::UnknownKind("pane".into()), LinkError::MissingAgent] {
            assert!(!e.to_string().is_empty());
        }
    }

    #[test]
    fn one_machine_by_its_many_names() {
        let names = ["devbox.example.ts.net", "DevBox", "100.64.0.7", "2001:db8::1"];
        for host in ["devbox", "DEVBOX", "devbox.example.ts.net", "devbox.lan", "100.64.0.7", "2001:db8:0::1", "[2001:db8::1]"] {
            assert!(same_machine(host, names), "{host}");
        }
        for host in ["dev", "devbox2", "box.example.ts.net", "100.64.0.70", "127.0.0.1"] {
            assert!(!same_machine(host, names), "{host}");
        }
        // An address doesn't match a name (nor a name's first label an address's).
        assert!(!same_machine("100", ["100.64.0.7"]));
        assert!(!same_machine("100.64.0.7", ["devbox"]));
        assert!(!same_machine("devbox", [""]));
    }

    #[test]
    fn full_names_match_only_in_full() {
        // A short name matches a full one, either way round...
        assert!(same_machine("web", ["web.prod.example.com"]));
        assert!(same_machine("web.prod.example.com", ["WEB"]));
        // ...but two full names that only share their first label are two machines.
        assert!(!same_machine("web.prod.example.com", ["web.staging.example.com"]));
        assert!(!same_machine("devbox.lan", ["devbox.example.ts.net"]));
        assert!(same_machine("Web.Prod.Example.com", ["web.prod.example.com"]));
    }
}
