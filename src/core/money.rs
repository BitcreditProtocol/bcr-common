use borsh::{BorshDeserialize, BorshSerialize, io};
use num_bigint::BigUint;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;
use utoipa::ToSchema;

pub use rust_decimal::Decimal;

/// Bound for the minor-unit scale
pub const MAX_CURRENCY_DECIMALS: u8 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Error {
    #[error("currency code must consist of three ASCII letters")]
    InvalidCurrencyCode,
    #[error("invalid currency decimal precision")]
    InvalidCurrencyDecimals,
    #[error("currencies do not match")]
    CurrencyMismatch,
    #[error("invalid exchange rate")]
    InvalidExchangeRate,
    #[error("monetary amount overflow")]
    AmountOverflow,
    #[error("monetary amount underflow")]
    AmountUnderflow,
    #[error("converted amount does not match the recorded amount")]
    ConvertedAmountMismatch,
}

type Result<T> = std::result::Result<T, Error>;

fn invalid_data(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

/// Three-letter currency code and its number of minor-unit decimals
/// Borsh: 3 uppercase ASCII bytes followed by a u8 decimal count
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, BorshSerialize, ToSchema,
)]
pub struct Currency {
    #[serde(serialize_with = "serialize_currency_code")]
    #[schema(value_type = String)]
    code: [u8; 3],
    decimals: u8,
}

impl Currency {
    // validate and normalize
    pub fn new(code: &str, decimals: u8) -> Result<Self> {
        let mut code: [u8; 3] = code
            .as_bytes()
            .try_into()
            .map_err(|_| Error::InvalidCurrencyCode)?;
        if !code.iter().all(u8::is_ascii_alphabetic) {
            return Err(Error::InvalidCurrencyCode);
        }
        code.make_ascii_uppercase();
        if decimals > MAX_CURRENCY_DECIMALS
            || (code == *b"SAT" && decimals != 0)
            || (code == *b"USD" && decimals != 2)
        {
            return Err(Error::InvalidCurrencyDecimals);
        }
        Ok(Self { code, decimals })
    }

    pub const fn sat() -> Self {
        Self {
            code: *b"SAT",
            decimals: 0,
        }
    }

    pub const fn usd() -> Self {
        Self {
            code: *b"USD",
            decimals: 2,
        }
    }

    pub fn code(&self) -> &str {
        // Constructors and deserializers enforce ASCII letters
        std::str::from_utf8(&self.code).expect("validated currency code")
    }

    pub const fn decimals(&self) -> u8 {
        self.decimals
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

fn serialize_currency_code<S: serde::Serializer>(
    code: &[u8; 3],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(std::str::from_utf8(code).map_err(serde::ser::Error::custom)?)
}

impl<'de> Deserialize<'de> for Currency {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            code: String,
            decimals: u8,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(&wire.code, wire.decimals).map_err(serde::de::Error::custom)
    }
}

impl BorshDeserialize for Currency {
    fn deserialize_reader<R: io::Read>(reader: &mut R) -> io::Result<Self> {
        let code = <[u8; 3]>::deserialize_reader(reader)?;
        let decimals = u8::deserialize_reader(reader)?;
        let parsed = Self::new(std::str::from_utf8(&code).map_err(invalid_data)?, decimals)
            .map_err(invalid_data)?;
        // Borsh is used in signed payloads: accept only the canonical bytes
        if parsed.code != code {
            return Err(invalid_data(Error::InvalidCurrencyCode));
        }
        Ok(parsed)
    }
}

/// A nonnegative amount in minor units
/// Zero is valid for balances
/// Borsh: u64 minor units, then Currency
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    BorshSerialize,
    BorshDeserialize,
    ToSchema,
)]
pub struct Amount {
    #[serde(with = "minor_units_as_string")]
    #[schema(value_type = String)]
    amount: u64,
    currency: Currency,
}

impl Amount {
    pub const fn new(amount: u64, currency: Currency) -> Self {
        Self { amount, currency }
    }

    pub const fn new_sat(amount: u64) -> Self {
        Self::new(amount, Currency::sat())
    }

    pub const fn new_usd_cents(amount: u64) -> Self {
        Self::new(amount, Currency::usd())
    }

    pub const fn amount(&self) -> u64 {
        self.amount
    }

    pub const fn currency(&self) -> &Currency {
        &self.currency
    }

    pub fn as_sat(&self) -> Result<u64> {
        if self.currency != Currency::sat() {
            return Err(Error::CurrencyMismatch);
        }
        Ok(self.amount)
    }

    pub fn as_usd_cents(&self) -> Result<u64> {
        if self.currency != Currency::usd() {
            return Err(Error::CurrencyMismatch);
        }
        Ok(self.amount)
    }

    pub fn checked_add(&self, other: &Self) -> Result<Self> {
        if self.currency != other.currency {
            return Err(Error::CurrencyMismatch);
        }
        Ok(Self::new(
            self.amount
                .checked_add(other.amount)
                .ok_or(Error::AmountOverflow)?,
            self.currency,
        ))
    }

    pub fn checked_sub(&self, other: &Self) -> Result<Self> {
        if self.currency != other.currency {
            return Err(Error::CurrencyMismatch);
        }
        Ok(Self::new(
            self.amount
                .checked_sub(other.amount)
                .ok_or(Error::AmountUnderflow)?,
            self.currency,
        ))
    }
}

impl From<bitcoin::Amount> for Amount {
    fn from(amount: bitcoin::Amount) -> Self {
        Self::new_sat(amount.to_sat())
    }
}

// wire format is a decimal integer string
mod minor_units_as_string {
    use serde::Deserialize;

    pub(super) fn serialize<S: serde::Serializer>(
        amount: &u64,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(amount)
    }

    pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<u64, D::Error> {
        let value = <String as Deserialize>::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

/// One major unit of base_currency equals rate major units of quote_currency
/// E.g. `let rate = ExchangeRate::from_str(Currency::usd(), Currency::sat(), "100")?;`
/// means 100 SAT per USD, not 100 SAT per cent
/// Borsh: base Currency, quote Currency, normalized i128 mantissa, u32 scale
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct ExchangeRate {
    base_currency: Currency,
    quote_currency: Currency,
    #[serde(serialize_with = "serialize_decimal")]
    #[schema(value_type = String)]
    rate: Decimal,
}

impl ExchangeRate {
    pub fn new(base_currency: Currency, quote_currency: Currency, rate: Decimal) -> Result<Self> {
        if rate <= Decimal::ZERO {
            return Err(Error::InvalidExchangeRate);
        }
        if base_currency.code == quote_currency.code
            && (base_currency != quote_currency || rate != Decimal::ONE)
        {
            return Err(Error::InvalidExchangeRate);
        }
        Ok(Self {
            base_currency,
            quote_currency,
            rate: rate.normalize(),
        })
    }

    pub fn from_str(base_currency: Currency, quote_currency: Currency, rate: &str) -> Result<Self> {
        let rate = Decimal::from_str_exact(rate).map_err(|_| Error::InvalidExchangeRate)?;
        Self::new(base_currency, quote_currency, rate)
    }

    pub const fn identity(currency: Currency) -> Self {
        Self {
            base_currency: currency,
            quote_currency: currency,
            rate: Decimal::ONE,
        }
    }

    pub const fn base_currency(&self) -> &Currency {
        &self.base_currency
    }

    pub const fn quote_currency(&self) -> &Currency {
        &self.quote_currency
    }

    pub const fn rate(&self) -> Decimal {
        self.rate
    }

    /// Convert exactly and round up once, to a whole minor unit of the quote_currency
    /// Uses integer arithmetic with bounded decimal scales. BigUint keeps
    /// the intermediate product exact.
    /// Multiplying the amount by the rate's mantissa (96-bit) and the currency scaling factor
    /// can exceed a u128, even if the rounded result fits in a u64
    pub fn convert_rounded_up(&self, amount: &Amount) -> Result<Amount> {
        if amount.currency != self.base_currency {
            return Err(Error::CurrencyMismatch);
        }
        let ten = BigUint::from(10u8);
        let mantissa =
            u128::try_from(self.rate.mantissa()).map_err(|_| Error::InvalidExchangeRate)?;
        let numerator = BigUint::from(amount.amount)
            * BigUint::from(mantissa)
            * ten.pow(u32::from(self.quote_currency.decimals));
        let denominator = ten.pow(self.rate.scale() + u32::from(self.base_currency.decimals));
        let rounded = (numerator + &denominator - BigUint::from(1u8)) / denominator;
        let value = u64::try_from(rounded).map_err(|_| Error::AmountOverflow)?;
        Ok(Amount::new(value, self.quote_currency))
    }
}

fn serialize_decimal<S: serde::Serializer>(
    decimal: &Decimal,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(decimal)
}

impl<'de> Deserialize<'de> for ExchangeRate {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            base_currency: Currency,
            quote_currency: Currency,
            rate: String,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::from_str(wire.base_currency, wire.quote_currency, &wire.rate)
            .map_err(serde::de::Error::custom)
    }
}

impl BorshSerialize for ExchangeRate {
    fn serialize<W: io::Write>(&self, writer: &mut W) -> io::Result<()> {
        BorshSerialize::serialize(&self.base_currency, writer)?;
        BorshSerialize::serialize(&self.quote_currency, writer)?;
        BorshSerialize::serialize(&self.rate.mantissa(), writer)?;
        BorshSerialize::serialize(&self.rate.scale(), writer)
    }
}

impl BorshDeserialize for ExchangeRate {
    fn deserialize_reader<R: io::Read>(reader: &mut R) -> io::Result<Self> {
        let base_currency = Currency::deserialize_reader(reader)?;
        let quote_currency = Currency::deserialize_reader(reader)?;
        let mantissa = i128::deserialize_reader(reader)?;
        let scale = u32::deserialize_reader(reader)?;
        let rate = Decimal::try_from_i128_with_scale(mantissa, scale).map_err(invalid_data)?;
        let parsed = Self::new(base_currency, quote_currency, rate).map_err(invalid_data)?;
        // Prevent noncanonical encodings from silently changing signed bytes.
        if parsed.rate.mantissa() != mantissa || parsed.rate.scale() != scale {
            return Err(invalid_data(Error::InvalidExchangeRate));
        }
        Ok(parsed)
    }
}

/// A monetary amount with a rate whose base currency matches the amount
/// Borsh: Amount followed by ExchangeRate
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, BorshSerialize, ToSchema)]
pub struct RatedAmount {
    amount: Amount,
    exchange_rate: ExchangeRate,
}

impl RatedAmount {
    pub fn new(amount: Amount, exchange_rate: ExchangeRate) -> Result<Self> {
        if amount.currency != exchange_rate.base_currency {
            return Err(Error::CurrencyMismatch);
        }
        Ok(Self {
            amount,
            exchange_rate,
        })
    }

    pub const fn new_sat(amount: u64) -> Self {
        Self {
            amount: Amount::new_sat(amount),
            exchange_rate: ExchangeRate::identity(Currency::sat()),
        }
    }

    pub const fn amount(&self) -> &Amount {
        &self.amount
    }

    pub const fn exchange_rate(&self) -> &ExchangeRate {
        &self.exchange_rate
    }

    pub fn converted_amount_rounded_up(&self) -> Result<Amount> {
        self.exchange_rate.convert_rounded_up(&self.amount)
    }

    /// Check a recorded settlement amount, including both currency and scale
    pub fn validate_conversion_rounded_up(&self, converted: &Amount) -> Result<()> {
        if converted.currency != self.exchange_rate.quote_currency {
            return Err(Error::CurrencyMismatch);
        }
        if self.converted_amount_rounded_up()? != *converted {
            return Err(Error::ConvertedAmountMismatch);
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for RatedAmount {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            amount: Amount,
            exchange_rate: ExchangeRate,
        }
        let wire = Wire::deserialize(deserializer)?;
        Self::new(wire.amount, wire.exchange_rate).map_err(serde::de::Error::custom)
    }
}

impl BorshDeserialize for RatedAmount {
    fn deserialize_reader<R: io::Read>(reader: &mut R) -> io::Result<Self> {
        let amount = Amount::deserialize_reader(reader)?;
        let exchange_rate = ExchangeRate::deserialize_reader(reader)?;
        Self::new(amount, exchange_rate).map_err(invalid_data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usd_sat(rate: &str) -> ExchangeRate {
        ExchangeRate::from_str(Currency::usd(), Currency::sat(), rate).unwrap()
    }

    #[test]
    fn currency_validation() {
        assert_eq!(Currency::new("usd", 2).unwrap(), Currency::usd());
        assert_eq!(Currency::new("SAT", 0).unwrap(), Currency::sat());
        assert!(Currency::new("EUR", 2).is_ok());
        assert!(Currency::new("SAT", 1).is_err());
        assert!(Currency::new("USD", 0).is_err());
        assert!(Currency::new("USD", 3).is_err());
        assert!(Currency::new("EUR", MAX_CURRENCY_DECIMALS + 1).is_err());
        for code in ["US", "USDD", "U1D", "U$D", "\u{00fc}SD"] {
            assert!(Currency::new(code, 2).is_err(), "{code}");
        }
        assert!(borsh::from_slice::<Currency>(b"usd\x02").is_err());
        assert!(borsh::from_slice::<Currency>(b"USD\x03").is_err());
        assert!(serde_json::from_str::<Currency>(r#"{"code":"USD","decimals":0}"#).is_err());
    }

    #[test]
    fn amounts_are_currency_aware() {
        let one = Amount::new_sat(1);
        assert_eq!(one.as_sat(), Ok(1));
        let one_usd = Amount::new_usd_cents(1);
        assert_eq!(one_usd.as_usd_cents(), Ok(1));
        assert!(Amount::new_usd_cents(1).as_sat().is_err());
        assert_eq!(one.checked_add(&one), Ok(Amount::new_sat(2)));
        assert_eq!(one.checked_sub(&one), Ok(Amount::new_sat(0)));
        assert_eq!(
            one.checked_add(&Amount::new_usd_cents(1)),
            Err(Error::CurrencyMismatch)
        );
        assert_eq!(
            Amount::new_sat(u64::MAX).checked_add(&one),
            Err(Error::AmountOverflow)
        );
        assert_eq!(
            Amount::new_sat(0).checked_sub(&one),
            Err(Error::AmountUnderflow)
        );
        assert_eq!(
            Amount::new_sat(2).checked_sub(&Amount::new_usd_cents(1)),
            Err(Error::CurrencyMismatch)
        );
    }

    #[test]
    fn rates_and_pair_validation() {
        for value in ["0", "-1", "NaN", "0.00000000000000000000000000001"] {
            assert!(ExchangeRate::from_str(Currency::usd(), Currency::sat(), value).is_err());
        }
        assert!(ExchangeRate::from_str(Currency::sat(), Currency::sat(), "2").is_err());
        assert_eq!(
            ExchangeRate::from_str(Currency::sat(), Currency::sat(), "1.00").unwrap(),
            ExchangeRate::identity(Currency::sat())
        );
        assert!(
            ExchangeRate::from_str(
                Currency::new("EUR", 2).unwrap(),
                Currency::new("EUR", 3).unwrap(),
                "1"
            )
            .is_err()
        );
        assert!(RatedAmount::new(Amount::new_sat(1), usd_sat("100")).is_err());
    }

    #[test]
    fn conversion_rounds_up_once() {
        // 1,000 USD * 100 SAT/USD = 100,000 SAT
        let rated = RatedAmount::new(Amount::new_usd_cents(100_000), usd_sat("100")).unwrap();
        assert_eq!(
            rated.converted_amount_rounded_up(),
            Ok(Amount::new_sat(100_000))
        );
        assert_eq!(
            rated.validate_conversion_rounded_up(&Amount::new_sat(100_000)),
            Ok(())
        );
        assert_eq!(
            rated.validate_conversion_rounded_up(&Amount::new_sat(99_999)),
            Err(Error::ConvertedAmountMismatch)
        );
        assert_eq!(
            rated.validate_conversion_rounded_up(&Amount::new_sat(100_001)),
            Err(Error::ConvertedAmountMismatch)
        );
        assert_eq!(
            rated.validate_conversion_rounded_up(&Amount::new_usd_cents(100_000)),
            Err(Error::CurrencyMismatch)
        );

        for (rate, expected) in [("100.5", 101), ("100.0001", 101), ("100", 100)] {
            assert_eq!(
                usd_sat(rate).convert_rounded_up(&Amount::new_usd_cents(100)),
                Ok(Amount::new_sat(expected))
            );
        }
        assert_eq!(
            RatedAmount::new_sat(u64::MAX).converted_amount_rounded_up(),
            Ok(Amount::new_sat(u64::MAX))
        );
        assert_eq!(
            usd_sat("100").convert_rounded_up(&Amount::new_usd_cents(0)),
            Ok(Amount::new_sat(0))
        );

        let reverse = ExchangeRate::from_str(Currency::sat(), Currency::usd(), "0.015").unwrap();
        assert_eq!(
            reverse.convert_rounded_up(&Amount::new_sat(1)),
            Ok(Amount::new_usd_cents(2))
        );
    }

    #[test]
    fn exact_arithmetic_at_boundaries() {
        // intermediate product exceeds u128, but the final result fits u64
        let other = Currency::new("EUR", 0).unwrap();
        let rate = ExchangeRate::from_str(other, Currency::sat(), "0.9999999999999999999999999999")
            .unwrap();
        assert_eq!(
            rate.convert_rounded_up(&Amount::new(u64::MAX, other)),
            Ok(Amount::new_sat(u64::MAX))
        );
        let rate = ExchangeRate::from_str(other, Currency::sat(), "1.0000000000000000000000000001")
            .unwrap();
        assert_eq!(
            rate.convert_rounded_up(&Amount::new(u64::MAX, other)),
            Err(Error::AmountOverflow)
        );
        let rate = ExchangeRate::from_str(other, Currency::sat(), "0.0000000000000000000000000001")
            .unwrap();
        assert_eq!(
            rate.convert_rounded_up(&Amount::new(1, other)),
            Ok(Amount::new_sat(1))
        );
    }

    #[test]
    fn conversion_rejects_mismatched_base_precision() {
        let eur_2 = Currency::new("EUR", 2).unwrap();
        let eur_3 = Currency::new("EUR", 3).unwrap();
        let rate = ExchangeRate::from_str(eur_2, Currency::sat(), "100").unwrap();
        assert_eq!(
            rate.convert_rounded_up(&Amount::new(1_000, eur_3)),
            Err(Error::CurrencyMismatch)
        );
    }

    fn roundtrip<T>(value: T)
    where
        T: Serialize
            + serde::de::DeserializeOwned
            + BorshSerialize
            + BorshDeserialize
            + PartialEq
            + fmt::Debug,
    {
        let json = serde_json::to_string(&value).unwrap();
        assert_eq!(serde_json::from_str::<T>(&json).unwrap(), value);
        let borsh = borsh::to_vec(&value).unwrap();
        assert_eq!(borsh::from_slice::<T>(&borsh).unwrap(), value);
        let mut cbor = Vec::new();
        ciborium::into_writer(&value, &mut cbor).unwrap();
        assert_eq!(
            ciborium::from_reader::<T, _>(cbor.as_slice()).unwrap(),
            value
        );
    }

    #[test]
    fn roundtrips_and_wire_fixtures() {
        roundtrip(Currency::usd());
        roundtrip(Amount::new_sat(u64::MAX));
        roundtrip(Amount::new_usd_cents(100_000));
        roundtrip(usd_sat("100.5"));
        let rated = RatedAmount::new(Amount::new_usd_cents(100_000), usd_sat("100.00")).unwrap();
        roundtrip(rated);
        assert_eq!(
            serde_json::to_value(rated).unwrap(),
            serde_json::json!({
                "amount": {"amount":"100000", "currency":{"code":"USD", "decimals":2}},
                "exchange_rate": {
                    "base_currency":{"code":"USD", "decimals":2},
                    "quote_currency":{"code":"SAT", "decimals":0},
                    "rate":"100"
                }
            })
        );
        // Freeze the Borsh layout independently of the serializer
        let expected: [u8; 40] = [
            0xa0, 0x86, 0x01, 0, 0, 0, 0, 0, b'U', b'S', b'D', 2, b'U', b'S', b'D', 2, b'S', b'A',
            b'T', 0, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(borsh::to_vec(&rated).unwrap(), expected);
        assert_eq!(borsh::from_slice::<RatedAmount>(&expected).unwrap(), rated);
        // Borsh decoder must reject trailing bytes
        let mut trailing = expected.to_vec();
        trailing.push(0);
        assert!(borsh::from_slice::<RatedAmount>(&trailing).is_err());
    }

    #[test]
    fn malformed_values_are_rejected_in_all_formats() {
        fn bad_serde<T: serde::de::DeserializeOwned>(value: serde_json::Value) {
            assert!(serde_json::from_value::<T>(value.clone()).is_err());
            let mut cbor = Vec::new();
            ciborium::into_writer(&value, &mut cbor).unwrap();
            assert!(ciborium::from_reader::<T, _>(cbor.as_slice()).is_err());
        }
        bad_serde::<Currency>(serde_json::json!({"code":"USD", "decimals":3}));
        bad_serde::<Amount>(
            serde_json::json!({"amount":1.5, "currency":{"code":"SAT","decimals":0}}),
        );
        bad_serde::<Amount>(
            serde_json::json!({"amount":"-1", "currency":{"code":"SAT","decimals":0}}),
        );
        let mut rate = serde_json::to_value(usd_sat("100")).unwrap();
        rate["rate"] = serde_json::json!(0.5);
        bad_serde::<ExchangeRate>(rate);
        let mut rate = serde_json::to_value(usd_sat("100")).unwrap();
        rate["rate"] = serde_json::json!("0");
        bad_serde::<ExchangeRate>(rate);
        let mismatched =
            serde_json::json!({"amount": Amount::new_sat(1), "exchange_rate": usd_sat("100")});
        bad_serde::<RatedAmount>(mismatched);

        // Unsupported decimal scale, mantissa overflow, nonpositive rate and
        // noncanonical equivalent representation must return errors, not panic
        let valid = borsh::to_vec(&usd_sat("100")).unwrap();
        for (mantissa, scale) in [(100i128, 29u32), (i128::MAX, 0), (0, 0), (-1, 0), (1000, 1)] {
            let mut invalid = valid[..8].to_vec();
            invalid.extend_from_slice(&mantissa.to_le_bytes());
            invalid.extend_from_slice(&scale.to_le_bytes());
            assert!(borsh::from_slice::<ExchangeRate>(&invalid).is_err());
        }
        let mut invalid_rated = borsh::to_vec(&Amount::new_sat(1)).unwrap();
        invalid_rated.extend_from_slice(&valid);
        assert!(borsh::from_slice::<RatedAmount>(&invalid_rated).is_err());
    }
}
