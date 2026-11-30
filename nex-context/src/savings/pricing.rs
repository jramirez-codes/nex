//! Per-model input prices, for the savings dashboard's USD.

/// The model USD is priced at when `--model` isn't given.
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

/// Overrides the price (USD per million input tokens) of whichever model is selected.
pub const PRICE_ENV: &str = "NEX_CONTEXT_USD_PER_MTOK";

/// Anthropic first-party API prices; set NEX_CONTEXT_USD_PER_MTOK when yours differ.
/// Checked 2026-11-30. claude-haiku-5-5 is $0.10 for prompts up to 100K tokens, $0.50 beyond;
/// the dashboard uses the lower rate.
pub const MODELS: &[(&str, f64)] = &[
    ("claude-fable-5-2", 8.0),
    ("claude-fable-5-1", 10.0),
    ("claude-fable-5", 10.0),
    ("claude-opus-5-5", 4.0),
    ("claude-opus-5", 5.0),
    ("claude-opus-4-8", 5.0),
    ("claude-opus-4-7", 5.0),
    ("claude-opus-4-6", 5.0),
    ("claude-sonnet-5-5", 2.0),
    ("claude-sonnet-5", 2.0),
    ("claude-sonnet-4-6", 3.0),
    ("claude-haiku-5-5", 0.10),
    ("claude-haiku-4-5", 1.0),
];

/// USD per million input tokens for `model`, or `None` for a model not in the table.
pub fn input_usd_per_mtok(model: &str) -> Option<f64> {
    MODELS.iter().find(|(name, _)| *name == model).map(|&(_, usd)| usd)
}

/// The price to use for `model`: `env_override` (the value of [`PRICE_ENV`]) when it is set and
/// not empty, whatever the model, else the table's. Err is the message to show.
pub fn price(model: &str, env_override: Option<&str>) -> Result<f64, String> {
    if let Some(value) = env_override.filter(|v| !v.is_empty()) {
        return match value.parse::<f64>() {
            Ok(usd) if usd.is_finite() && usd >= 0.0 => Ok(usd),
            _ => Err(format!("{PRICE_ENV} must be a number of USD per million tokens, got {value}")),
        };
    }
    input_usd_per_mtok(model).ok_or_else(|| {
        let known: Vec<&str> = MODELS.iter().map(|&(name, _)| name).collect();
        format!("unknown model {model}: known models are {}; or set {PRICE_ENV}", known.join(", "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_lookups() {
        assert_eq!(input_usd_per_mtok(DEFAULT_MODEL), Some(4.0));
        assert_eq!(input_usd_per_mtok("claude-haiku-5-5"), Some(0.10));
        assert_eq!(input_usd_per_mtok("gpt-x"), None);
    }

    #[test]
    fn override_wins_for_any_model() {
        assert_eq!(price("gpt-x", Some("1.5")), Ok(1.5));
        assert_eq!(price(DEFAULT_MODEL, Some("0")), Ok(0.0));
        assert_eq!(price(DEFAULT_MODEL, Some("")), Ok(4.0));
        assert_eq!(price(DEFAULT_MODEL, None), Ok(4.0));
    }

    #[test]
    fn bad_overrides_are_errors() {
        for bad in ["abc", "-1", "inf", "NaN"] {
            let msg = price(DEFAULT_MODEL, Some(bad)).unwrap_err();
            assert_eq!(msg, format!("NEX_CONTEXT_USD_PER_MTOK must be a number of USD per million tokens, got {bad}"));
        }
    }

    #[test]
    fn unknown_model_names_itself_and_the_override() {
        let msg = price("gpt-x", None).unwrap_err();
        assert!(msg.starts_with("unknown model gpt-x: known models are claude-fable-5-2, "), "{msg}");
        assert!(msg.ends_with("; or set NEX_CONTEXT_USD_PER_MTOK"), "{msg}");
    }
}
