//! `AgentKey`: its identity and its order.

use super::*;

#[test]
fn agents_on_ssh_hosts_have_keys_no_pane_has() {
    let k = remote_key("devbox", "3fa91c0e");
    assert_eq!(k, remote_key("devbox", "3fa91c0e"), "the same card every poll");
    assert_ne!(k, remote_key("gpu", "3fa91c0e"));
    assert_eq!(k.pane(), None);
}

#[test]
fn agent_keys_are_never_panes() {
    assert_eq!(remote_key("h", "s").pane(), None);
    assert_eq!(sub_key(AgentKey::Pane(3), "a").pane(), None);
    assert_eq!(AgentKey::Pane(3).pane(), Some(3));
}

#[test]
fn agent_keys_are_stable_and_distinct() {
    let (remote, sub) = (remote_key("h", "s"), sub_key(key(3), "a"));
    assert_eq!(remote, remote_key("h", "s"));
    assert_eq!(sub, sub_key(key(3), "a"));
    assert_ne!(remote, remote_key("other", "s"));
    assert_ne!(remote, remote_key("h", "other"));
    assert_ne!(sub, sub_key(key(4), "a"));
    assert_ne!(sub, sub_key(key(3), "b"));
    assert_ne!(remote, sub);
}

#[test]
fn agent_keys_sort_panes_then_subs_then_remote() {
    let (sub, remote) = (sub_key(key(1), "a"), remote_key("h", "s"));
    assert!(AgentKey::Pane(u64::MAX) < sub);
    assert!(sub < remote);
}
