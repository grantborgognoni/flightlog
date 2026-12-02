//! The cost model.
//!
//! Logs record tokens, not money. Cost is estimated from the price table in
//! `prices.toml`, which is compiled into the binary and carries the date its
//! prices were checked. Every place that shows a cost labels it an estimate.

use std::sync::LazyLock;

use serde::Deserialize;

use crate::error::Result;

const BUILTIN: &str = include_str!("../prices.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct PriceTable {
    pub as_of: String,
    cache_write_multiplier: f64,
    cache_write_1h_multiplier: f64,
    cache_read_multiplier: f64,
    #[serde(rename = "model")]
    models: Vec<ModelPrice>,
}

#[derive(Debug, Clone, Deserialize)]
struct ModelPrice {
    #[serde(rename = "match")]
    prefix: String,
    input: f64,
    output: f64,
    cache_read: Option<f64>,
    cache_write: Option<f64>,
    cache_write_1h: Option<f64>,
}

/// Prices for one model, in dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    /// A cache write kept for five minutes.
    pub cache_write: f64,
    /// A cache write kept for one hour.
    pub cache_write_1h: f64,
}

/// Token counts for one or more model responses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    /// Cache writes of either lifetime.
    pub cache_write: u64,
    /// The part of `cache_write` cached for one hour.
    pub cache_write_1h: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

#[allow(clippy::expect_used)] // A compile-time constant, parsed by `builtin_table_parses`.
static BUILTIN_TABLE: LazyLock<PriceTable> =
    LazyLock::new(|| PriceTable::parse(BUILTIN).expect("valid built-in price table"));

impl PriceTable {
    pub fn parse(toml_text: &str) -> Result<Self> {
        Ok(toml::from_str(toml_text)?)
    }

    /// The table compiled into this build.
    pub fn builtin() -> &'static PriceTable {
        &BUILTIN_TABLE
    }

    /// The source text of the table compiled into this build.
    pub fn builtin_text() -> &'static str {
        BUILTIN
    }

    /// Rates for `model`, or `None` when no entry matches. An entry matches
    /// when its `match` is a prefix of the id that doesn't end inside a
    /// number: `claude-opus-4-5` covers `claude-opus-4-5-20251101` but not
    /// `claude-opus-4-50`.
    pub fn rates(&self, model: &str) -> Option<Rates> {
        let m = self
            .models
            .iter()
            .filter(|p| {
                model.strip_prefix(p.prefix.as_str()).is_some_and(|rest| {
                    !(rest.starts_with(|c: char| c.is_ascii_digit())
                        && p.prefix.ends_with(|c: char| c.is_ascii_digit()))
                })
            })
            .max_by_key(|p| p.prefix.len())?;
        Some(Rates {
            input: m.input,
            output: m.output,
            cache_read: m.cache_read.unwrap_or(m.input * self.cache_read_multiplier),
            cache_write: m
                .cache_write
                .unwrap_or(m.input * self.cache_write_multiplier),
            cache_write_1h: m
                .cache_write_1h
                .unwrap_or(m.input * self.cache_write_1h_multiplier),
        })
    }

    /// The estimated cost in dollars, or `None` for a model with no price.
    pub fn cost(&self, model: &str, t: Tokens) -> Option<f64> {
        let r = self.rates(model)?;
        let per = |n: u64, rate: f64| n as f64 * rate / 1_000_000.0;
        let long = t.cache_write_1h.min(t.cache_write);
        Some(
            per(t.input, r.input)
                + per(t.output, r.output)
                + per(t.cache_read, r.cache_read)
                + per(t.cache_write - long, r.cache_write)
                + per(long, r.cache_write_1h),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_table_parses() {
        let t = PriceTable::parse(BUILTIN).unwrap();
        assert!(!t.models.is_empty());
        assert_eq!(t.as_of, PriceTable::builtin().as_of);
    }

    #[test]
    fn longest_prefix_wins() {
        let t = PriceTable::builtin();
        assert_eq!(t.rates("claude-opus-4-8").unwrap().input, 5.0);
        assert_eq!(t.rates("claude-opus-4-1-20250805").unwrap().input, 15.0);
        assert_eq!(t.rates("claude-sonnet-4-5-20250929").unwrap().input, 3.0);
        assert!(t.rates("llama-3").is_none());
    }

    #[test]
    fn cost_prices_each_token_kind_at_its_own_rate() {
        let t = PriceTable::builtin();
        // A different count per kind: swapped rates change the total.
        let tokens = Tokens {
            input: 1_000_000,
            output: 2_000_000,
            cache_read: 3_000_000,
            cache_write: 4_000_000,
            cache_write_1h: 0,
        };
        // 4 * 1 in + 20 * 2 out + 0.20 * 3 read + 4 * 1.25 * 4 write.
        let c = t.cost("claude-opus-5-5", tokens).unwrap();
        assert!((c - 64.6).abs() < 1e-9, "{c}");
        // 1.25 * 1 in + 10 * 2 out + 0.125 * 3 read, and no write charge.
        let c = t.cost("gpt-5-codex", tokens).unwrap();
        assert!((c - 21.625).abs() < 1e-9, "{c}");
        // 10 * 1 in + 50 * 2 out + 1 * 3 read + 12.5 * 4 write, from multipliers.
        let c = t.cost("claude-fable-5", tokens).unwrap();
        assert!((c - 163.0).abs() < 1e-9, "{c}");
    }

    #[test]
    fn a_model_with_no_entry_has_no_cost() {
        let t = PriceTable::builtin();
        assert_eq!(t.cost("llama-3", Tokens::default()), None);
        assert_eq!(t.cost("", Tokens::default()), None);
    }

    #[test]
    fn a_prefix_matches_only_at_a_version_boundary() {
        let t = PriceTable::builtin();
        // `claude-opus-4-5` must not price `claude-opus-4-50`.
        assert_eq!(t.rates("claude-opus-4-50").unwrap().input, 15.0);
        assert_eq!(t.rates("claude-opus-4-5").unwrap().input, 5.0);
        assert_eq!(t.rates("claude-opus-4-5-20251101").unwrap().input, 5.0);
        assert_eq!(t.rates("gpt-5-codex-mini").unwrap().input, 1.25);
    }

    #[test]
    fn a_short_version_does_not_cover_a_longer_one() {
        let t = PriceTable::parse(
            r#"
            as_of = "2026-01-01"
            cache_write_multiplier = 1.25
            cache_write_1h_multiplier = 2.0
            cache_read_multiplier = 0.1
            [[model]]
            match = "claude-opus-4"
            input = 15.0
            output = 75.0
            [[model]]
            match = "claude-opus-4-1"
            input = 7.0
            output = 35.0
            "#,
        )
        .unwrap();
        assert_eq!(t.rates("claude-opus-4-1").unwrap().input, 7.0);
        assert_eq!(t.rates("claude-opus-4-1-20250805").unwrap().input, 7.0);
        assert_eq!(t.rates("claude-opus-4-10").unwrap().input, 15.0);
    }

    #[test]
    fn one_hour_cache_writes_cost_twice_the_input_price() {
        let t = PriceTable::builtin();
        let tokens = Tokens {
            cache_write: 3_000_000,
            cache_write_1h: 1_000_000,
            ..Tokens::default()
        };
        // 2 million 5-minute writes at 4 * 1.25, 1 million 1-hour writes at 4 * 2.
        let c = t.cost("claude-opus-5-5", tokens).unwrap();
        assert!((c - 18.0).abs() < 1e-9, "{c}");
        assert_eq!(t.rates("gpt-5-codex").unwrap().cache_write_1h, 0.0);
    }
}
