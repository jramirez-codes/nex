//! Per-model input prices, for the savings dashboard's USD.
//!
//! STUB: a later part writes the table.

/// The model USD is priced at when `--model` isn't given.
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// Overrides the price (USD per million input tokens) of whichever model is selected.
pub const PRICE_ENV: &str = "NEX_CONTEXT_USD_PER_MTOK";

/// USD per million input tokens for `model`, or `None` for a model not in the table.
pub fn input_usd_per_mtok(model: &str) -> Option<f64> {
    let _ = model;
    None
}
