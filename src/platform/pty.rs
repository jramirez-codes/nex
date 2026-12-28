//! Reading what a terminal's program tells nex through its pty.

/// `pty` with its output scanned for OSC 7 directories, notifications and agent tags (see
/// `terminal::osc7`). Unix reads a second handle on the pty; elsewhere there's none to read,
/// so `pty` runs as it is and the slots stay empty.
#[cfg(unix)]
pub fn scan_pty(
    pty: alacritty_terminal::tty::Pty,
    slot: crate::terminal::osc7::Slot,
    alert: crate::terminal::osc7::Alert,
    agent: crate::terminal::osc7::AgentSlot,
    program: crate::terminal::osc7::ProgramSlot,
) -> std::io::Result<crate::terminal::osc7::ScanPty> {
    crate::terminal::osc7::ScanPty::new(pty, slot, alert, agent, program)
}

#[cfg(not(unix))]
pub fn scan_pty(
    pty: alacritty_terminal::tty::Pty,
    _slot: crate::terminal::osc7::Slot,
    _alert: crate::terminal::osc7::Alert,
    _agent: crate::terminal::osc7::AgentSlot,
    _program: crate::terminal::osc7::ProgramSlot,
) -> std::io::Result<alacritty_terminal::tty::Pty> {
    Ok(pty)
}
