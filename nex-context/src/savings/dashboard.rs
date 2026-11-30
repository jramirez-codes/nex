//! `nex-context savings`: what the ledger adds up to, by Today, Last 7 days and All time.
//!
//! STUB: a later part writes it.

use std::io::Write;
use std::path::Path;

/// The `savings` flags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Add a per-tool breakdown to each bucket.
    pub verbose: bool,
    /// Print JSON instead of the text dashboard.
    pub json: bool,
    /// Price USD at this model's input price (default [`crate::savings::pricing::DEFAULT_MODEL`]).
    pub model: Option<String>,
    /// Days are UTC days instead of local ones.
    pub utc: bool,
    /// Delete the ledger instead of showing it.
    pub reset: bool,
}

/// Run `savings` over the ledger in `dir` (`None`: no ledger dir is known) at `now` (seconds
/// since the Unix epoch), writing to `out`.
pub fn run(opts: &Options, dir: Option<&Path>, now: i64, out: &mut dyn Write) -> crate::Result<()> {
    let _ = (opts, dir, now, out);
    Err(crate::Error::NotImplemented("nex-context savings"))
}
