// ----- standard library imports
// ----- extra library imports
use borsh::{BorshDeserialize, BorshSerialize};
use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
// ----- local imports
use crate::ecash;

// ----- end imports

// Monetary amounts, exchange rates, and conversions between currencies.
//
// An `Amount` is a plain `u64` counting the smallest indivisible unit of its currency:
// satoshis for bitcoin, cents for USD. A stored amount never holds a fraction.
//
// `ecash::CurrencyUnit::decimals` is what ties that integer back to the currency a human
// quotes: per unit, how many decimal digits separate the two, so `natural = amount /
// 10^decimals`. A `usd` amount counts hundredths of a dollar (2), a `sat` amount counts
// whole satoshis (0), a `btc` amount counts hundred-millionths of a bitcoin (8).
//
// An `ExchangeRate` is then quoted the way a human quotes one -- in natural units, as a
// `Decimal`: `base = btc`, `quote = usd`, `rate = 50_000` reads "one bitcoin is fifty
// thousand dollars". Those scales are what let the caller write that rate instead of
// folding the two into it by hand. Converting walks
//
//     minor_quote = minor_base * rate * 10^(decimals(quote) - decimals(base))
//
// entirely in `Decimal`, as a single division at the end, and only then rounds to an
// integer. So 100 USD at that rate is 10_000 (usd) -> 200_000 (btc), which reads back as
// 0.002 BTC, with nothing truncated on the way.

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Amount unit matches neither side of the exchange rate")]
    UnitMismatch,
    #[error("Currency unit has no known decimals: {0}")]
    UnknownUnit(ecash::CurrencyUnit),
    #[error("Exchange rate must be strictly positive")]
    InvalidRate,
    #[error("Converted amount does not fit a u64")]
    Overflow,
}

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    ToSchema,
    BorshSerialize,
    BorshDeserialize,
)]
pub struct Amount {
    pub amount: u64,
    pub unit: ecash::CurrencyUnit,
}

/// How many `quote` units one `base` unit is worth, both in their natural units: `base =
/// btc`, `quote = usd`, `rate = 50_000` is "one bitcoin is fifty thousand dollars". The
/// rate must be strictly positive.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Serialize,
    Deserialize,
    ToSchema,
    BorshSerialize,
    BorshDeserialize,
)]
pub struct ExchangeRate {
    #[schema(value_type = String)]
    #[serde(with = "rust_decimal::serde::str")]
    pub rate: Decimal,
    pub base: ecash::CurrencyUnit,
    pub quote: ecash::CurrencyUnit,
}

pub fn bct_sat() -> ExchangeRate {
    let rate = Decimal::new(100_000_000, 0);
    let base = ecash::CurrencyUnit::new("btc").expect("unit");
    let quote = ecash::CurrencyUnit::new("sat").expect("unit");
    ExchangeRate { rate, base, quote }
}

/// An [`Amount`] paired with the rate it can be converted with. Its unit is one of the
/// rate's two sides, so [`RatedAmount::convert`] knows which way to go.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Serialize,
    Deserialize,
    ToSchema,
    BorshSerialize,
    BorshDeserialize,
)]
pub struct RatedAmount {
    pub amount: u64,
    unit: ecash::CurrencyUnit,
    rate: ExchangeRate,
}

impl Amount {
    /// This amount in its currency's natural unit: 10_000 `usd` reads back as `100`.
    pub fn to_decimal(&self) -> Result<Decimal> {
        let mut value = Decimal::from(self.amount);
        let decimals = self.unit.decimals().ok_or(Error::UnknownUnit(self.unit))?;
        value.set_scale(decimals).map_err(|_| Error::Overflow)?;
        Ok(value)
    }

    /// Pairs this amount with a rate it can be converted by. The amount's unit has to be
    /// one of the rate's two sides; which one decides the direction of the conversion.
    pub fn to_rate(self, rate: ExchangeRate) -> Result<RatedAmount> {
        if self.unit != rate.base && self.unit != rate.quote {
            return Err(Error::UnitMismatch);
        }
        if rate.rate <= Decimal::ZERO {
            return Err(Error::InvalidRate);
        }
        let new = RatedAmount {
            amount: self.amount,
            unit: self.unit,
            rate,
        };
        Ok(new)
    }

    pub fn checked_add(&self, rhs: &Amount) -> Option<Amount> {
        if self.unit != rhs.unit {
            return None;
        }
        let amount = self.amount.checked_add(rhs.amount)?;
        Some(Amount {
            amount,
            unit: self.unit,
        })
    }
    pub fn checked_sub(&self, rhs: &Amount) -> Option<Amount> {
        if self.unit != rhs.unit {
            return None;
        }
        let amount = self.amount.checked_sub(rhs.amount)?;
        Some(Amount {
            amount,
            unit: self.unit,
        })
    }

    pub fn checked_mul(&self, rhs: u64) -> Option<Amount> {
        let amount = self.amount.checked_mul(rhs)?;
        Some(Amount {
            amount,
            unit: self.unit,
        })
    }
}

impl std::cmp::PartialOrd for Amount {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        if self.unit != other.unit {
            None
        } else {
            Some(self.amount.cmp(&other.amount))
        }
    }
}

impl RatedAmount {
    pub fn unit(&self) -> ecash::CurrencyUnit {
        self.unit
    }

    /// The side of the rate this amount is *not* denominated in -- what [`Self::convert`]
    /// returns.
    pub fn other_unit(&self) -> ecash::CurrencyUnit {
        if self.unit == self.rate.base {
            self.rate.quote
        } else {
            self.rate.base
        }
    }

    pub fn amount(self) -> Amount {
        Amount {
            amount: self.amount,
            unit: self.unit,
        }
    }

    /// Converts to the rate's other side.
    ///
    /// Every step runs in `Decimal` and the two scale shifts are gathered into a single
    /// division, so the only loss is the final rounding to the destination currency's
    /// smallest unit -- half away from zero, the way a cashier rounds.
    pub fn convert(self) -> Result<Amount> {
        let (num, den, unit) = if self.unit == self.rate.base {
            let other = self.rate.quote;
            let other_dec = other.decimals().ok_or(Error::UnknownUnit(other))?;
            let unit_dec = self.unit.decimals().ok_or(Error::UnknownUnit(self.unit))?;
            let num = Decimal::from(self.amount)
                .checked_mul(self.rate.rate)
                .and_then(|v| v.checked_mul(Decimal::from(10u64.pow(other_dec))))
                .ok_or(Error::Overflow)?;
            let den = Decimal::from(10u64.pow(unit_dec));
            (num, den, other)
        } else {
            let other = self.rate.base;
            let other_dec = other.decimals().ok_or(Error::UnknownUnit(other))?;
            let unit_dec = self.unit.decimals().ok_or(Error::UnknownUnit(self.unit))?;
            let num = Decimal::from(self.amount)
                .checked_mul(Decimal::from(10u64.pow(other_dec)))
                .ok_or(Error::Overflow)?;
            let den = self
                .rate
                .rate
                .checked_mul(Decimal::from(10u64.pow(unit_dec)))
                .ok_or(Error::Overflow)?;
            (num, den, other)
        };
        let amount = num.checked_div(den).ok_or(Error::Overflow)?;
        let amount = amount
            .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
            .to_u64()
            .ok_or(Error::Overflow)?;
        Ok(Amount { amount, unit })
    }
}

/// Accepts the current `{ "amount": 1500, "unit": "eur" }` shape, and also the pre-`Amount`
/// wire shapes a sum used to travel in: a bare integer or a decimal string, both of which
/// fall back to [`ecash::DEFAULT_CURRENCY_UNIT`]. A unit-less legacy payload that carried a
/// sibling `currency` field loses it here -- the sum reads back as sat.
impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Full {
            amount: u64,
            #[serde(default)]
            unit: ecash::CurrencyUnit,
        }

        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Full(Full),
            Integer(u64),
            Text(String),
        }

        let amount = match Repr::deserialize(deserializer)? {
            Repr::Full(full) => Amount {
                amount: full.amount,
                unit: full.unit,
            },
            Repr::Integer(amount) => Amount {
                amount,
                unit: ecash::DEFAULT_CURRENCY_UNIT,
            },
            Repr::Text(text) => Amount {
                amount: text.parse().map_err(serde::de::Error::custom)?,
                unit: ecash::DEFAULT_CURRENCY_UNIT,
            },
        };
        Ok(amount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(s: &str) -> ecash::CurrencyUnit {
        ecash::CurrencyUnit::new(s).expect("unit")
    }

    fn amount(value: u64, s: &str) -> Amount {
        Amount {
            amount: value,
            unit: unit(s),
        }
    }

    /// base = btc, quote = usd, one bitcoin is fifty thousand dollars
    fn btc_usd() -> ExchangeRate {
        ExchangeRate {
            rate: Decimal::from(50_000u64),
            base: unit("btc"),
            quote: unit("usd"),
        }
    }

    #[test]
    fn an_amount_reads_back_in_its_natural_unit() {
        assert_eq!(
            amount(10_000, "usd").to_decimal().expect("decimal"),
            Decimal::from(100u64)
        );
        assert_eq!(
            amount(200_000, "btc").to_decimal().expect("decimal"),
            Decimal::try_from(0.002f64).expect("decimal")
        );
        assert_eq!(
            amount(1500, "sat").to_decimal().expect("decimal"),
            Decimal::from(1500u64)
        );
        assert!(matches!(
            amount(1, "xyz").to_decimal(),
            Err(Error::UnknownUnit(_))
        ));
    }

    /// The scales of the two currencies are folded in by `convert`, not by the caller: the
    /// rate stays the 50_000 a human would quote, and 100 USD still comes out as 0.002 BTC.
    #[test]
    fn converting_crosses_the_two_scales() {
        let converted = amount(10_000, "usd")
            .to_rate(btc_usd())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(converted, amount(200_000, "btc"));

        // and back the other way
        let converted = amount(200_000, "btc")
            .to_rate(btc_usd())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(converted, amount(10_000, "usd"));
    }

    /// A rate between two currencies of the same scale needs no shift at all.
    #[test]
    fn converting_between_equal_scales_is_the_bare_rate() {
        let rate = ExchangeRate {
            rate: Decimal::try_from(1.08f64).expect("decimal"),
            base: unit("eur"),
            quote: unit("usd"),
        };
        let converted = amount(10_000, "eur")
            .to_rate(rate)
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(converted, amount(10_800, "usd"));
    }

    /// A fractional result lands on the destination's smallest unit, half away from zero:
    /// 10 satoshis at 50_000 USD/BTC is exactly half a cent.
    #[test]
    fn a_fractional_result_rounds_half_away_from_zero() {
        let converted = amount(10, "btc")
            .to_rate(btc_usd())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(converted, amount(1, "usd"));

        // a tenth of that is well below half a cent and rounds away
        let converted = amount(1, "btc")
            .to_rate(btc_usd())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(converted, amount(0, "usd"));
    }

    /// `to_rate` takes an amount denominated in either side of the rate -- it used to
    /// demand both at once, which no real rate can satisfy.
    #[test]
    fn to_rate_accepts_either_side_and_nothing_else() {
        assert!(amount(1, "btc").to_rate(btc_usd()).is_ok());
        assert!(amount(1, "usd").to_rate(btc_usd()).is_ok());
        assert!(matches!(
            amount(1, "eur").to_rate(btc_usd()),
            Err(Error::UnitMismatch)
        ));
    }

    /// [`bct_sat`] is the rate between the two units bitcoin is counted in: one bitcoin is
    /// a hundred million satoshis. Since a `btc` amount already counts hundred-millionths
    /// and a `sat` amount counts whole satoshis, the two scales cancel the rate out -- the
    /// stored integer comes back unchanged and only the unit moves.
    #[test]
    fn btc_sat_converts_bitcoin_into_satoshis() {
        // one bitcoin, stored as 100_000_000 hundred-millionths
        let one_btc = amount(100_000_000, "btc");
        assert_eq!(one_btc.to_decimal().expect("decimal"), Decimal::ONE);

        let sats = one_btc
            .to_rate(bct_sat())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(sats, amount(100_000_000, "sat"));
        assert_eq!(
            sats.to_decimal().expect("decimal"),
            Decimal::from(100_000_000u64)
        );

        // the smallest representable btc amount is exactly one satoshi
        let dust = amount(1, "btc")
            .to_rate(bct_sat())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(dust, amount(1, "sat"));

        // half a bitcoin, and the way back from satoshis
        let half = amount(50_000_000, "btc")
            .to_rate(bct_sat())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(half, amount(50_000_000, "sat"));

        let back = sats
            .to_rate(bct_sat())
            .expect("rated")
            .convert()
            .expect("converted");
        assert_eq!(back, one_btc);
    }

    #[test]
    fn convert_refuses_what_it_cannot_compute() {
        let unlisted = ExchangeRate {
            rate: Decimal::from(2u64),
            base: unit("sat"),
            quote: unit("xyz"),
        };
        assert!(matches!(
            amount(1, "sat").to_rate(unlisted).expect("rated").convert(),
            Err(Error::UnknownUnit(_))
        ));

        let zero = ExchangeRate {
            rate: Decimal::ZERO,
            base: unit("btc"),
            quote: unit("usd"),
        };
        assert!(matches!(
            amount(1, "btc").to_rate(zero),
            Err(Error::InvalidRate)
        ));
    }
}
