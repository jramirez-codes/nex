//! The balls running along the connectors: one for each message between a parent and its
//! child, down the line to the child or up it to the parent.

/// The balls in flight.
#[derive(Debug, Default)]
pub(in crate::agents::view) struct Balls {}
