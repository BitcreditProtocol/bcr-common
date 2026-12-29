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
    #[error("Exchange rates share no currency unit")]
    NoSharedUnit,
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

impl ExchangeRate {
    pub fn btc_sat() -> Self {
        let rate = Decimal::new(100_000_000, 0);
        let base = ecash::CurrencyUnit::new("btc").expect("unit");
        let quote = ecash::CurrencyUnit::new("sat").expect("unit");
        ExchangeRate { rate, base, quote }
    }
    pub fn identity(unit: ecash::CurrencyUnit) -> Self {
        ExchangeRate {
            rate: Decimal::ONE,
            base: unit,
            quote: unit,
        }
    }

    /// Chains two rates that share a currency into a rate between their other two units.
    ///
    /// A/B . B/C = A/C
    /// A/B . C/A = C/B
    /// A/C . B/C = A/B
    /// A/C . C/B = A/B
    pub fn compose(&self, other: &ExchangeRate) -> Result<ExchangeRate> {
        if self.rate <= Decimal::ZERO || other.rate <= Decimal::ZERO {
            return Err(Error::InvalidRate);
        }
        // (result base, result quote, self.rate multiplies?, other.rate multiplies?)
        let (base, quote, numerator, denominator) = if self.quote == other.base {
            let num = self.rate.checked_mul(other.rate).ok_or(Error::Overflow)?;
            (self.base, other.quote, num, Decimal::ONE)
        } else if self.base == other.quote {
            let num = self.rate.checked_mul(other.rate).ok_or(Error::Overflow)?;
            (other.base, self.quote, num, Decimal::ONE)
        } else if self.base == other.base {
            (self.quote, other.quote, other.rate, self.rate)
        } else if self.quote == other.quote {
            (self.base, other.base, self.rate, other.rate)
        } else {
            return Err(Error::NoSharedUnit);
        };
        let rate = numerator.checked_div(denominator).ok_or(Error::Overflow)?;
        Ok(ExchangeRate { rate, base, quote })
    }

    /// The same rate seen from the other side: `base` and `quote` swap and the rate becomes its
    /// reciprocal, so `btc/usd = 50_000` turns into `usd/btc = 0.00002`.
    ///
    /// The result is approximate. Most reciprocals, such as `1 / 1.2`, do not terminate and are
    /// cut off at `Decimal`'s 28 digits, so converting with the inverted rate can land just off
    /// a rounding midpoint that the original rate hits exactly: at `usd/eur = 1.2`, 3 euro cents
    /// are exactly 2.5 US cents and round to 3, while the inverted rate gives 2.4999... and
    /// rounds to 2. To convert an amount back, use the original rate: [`RatedAmount::convert`]
    /// already goes either way.
    pub fn inv(&self) -> Result<ExchangeRate> {
        if self.rate <= Decimal::ZERO {
            return Err(Error::InvalidRate);
        }
        let rate = Decimal::ONE.checked_div(self.rate).ok_or(Error::Overflow)?;
        Ok(ExchangeRate {
            rate,
            base: self.quote,
            quote: self.base,
        })
    }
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

    pub fn rate(self) -> ExchangeRate {
        self.rate
    }

    /// Converts to the rate's other side.
    ///
    /// Every step runs in `Decimal` and the two scale shifts are gathered into a single
    /// division, so the only loss is the final rounding to the destination currency's
    /// smallest unit -- half away from zero, the way a cashier rounds.
    pub fn convert(self, strategy: RoundingStrategy) -> Result<Amount> {
        let unit_dec = self.unit.decimals().ok_or(Error::UnknownUnit(self.unit))?;
        let amount = Decimal::from(self.amount);
        let (num, den, unit) = if self.unit == self.rate.base {
            let other = self.rate.quote;
            let other_dec = other
                .decimals()
                .ok_or(Error::UnknownUnit(self.rate.quote))?;
            let dec_factor = Decimal::from(10u64.pow(unit_dec))
                .checked_div(Decimal::from(10u64.pow(other_dec)))
                .ok_or(Error::Overflow)?;
            let num = amount.checked_mul(self.rate.rate).ok_or(Error::Overflow)?;
            (num, dec_factor, other)
        } else {
            let other = self.rate.base;
            let other_dec = other
                .decimals()
                .ok_or(Error::UnknownUnit(self.rate.quote))?;
            let dec_factor = Decimal::from(10u64.pow(unit_dec))
                .checked_div(Decimal::from(10u64.pow(other_dec)))
                .ok_or(Error::Overflow)?;
            let den = self
                .rate
                .rate
                .checked_mul(dec_factor)
                .ok_or(Error::Overflow)?;
            (amount, den, other)
        };
        let amount = num.checked_div(den).ok_or(Error::Overflow)?;
        let amount = amount
            .round_dp_with_strategy(0, strategy)
            .to_u64()
            .ok_or(Error::Overflow)?;
        Ok(Amount { amount, unit })
    }
}

/// Accepts the current `{ "amount": 1500, "unit": "eur" }` shape, and also the pre-`Amount`
/// wire shapes a sum used to travel in: a bare integer, or that same integer as a string.
/// Both fall back to [`ecash::DEFAULT_CURRENCY_UNIT`], which is right wherever the old field
/// already counted satoshis. The string is parsed as a `u64`, so `"1500"` is taken and
/// `"15.00"` is refused.
///
/// This sees only the sum, never the keys beside it, so on its own a legacy payload that named
/// its currency in a sibling `currency` field would read back as sat whatever that sibling said.
/// The containers that used to carry such a sibling fold it back into the sum themselves, in
/// `crate::wire::bill`.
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

    /// base = usd, quote = eur -- two currencies of the same scale, so nothing but the
    /// rate itself stands between the two integers.
    fn usd_eur(rate: Decimal) -> ExchangeRate {
        ExchangeRate {
            rate,
            base: unit("usd"),
            quote: unit("eur"),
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
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(200_000, "btc"));

        // and back the other way
        let converted = amount(200_000, "btc")
            .to_rate(btc_usd())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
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
            .convert(RoundingStrategy::MidpointAwayFromZero)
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
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(1, "usd"));

        // a tenth of that is well below half a cent and rounds away
        let converted = amount(1, "btc")
            .to_rate(btc_usd())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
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
            .to_rate(ExchangeRate::btc_sat())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(sats, amount(100_000_000, "sat"));
        assert_eq!(
            sats.to_decimal().expect("decimal"),
            Decimal::from(100_000_000u64)
        );

        // the smallest representable btc amount is exactly one satoshi
        let dust = amount(1, "btc")
            .to_rate(ExchangeRate::btc_sat())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(dust, amount(1, "sat"));

        // half a bitcoin, and the way back from satoshis
        let half = amount(50_000_000, "btc")
            .to_rate(ExchangeRate::btc_sat())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(half, amount(50_000_000, "sat"));

        let back = sats
            .to_rate(ExchangeRate::btc_sat())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(back, one_btc);
    }

    /// `usd` and `eur` count the same hundredths, so a rate near 1.0 cancels no scales and
    /// every digit of the rate has to survive on its own: 1.0842 is four decimal places
    /// applied to a whole number of cents, which is exactly where a float rate or an early
    /// rounding would show up.
    #[test]
    fn usd_to_eur_at_a_rate_near_one_keeps_the_cents() {
        let rate = usd_eur(Decimal::new(10_842, 4)); // 1.0842

        // $100.00 is 108.42 EUR, to the cent
        let converted = amount(10_000, "usd")
            .to_rate(rate)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(10_842, "eur"));

        // $12.34 is 13.378428 EUR, which lands on the cent above
        let converted = amount(1_234, "usd")
            .to_rate(rate)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(1_338, "eur"));

        // the other direction divides by the same rate and comes back whole
        let converted = amount(10_842, "eur")
            .to_rate(rate)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(10_000, "usd"));

        // and a rate of exactly one moves nothing but the unit
        let converted = amount(12_345, "usd")
            .to_rate(usd_eur(Decimal::ONE))
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(12_345, "eur"));
    }

    /// A rate a hair either side of parity shifts a large sum by a cent or two and leaves a
    /// single cent where it was -- 0.9999 of one cent is still one cent once rounded.
    #[test]
    fn rates_just_off_parity_move_the_total_and_not_the_single_cent() {
        let up = usd_eur(Decimal::new(10_001, 4)); // 1.0001
        let down = usd_eur(Decimal::new(9_999, 4)); // 0.9999

        let converted = amount(10_000, "usd")
            .to_rate(up)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(10_001, "eur"));

        let converted = amount(10_000, "usd")
            .to_rate(down)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(9_999, "eur"));

        for rate in [up, down] {
            let converted = amount(1, "usd")
                .to_rate(rate)
                .expect("rated")
                .convert(RoundingStrategy::MidpointAwayFromZero)
                .expect("converted");
            assert_eq!(converted, amount(1, "eur"));
        }
    }

    /// Exactly half a cent goes away from zero, not to the even cent: $1.00 at 1.005 is
    /// 1.005 EUR, and banker's rounding would answer 100 where this answers 101.
    #[test]
    fn a_half_cent_at_a_near_parity_rate_rounds_up() {
        let rate = usd_eur(Decimal::new(1_005, 3)); // 1.005

        let converted = amount(100, "usd")
            .to_rate(rate)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(101, "eur"));

        // 3.015 EUR -- the midpoint again, one cent further up
        let converted = amount(300, "usd")
            .to_rate(rate)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(302, "eur"));

        // 2.010 EUR, no rounding needed
        let converted = amount(200, "usd")
            .to_rate(rate)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(converted, amount(201, "eur"));
    }

    /// A rate above parity cannot lose a cent on the way back. The forward step is off by at
    /// most half a cent, and dividing that error by a rate greater than one leaves it
    /// strictly inside half a cent, so the return lands back on the cent it started from.
    /// Below parity that argument fails, which is why only this direction is pinned.
    #[test]
    fn a_usd_eur_rate_above_parity_round_trips_every_cent() {
        let rates = [
            Decimal::new(10_001, 4), // 1.0001
            Decimal::new(10_842, 4), // 1.0842
            Decimal::new(11, 1),     // 1.1
        ];
        for rate in rates {
            let rate = usd_eur(rate);
            for cents in 0..1_000u64 {
                let start = amount(cents, "usd");
                let euros = start
                    .to_rate(rate)
                    .expect("rated")
                    .convert(RoundingStrategy::MidpointAwayFromZero)
                    .expect("converted");
                assert_eq!(euros.unit, unit("eur"));
                let back = euros
                    .to_rate(rate)
                    .expect("rated")
                    .convert(RoundingStrategy::MidpointAwayFromZero)
                    .expect("converted");
                assert_eq!(back, start, "{cents} cents at rate {}", rate.rate);
            }
        }
    }

    #[test]
    fn convert_refuses_what_it_cannot_compute() {
        let unlisted = ExchangeRate {
            rate: Decimal::from(2u64),
            base: unit("sat"),
            quote: unit("xyz"),
        };
        assert!(matches!(
            amount(1, "sat")
                .to_rate(unlisted)
                .expect("rated")
                .convert(RoundingStrategy::MidpointAwayFromZero),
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

    fn rate(rate: Decimal, base: &str, quote: &str) -> ExchangeRate {
        ExchangeRate {
            rate,
            base: unit(base),
            quote: unit(quote),
        }
    }

    /// btc/usd then usd/eur: the shared unit is self's quote and other's base.
    #[test]
    fn compose_quote_base_multiplies_the_rates() {
        let composed = btc_usd()
            .compose(&usd_eur(Decimal::new(10_842, 4)))
            .expect("composed");
        assert_eq!(composed.base, unit("btc"));
        assert_eq!(composed.quote, unit("eur"));
        assert_eq!(composed.rate, Decimal::from(54_210u64));
    }

    /// usd/eur then btc/usd: the shared unit is self's base and other's quote, so the two
    /// chain btc -> usd -> eur just as when passed the other way round.
    #[test]
    fn compose_base_quote_chains_other_into_self() {
        let usd_eur = usd_eur(Decimal::new(125, 2));
        let composed = usd_eur.compose(&btc_usd()).expect("composed");
        assert_eq!(composed.base, unit("btc"));
        assert_eq!(composed.quote, unit("eur"));
        assert_eq!(composed.rate, Decimal::from(62_500u64));

        let swapped = btc_usd().compose(&usd_eur).expect("composed");
        assert_eq!(swapped.base, composed.base);
        assert_eq!(swapped.quote, composed.quote);
        assert_eq!(swapped.rate, composed.rate);
    }

    /// btc/usd then btc/sat: both rates are based on btc.
    #[test]
    fn compose_base_base_divides_other_by_self() {
        let composed = btc_usd()
            .compose(&ExchangeRate::btc_sat())
            .expect("composed");
        assert_eq!(composed.base, unit("usd"));
        assert_eq!(composed.quote, unit("sat"));
        assert_eq!(composed.rate, Decimal::from(2_000u64));
    }

    /// btc/usd then eur/usd: both rates are quoted in usd.
    #[test]
    fn compose_quote_quote_divides_self_by_other() {
        let composed = btc_usd()
            .compose(&rate(Decimal::new(125, 2), "eur", "usd"))
            .expect("composed");
        assert_eq!(composed.base, unit("btc"));
        assert_eq!(composed.quote, unit("eur"));
        assert_eq!(composed.rate, Decimal::from(40_000u64));
    }

    /// Converting with a composed rate lands where converting in two steps does.
    #[test]
    fn a_composed_rate_converts_like_the_two_steps() {
        let start = amount(10_000, "usd");
        let two_steps = start
            .to_rate(btc_usd())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted")
            .to_rate(ExchangeRate::btc_sat())
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        let composed = btc_usd()
            .compose(&ExchangeRate::btc_sat())
            .expect("composed");
        let one_step = start
            .to_rate(composed)
            .expect("rated")
            .convert(RoundingStrategy::MidpointAwayFromZero)
            .expect("converted");
        assert_eq!(two_steps, amount(200_000, "sat"));
        assert_eq!(one_step, two_steps);
    }

    #[test]
    fn compose_refuses_what_it_cannot_chain() {
        let sat_eur = rate(Decimal::ONE, "sat", "eur");
        assert!(matches!(
            btc_usd().compose(&sat_eur),
            Err(Error::NoSharedUnit)
        ));

        let zero = rate(Decimal::ZERO, "usd", "eur");
        assert!(matches!(zero.compose(&btc_usd()), Err(Error::InvalidRate)));
    }

    /// Inverting twice gives back the original units and, up to the digits the reciprocal
    /// loses, the original rate.
    #[test]
    fn inv_of_inv_returns_the_original_rate() {
        let tolerance = Decimal::new(1, 20); // relative error of 1e-20
        let rates = [
            btc_usd(),
            ExchangeRate::btc_sat(),
            usd_eur(Decimal::new(12, 1)),     // 1.2
            usd_eur(Decimal::new(10_842, 4)), // 1.0842
            usd_eur(Decimal::from(3u64)),
            usd_eur(Decimal::new(1, 4)), // 0.0001
        ];
        for original in rates {
            let inverted = original.inv().expect("inverted");
            assert_eq!(inverted.base, original.quote);
            assert_eq!(inverted.quote, original.base);

            let back = inverted.inv().expect("inverted");
            assert_eq!(back.base, original.base);
            assert_eq!(back.quote, original.quote);
            let error = (back.rate - original.rate).abs() / original.rate;
            assert!(
                error <= tolerance,
                "{} came back as {}",
                original.rate,
                back.rate
            );
        }
    }
}
