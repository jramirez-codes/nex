//! What the rest of nex-host stands on, and which knows nothing about it (except `testing.rs`,
//! which makes `proto` messages for the tests). The library
//! re-exports each file at its root (`nex_host::paths`, `nex_host::util`, …), and that's how
//! they're used.
//!
//! ```text
//! plumbing/
//!   paths.rs     where nex-host keeps its files (~/.nex, ~/.nex/run); start here
//!   sys.rs       the raw system calls used in more than one place, each a safe function:
//!                terminal size and modes, file lock, signals, process groups
//!   tree.rs      the processes a program started, and ending them with it
//!   util.rs      small helpers for both sides: a lock a panicked thread left poisoned, the
//!                clock, shell quoting, durations, a file's first line, the home folder
//!   awake.rs     time awake and time on the clock: when the computer was suspended
//!   testing.rs   what the tests share (lib, daemon and end-to-end): waiting, temp folders,
//!                messages
//! ```

pub mod awake;
pub mod paths;
#[cfg(unix)]
pub mod sys;
#[doc(hidden)]
pub mod testing;
#[cfg(unix)]
pub mod tree;
pub mod util;
