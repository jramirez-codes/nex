//! `agent-hosts.json`: the hosts with agents and the ones the shim was declined on, read and
//! written between runs.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::remote::SshTarget;

/// `agent-hosts.json`, next to the session file.
fn path() -> Option<PathBuf> {
    Some(crate::session::path()?.with_file_name("agent-hosts.json"))
}

pub(super) fn load() -> (Vec<SshTarget>, Vec<SshTarget>) {
    // Tests never reach this machine's real hosts.
    if cfg!(test) {
        return Default::default();
    }
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| from_json(&t)).unwrap_or_default()
}

pub(super) fn save(hosts: &[SshTarget], declined: &[SshTarget]) {
    if cfg!(test) {
        return;
    }
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, to_json(hosts, declined)) {
        eprintln!("nex: can't save {}: {e}", path.display());
    }
}

fn targets_to_json(hosts: &[SshTarget]) -> Vec<Value> {
    hosts.iter().map(|t| json!({ "destination": t.destination, "opts": t.opts })).collect()
}

pub(super) fn to_json(hosts: &[SshTarget], declined: &[SshTarget]) -> String {
    serde_json::to_string_pretty(&json!({ "hosts": targets_to_json(hosts), "shim_declined": targets_to_json(declined) })).unwrap_or_default()
}

fn targets_from_json(v: Option<&Value>) -> Vec<SshTarget> {
    let Some(hosts) = v.and_then(Value::as_array) else { return Vec::new() };
    hosts
        .iter()
        .filter_map(|h| {
            let destination = h.get("destination")?.as_str()?.to_string();
            let opts = h.get("opts")?.as_array()?.iter().map(|o| o.as_str().map(str::to_string)).collect::<Option<Vec<_>>>()?;
            // Only options ssh takes before a destination: nothing that could run a command.
            (!destination.starts_with('-') && opts.iter().all(|o| !o.contains('\n'))).then_some(SshTarget { opts, destination })
        })
        .collect()
}

pub(super) fn from_json(text: &str) -> (Vec<SshTarget>, Vec<SshTarget>) {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Default::default() };
    (targets_from_json(v.get("hosts")), targets_from_json(v.get("shim_declined")))
}
