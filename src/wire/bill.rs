// ----- standard library imports
// ----- extra library imports
use bitcoin::secp256k1;
use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
// ----- local imports
use crate::{
    core::{BillId, NodeId, amount},
    ecash,
    wire::{
        borsh::{deserialize_vec_of_strs, serialize_vec_of_strs},
        contact::ContactType,
        identity::{File, PostalAddress},
    },
};
// ----- end imports

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sum is denominated in {sum} but a sibling `currency` field says {sibling}")]
    ConflictingCurrency {
        sum: ecash::CurrencyUnit,
        sibling: ecash::CurrencyUnit,
    },
}

fn resolve_legacy_currency(
    sum: amount::Amount,
    currency: Option<ecash::CurrencyUnit>,
) -> Result<amount::Amount> {
    let Some(sibling) = currency else {
        return Ok(sum);
    };
    if sum.unit != ecash::DEFAULT_CURRENCY_UNIT && sum.unit != sibling {
        return Err(Error::ConflictingCurrency {
            sum: sum.unit,
            sibling,
        });
    }
    Ok(amount::Amount {
        amount: sum.amount,
        unit: sibling,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BillsResponse<T: Serialize> {
    pub bills: Vec<T>,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BitcreditBill {
    #[schema(value_type = String)]
    pub id: BillId,
    pub participants: BillParticipants,
    pub data: BillData,
    pub status: BillStatus,
    pub current_waiting_state: Option<BillCurrentWaitingState>,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub enum BillCurrentWaitingState {
    Sell(BillWaitingForSellState),
    Payment(BillWaitingForPaymentState),
    Recourse(BillWaitingForRecourseState),
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillWaitingForSellState {
    pub buyer: BillParticipant,
    pub seller: BillParticipant,
    pub payment_data: BillWaitingStatePaymentData,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillWaitingForPaymentState {
    pub payer: BillIdentParticipant,
    pub payee: BillParticipant,
    pub payment_data: BillWaitingStatePaymentData,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillWaitingForRecourseState {
    pub recourser: BillParticipant,
    pub recoursee: BillIdentParticipant,
    pub payment_data: BillWaitingStatePaymentData,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
#[serde(try_from = "BillWaitingStatePaymentDataWire")]
pub struct BillWaitingStatePaymentData {
    pub time_of_request: u64,
    pub sum: amount::Amount,
    pub address_to_pay: String,
    pub tx_id: Option<String>,
    pub in_mempool: bool,
    pub confirmations: u64,
    pub payment_deadline: Option<u64>,
}

/// The wire shape of [`BillWaitingStatePaymentData`]. It exists only to catch a legacy
/// `currency` sibling and fold it into the sum -- see [`resolve_legacy_currency`].
/// Every field above must be mirrored here, serde attributes included, or that field
/// changes meaning on the wire.
#[derive(Deserialize)]
struct BillWaitingStatePaymentDataWire {
    time_of_request: u64,
    sum: amount::Amount,
    #[serde(default)]
    currency: Option<ecash::CurrencyUnit>,
    address_to_pay: String,
    tx_id: Option<String>,
    in_mempool: bool,
    confirmations: u64,
    payment_deadline: Option<u64>,
}

impl TryFrom<BillWaitingStatePaymentDataWire> for BillWaitingStatePaymentData {
    type Error = Error;

    fn try_from(wire: BillWaitingStatePaymentDataWire) -> Result<Self> {
        Ok(Self {
            time_of_request: wire.time_of_request,
            sum: resolve_legacy_currency(wire.sum, wire.currency)?,
            address_to_pay: wire.address_to_pay,
            tx_id: wire.tx_id,
            in_mempool: wire.in_mempool,
            confirmations: wire.confirmations,
            payment_deadline: wire.payment_deadline,
        })
    }
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillStatus {
    pub acceptance: BillAcceptanceStatus,
    pub payment: BillPaymentStatus,
    pub sell: BillSellStatus,
    pub recourse: BillRecourseStatus,
    pub mint: BillMintStatus,
    pub redeemed_funds_available: bool,
    pub has_requested_funds: bool,
    pub last_block_time: u64,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillAcceptanceStatus {
    pub time_of_request_to_accept: Option<u64>,
    pub requested_to_accept: bool,
    pub accepted: bool,
    pub request_to_accept_timed_out: bool,
    pub rejected_to_accept: bool,
    pub acceptance_deadline_timestamp: Option<u64>,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillPaymentStatus {
    pub time_of_request_to_pay: Option<u64>,
    pub requested_to_pay: bool,
    pub paid: bool,
    pub request_to_pay_timed_out: bool,
    pub rejected_to_pay: bool,
    pub payment_deadline_timestamp: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct SimplifiedBillPaymentStatus {
    pub payment_status: BillPaymentStatus,
    pub payment_details: Option<BillWaitingForPaymentState>,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillSellStatus {
    pub time_of_last_offer_to_sell: Option<u64>,
    pub sold: bool,
    pub offered_to_sell: bool,
    pub offer_to_sell_timed_out: bool,
    pub rejected_offer_to_sell: bool,
    pub buying_deadline_timestamp: Option<u64>,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillRecourseStatus {
    pub time_of_last_request_to_recourse: Option<u64>,
    pub recoursed: bool,
    pub requested_to_recourse: bool,
    pub request_to_recourse_timed_out: bool,
    pub rejected_request_to_recourse: bool,
    pub recourse_deadline_timestamp: Option<u64>,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillMintStatus {
    pub has_mint_requests: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
#[serde(try_from = "BillDataWire")]
pub struct BillData {
    pub time_of_drawing: u64,
    #[serde(with = "crate::wire::bill_date")]
    pub issue_date: time::Date,
    pub time_of_maturity: u64,
    #[serde(with = "crate::wire::bill_date")]
    pub maturity_date: time::Date,
    pub country_of_issuing: String,
    pub city_of_issuing: String,
    pub country_of_payment: String,
    pub city_of_payment: String,
    pub sum: amount::Amount,
    pub files: Vec<File>,
    pub active_notification: Option<Notification>,
}

/// The wire shape of [`BillData`]. It exists only to catch a legacy
/// `currency` sibling and fold it into the sum -- see [`resolve_legacy_currency`].
/// Every field above must be mirrored here, serde attributes included, or that field
/// changes meaning on the wire.
#[derive(Deserialize)]
struct BillDataWire {
    time_of_drawing: u64,
    #[serde(with = "crate::wire::bill_date")]
    issue_date: time::Date,
    time_of_maturity: u64,
    #[serde(with = "crate::wire::bill_date")]
    maturity_date: time::Date,
    country_of_issuing: String,
    city_of_issuing: String,
    country_of_payment: String,
    city_of_payment: String,
    sum: amount::Amount,
    #[serde(default)]
    currency: Option<ecash::CurrencyUnit>,
    files: Vec<File>,
    active_notification: Option<Notification>,
}

impl TryFrom<BillDataWire> for BillData {
    type Error = Error;

    fn try_from(wire: BillDataWire) -> Result<Self> {
        Ok(Self {
            time_of_drawing: wire.time_of_drawing,
            issue_date: wire.issue_date,
            time_of_maturity: wire.time_of_maturity,
            maturity_date: wire.maturity_date,
            country_of_issuing: wire.country_of_issuing,
            city_of_issuing: wire.city_of_issuing,
            country_of_payment: wire.country_of_payment,
            city_of_payment: wire.city_of_payment,
            sum: resolve_legacy_currency(wire.sum, wire.currency)?,
            files: wire.files,
            active_notification: wire.active_notification,
        })
    }
}

impl Default for BillData {
    fn default() -> Self {
        Self {
            time_of_drawing: 0,
            issue_date: time::macros::date!(1970 - 01 - 01),
            time_of_maturity: 0,
            maturity_date: time::macros::date!(1970 - 01 - 01),
            country_of_issuing: String::default(),
            city_of_issuing: String::default(),
            country_of_payment: String::default(),
            city_of_payment: String::default(),
            sum: amount::Amount::default(),
            files: Vec::default(),
            active_notification: None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct BillParticipants {
    pub drawee: BillIdentParticipant,
    pub drawer: BillIdentParticipant,
    pub payee: BillParticipant,
    pub endorsee: Option<BillParticipant>,
    pub endorsements: Vec<Endorsement>,
    pub endorsements_count: u64,
    #[schema(value_type = Vec<String>)]
    pub all_participant_node_ids: Vec<NodeId>,
}

#[derive(
    Debug, PartialEq, Serialize, Deserialize, Clone, BorshSerialize, BorshDeserialize, ToSchema,
)]
pub enum BillParticipant {
    Anon(BillAnonParticipant),
    Ident(BillIdentParticipant),
}

impl BillParticipant {
    pub fn node_id(&self) -> NodeId {
        match self {
            BillParticipant::Ident(data) => data.node_id.clone(),
            BillParticipant::Anon(data) => data.node_id.clone(),
        }
    }
}

#[derive(
    Debug, PartialEq, Serialize, Deserialize, Clone, BorshSerialize, BorshDeserialize, ToSchema,
)]
pub struct BillAnonParticipant {
    #[schema(value_type = String)]
    pub node_id: NodeId,
    #[schema(value_type = Vec<String>)]
    #[borsh(
        serialize_with = "serialize_vec_of_strs",
        deserialize_with = "deserialize_vec_of_strs"
    )]
    pub nostr_relays: Vec<url::Url>,
}

#[derive(
    Debug, PartialEq, Serialize, Deserialize, Clone, BorshSerialize, BorshDeserialize, ToSchema,
)]
pub struct BillIdentParticipant {
    #[serde(rename = "type")]
    pub t: ContactType,
    #[schema(value_type = String)]
    pub node_id: NodeId,
    pub name: String,
    #[serde(flatten)]
    pub postal_address: PostalAddress,
    pub email: Option<String>,
    #[schema(value_type = Vec<String>)]
    #[borsh(
        serialize_with = "serialize_vec_of_strs",
        deserialize_with = "deserialize_vec_of_strs"
    )]
    pub nostr_relays: Vec<url::Url>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Notification {
    pub id: String,
    #[schema(value_type = Option<String>)]
    pub node_id: Option<NodeId>,
    pub notification_type: NotificationType,
    pub reference_id: Option<String>,
    pub description: String,
    #[serde(with = "time::serde::rfc3339")]
    pub datetime: time::OffsetDateTime,
    pub active: bool,
    pub payload: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub enum NotificationType {
    General,
    Company,
    Bill,
    Contact,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RequestToPayBitcreditBillPayload {
    #[schema(value_type = String)]
    pub bill_id: BillId,
    #[schema(value_type = String)]
    pub currency: ecash::CurrencyUnit,
    #[serde(with = "time::serde::rfc3339")]
    pub deadline: time::OffsetDateTime,
    #[schema(value_type = String)]
    pub payment_address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RequestToPayBitcreditBillResponse {
    pub block_id: u64,
    #[schema(value_type = String)]
    pub previous_block_hash: bitcoin::hashes::sha256::Hash,
    #[schema(value_type = String)]
    pub bill_private_key: secp256k1::SecretKey,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PrepareRequestToPayBitcreditBillPayload {
    #[schema(value_type = String)]
    pub bill_id: BillId,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PrepareRequestToPayBitcreditBillResponse {
    pub block_id: u64,
    #[schema(value_type = String)]
    pub previous_block_hash: bitcoin::hashes::sha256::Hash,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BillCombinedBitcoinKey {
    pub private_descriptor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Endorsement {
    pub pay_to_the_order_of: LightBillParticipant,
    pub signed: LightSignedBy,
    pub signing_timestamp: u64,
    pub signing_address: Option<PostalAddress>,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct LightSignedBy {
    pub data: LightBillParticipant,
    pub signatory: Option<LightBillSignatory>,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct LightBillSignatory {
    pub name: Option<String>,
    #[schema(value_type = String)]
    pub node_id: NodeId,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub enum LightBillParticipant {
    Anon(LightBillAnonParticipant),
    Ident(LightBillIdentParticipantWithAddress),
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct LightBillAnonParticipant {
    #[schema(value_type = String)]
    pub node_id: NodeId,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct LightBillIdentParticipant {
    #[serde(rename = "type")]
    pub t: ContactType,
    pub name: String,
    #[schema(value_type = String)]
    pub node_id: NodeId,
}

#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct LightBillIdentParticipantWithAddress {
    #[serde(rename = "type")]
    pub t: ContactType,
    pub name: String,
    #[schema(value_type = String)]
    pub node_id: NodeId,
    #[serde(flatten)]
    pub postal_address: PostalAddress,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillShortDescription {
    pub id: BillId,
    pub sum: amount::Amount,
    pub recipient: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BillHistoryBlock {
    pub block_id: u64,
    pub block_type: String,
    pub pay_to_the_order_of: Option<BillParticipant>,
    pub payment_data: Option<BillHistoryBlockPaymentData>,
    pub request_deadline: Option<u64>,
    pub signed: SignedBy,
    pub signing_timestamp: u64,
    pub signing_address: Option<PostalAddress>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(try_from = "BillHistoryBlockPaymentDataWire")]
pub struct BillHistoryBlockPaymentData {
    pub sum: amount::Amount,
    pub payment_address: String,
}

/// The wire shape of [`BillHistoryBlockPaymentData`]. It exists only to catch a legacy
/// `currency` sibling and fold it into the sum -- see [`resolve_legacy_currency`].
/// Every field above must be mirrored here, serde attributes included, or that field
/// changes meaning on the wire.
#[derive(Deserialize)]
struct BillHistoryBlockPaymentDataWire {
    sum: amount::Amount,
    #[serde(default)]
    currency: Option<ecash::CurrencyUnit>,
    payment_address: String,
}

impl TryFrom<BillHistoryBlockPaymentDataWire> for BillHistoryBlockPaymentData {
    type Error = Error;

    fn try_from(wire: BillHistoryBlockPaymentDataWire) -> Result<Self> {
        Ok(Self {
            sum: resolve_legacy_currency(wire.sum, wire.currency)?,
            payment_address: wire.payment_address,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SignedBy {
    pub data: BillParticipant,
    pub signatory: Option<BillSignatory>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BillSignatory {
    #[schema(value_type = String)]
    pub node_id: NodeId,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub enum BillCallerPaymentAction {
    Pay(BillCallerPayment),
    CheckPayment(BillCallerPayment),
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub enum BillCallerPayment {
    Sell {
        buyer: BillParticipant,
        seller: BillParticipant,
        state: BillCallerPaymentState,
    },
    Payment {
        payer: BillIdentParticipant,
        payee: BillParticipant,
        state: BillCallerPaymentState,
    },
    Recourse {
        recourser: BillParticipant,
        recoursee: BillIdentParticipant,
        state: BillCallerPaymentState,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(try_from = "BillCallerPaymentStateWire")]
pub struct BillCallerPaymentState {
    pub time_of_request: u64,
    pub sum: amount::Amount,
    pub address_to_pay: String,
    pub status: PaymentStatus,
    pub payment_deadline: u64,
    pub tx_id: Option<String>,
    pub in_mempool: bool,
    pub confirmations: u64,
    pub private_descriptor_to_spend: Option<String>,
}

/// The wire shape of [`BillCallerPaymentState`]. It exists only to catch a legacy
/// `currency` sibling and fold it into the sum -- see [`resolve_legacy_currency`].
/// Every field above must be mirrored here, serde attributes included, or that field
/// changes meaning on the wire.
#[derive(Deserialize)]
struct BillCallerPaymentStateWire {
    time_of_request: u64,
    sum: amount::Amount,
    #[serde(default)]
    currency: Option<ecash::CurrencyUnit>,
    address_to_pay: String,
    status: PaymentStatus,
    payment_deadline: u64,
    tx_id: Option<String>,
    in_mempool: bool,
    confirmations: u64,
    private_descriptor_to_spend: Option<String>,
}

impl TryFrom<BillCallerPaymentStateWire> for BillCallerPaymentState {
    type Error = Error;

    fn try_from(wire: BillCallerPaymentStateWire) -> Result<Self> {
        Ok(Self {
            time_of_request: wire.time_of_request,
            sum: resolve_legacy_currency(wire.sum, wire.currency)?,
            address_to_pay: wire.address_to_pay,
            status: wire.status,
            payment_deadline: wire.payment_deadline,
            tx_id: wire.tx_id,
            in_mempool: wire.in_mempool,
            confirmations: wire.confirmations,
            private_descriptor_to_spend: wire.private_descriptor_to_spend,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub enum PaymentStatus {
    Requested(u64),
    Paid(u64),
    Rejected(u64),
    Expired(u64),
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResyncBillPayload {
    #[schema(value_type = String)]
    pub bill_id: BillId,
    pub from_nostr: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CheckBillPaymentPayload {
    #[schema(value_type = String)]
    pub bill_id: BillId,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BillBalanceResponse {
    pub bills: Vec<BillBalanceEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BillBalanceEntry {
    #[schema(value_type = String)]
    pub id: BillId,
    #[serde(with = "crate::wire::bill_date")]
    pub issue_date: time::Date,
    #[serde(with = "crate::wire::bill_date")]
    pub maturity_date: time::Date,
    pub sum: amount::Amount,
    pub paid: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bill's sum is denominated in the bill's own currency, so every sum on the wire
    /// carries its unit next to the integer amount instead of a bare number.
    #[test]
    fn bill_sums_carry_their_unit() {
        let entry = BillBalanceEntry {
            id: crate::core::test_utils::random_bill_id(),
            issue_date: time::macros::date!(2026 - 08 - 03),
            maturity_date: time::macros::date!(2026 - 11 - 03),
            sum: amount::Amount {
                amount: 1500,
                unit: ecash::CurrencyUnit::new("eur").expect("unit"),
            },
            paid: false,
        };
        let json = serde_json::to_value(&entry).expect("serialize");
        assert_eq!(json["sum"]["amount"], 1500);
        assert_eq!(json["sum"]["unit"], "eur");
        let parsed: BillBalanceEntry = serde_json::from_value(json).expect("deserialize");
        assert_eq!(parsed.sum, entry.sum);

        let short = BillShortDescription {
            id: entry.id.clone(),
            sum: amount::Amount {
                amount: 1500,
                unit: ecash::CurrencyUnit::new("usd").expect("unit"),
            },
            recipient: "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080"
                .parse()
                .expect("valid address"),
        };
        let json = serde_json::to_value(&short).expect("serialize");
        assert_eq!(json["sum"]["amount"], 1500);
        assert_eq!(json["sum"]["unit"], "usd");
        let parsed: BillShortDescription = serde_json::from_value(json).expect("deserialize");
        assert_eq!(parsed.sum, short.sum);
    }

    /// Sums written before `Amount` existed travelled as a bare integer or a decimal
    /// string with no unit beside them. Those payloads still parse, falling back to sat.
    #[test]
    fn legacy_unit_less_bill_sums_still_parse() {
        let id = crate::core::test_utils::random_bill_id();

        let legacy = serde_json::json!({
            "id": id.to_string(),
            "issue_date": "2026-08-03",
            "maturity_date": "2026-11-03",
            "sum": "1500",
            "paid": false,
        });
        let parsed: BillBalanceEntry = serde_json::from_value(legacy).expect("deserialize");
        assert_eq!(parsed.sum.amount, 1500);
        assert_eq!(parsed.sum.unit, ecash::DEFAULT_CURRENCY_UNIT);

        let legacy = serde_json::json!({
            "id": id.to_string(),
            "sum": 1500,
            "recipient": "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
        });
        let parsed: BillShortDescription = serde_json::from_value(legacy).expect("deserialize");
        assert_eq!(parsed.sum.amount, 1500);
        assert_eq!(parsed.sum.unit, ecash::DEFAULT_CURRENCY_UNIT);

        // the current shape with the unit omitted falls back the same way
        let partial = serde_json::json!({
            "id": id.to_string(),
            "sum": { "amount": 1500 },
            "recipient": "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
        });
        let parsed: BillShortDescription = serde_json::from_value(partial).expect("deserialize");
        assert_eq!(parsed.sum.unit, ecash::DEFAULT_CURRENCY_UNIT);
    }

    /// `BillData::default` leans on `Amount::default`, which must be zero sat rather than
    /// zero of some unnamed currency.
    #[test]
    fn default_bill_sum_is_zero_sat() {
        let data = BillData::default();
        assert_eq!(data.sum.amount, 0);
        assert_eq!(data.sum.unit, ecash::DEFAULT_CURRENCY_UNIT);
    }

    #[test]
    fn bill_date_json_wire_compat() {
        let data = BillData {
            maturity_date: time::macros::date!(2026 - 08 - 03),
            ..Default::default()
        };
        let json = serde_json::to_value(&data).unwrap();
        assert_eq!(json["issue_date"], "1970-01-01");
        assert_eq!(json["maturity_date"], "2026-08-03");
        let deserialized: BillData = serde_json::from_value(json).unwrap();
        assert_eq!(deserialized.maturity_date, data.maturity_date);
    }

    fn eur_sum() -> serde_json::Value {
        serde_json::json!({ "amount": 1500, "unit": "eur" })
    }

    /// Every container that used to carry a `currency` beside its `sum` is held to the same
    /// rules: the `Amount` shape parses as it stands, a bare or stringified integer with nothing
    /// beside it falls back to sat, and one with a `currency` sibling is denominated by that
    /// sibling instead of silently reading as sat. An unrelated unknown key stays ignored, which
    /// is what separates this from `deny_unknown_fields`.
    fn assert_a_sibling_currency_denominates_the_sum<T>(
        payload: serde_json::Value,
        sum: impl Fn(&T) -> amount::Amount,
    ) where
        T: serde::de::DeserializeOwned + std::fmt::Debug,
    {
        let eur = ecash::CurrencyUnit::new("eur").expect("unit");
        let bare_sums = [serde_json::json!(1500), serde_json::json!("1500")];

        let parsed: T = serde_json::from_value(payload.clone()).expect("the Amount shape parses");
        assert_eq!(sum(&parsed).amount, 1500);
        assert_eq!(sum(&parsed).unit, eur);

        for bare in bare_sums.clone() {
            let mut unit_less = payload.clone();
            unit_less["sum"] = bare;
            let parsed: T = serde_json::from_value(unit_less).expect("a unit-less sum parses");
            assert_eq!(sum(&parsed).amount, 1500);
            assert_eq!(sum(&parsed).unit, ecash::DEFAULT_CURRENCY_UNIT);
        }

        // the pre-`Amount` pair: a bare figure denominated by the field beside it. The unit is
        // normalized on the way in, so the casing the old producer used does not matter.
        for bare in bare_sums {
            let mut legacy = payload.clone();
            legacy["sum"] = bare;
            legacy["currency"] = serde_json::json!("EUR");
            let parsed: T = serde_json::from_value(legacy).expect("the legacy pair parses");
            assert_eq!(sum(&parsed).amount, 1500);
            assert_eq!(sum(&parsed).unit, eur);
        }

        // a `currency` that is not a unit at all fails the payload rather than being dropped,
        // which would put the sum back on sat
        let mut unparseable = payload.clone();
        unparseable["sum"] = serde_json::json!(1500);
        unparseable["currency"] = serde_json::json!("satoshi");
        let err = serde_json::from_value::<T>(unparseable).expect_err("not a unit");
        assert!(err.to_string().contains("invalid unit"), "{err}");

        // a sibling contradicting a sum that named its own unit is refused: both cannot be right
        let mut conflicting = payload.clone();
        conflicting["currency"] = serde_json::json!("usd");
        let err = serde_json::from_value::<T>(conflicting).expect_err("contradiction");
        assert!(
            err.to_string().contains("eur") && err.to_string().contains("usd"),
            "the error should name both units: {err}"
        );

        // a sum that explicitly said sat cannot be told apart from one that said nothing, so the
        // sibling wins there. This is the single case the two readings cannot separate.
        let mut explicit_sat = payload.clone();
        explicit_sat["sum"] = serde_json::json!({ "amount": 1500, "unit": "sat" });
        explicit_sat["currency"] = serde_json::json!("eur");
        let parsed: T = serde_json::from_value(explicit_sat).expect("parses");
        assert_eq!(sum(&parsed).unit, eur);

        let mut unrelated = payload;
        unrelated["a_field_a_newer_producer_added"] = serde_json::json!("ignored");
        serde_json::from_value::<T>(unrelated).expect("an unknown field is still ignored");
    }

    #[test]
    fn a_bill_waiting_state_sum_is_denominated_by_its_legacy_currency() {
        assert_a_sibling_currency_denominates_the_sum::<BillWaitingStatePaymentData>(
            serde_json::json!({
                "time_of_request": 17,
                "sum": eur_sum(),
                "address_to_pay": "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
                "tx_id": null,
                "in_mempool": false,
                "confirmations": 0,
                "payment_deadline": null,
            }),
            |data| data.sum,
        );
    }

    #[test]
    fn a_bill_data_sum_is_denominated_by_its_legacy_currency() {
        assert_a_sibling_currency_denominates_the_sum::<BillData>(
            serde_json::json!({
                "time_of_drawing": 17,
                "issue_date": "2026-08-03",
                "time_of_maturity": 42,
                "maturity_date": "2026-11-03",
                "country_of_issuing": "AT",
                "city_of_issuing": "Vienna",
                "country_of_payment": "AT",
                "city_of_payment": "Vienna",
                "sum": eur_sum(),
                "files": [],
                "active_notification": null,
            }),
            |data| data.sum,
        );
    }

    #[test]
    fn a_bill_history_block_sum_is_denominated_by_its_legacy_currency() {
        assert_a_sibling_currency_denominates_the_sum::<BillHistoryBlockPaymentData>(
            serde_json::json!({
                "sum": eur_sum(),
                "payment_address": "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
            }),
            |data| data.sum,
        );
    }

    #[test]
    fn a_bill_caller_payment_sum_is_denominated_by_its_legacy_currency() {
        assert_a_sibling_currency_denominates_the_sum::<BillCallerPaymentState>(
            serde_json::json!({
                "time_of_request": 17,
                "sum": eur_sum(),
                "address_to_pay": "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080",
                "status": { "Requested": 42 },
                "payment_deadline": 42,
                "tx_id": null,
                "in_mempool": false,
                "confirmations": 0,
                "private_descriptor_to_spend": null,
            }),
            |state| state.sum,
        );
    }

    /// `#[serde(try_from)]` is a deserialization detail and must stay out of the published
    /// schema: the shim's `currency` is not part of the API, and `sum` still documents as the
    /// nested `Amount` object.
    #[test]
    fn the_wire_shim_stays_out_of_the_openapi_schema() {
        let schema = <BillHistoryBlockPaymentData as utoipa::PartialSchema>::schema();
        let json = serde_json::to_value(&schema).expect("serialize schema");
        let properties = &json["properties"];
        assert!(properties.get("sum").is_some());
        assert!(properties.get("payment_address").is_some());
        assert!(
            properties.get("currency").is_none(),
            "the shim leaked into the schema: {json}"
        );
    }

    /// Each wire shim mirrors its struct's fields by hand, so a `#[serde(with = ...)]` left
    /// off the shim would change how that field reads without failing to compile. `BillData`
    /// is the case that matters, since two of its fields carry a date format.
    #[test]
    fn bill_data_round_trips_through_its_wire_shim() {
        let data = BillData {
            time_of_drawing: 17,
            issue_date: time::macros::date!(2026 - 08 - 03),
            time_of_maturity: 42,
            maturity_date: time::macros::date!(2026 - 11 - 03),
            country_of_issuing: "AT".to_string(),
            city_of_issuing: "Vienna".to_string(),
            country_of_payment: "AT".to_string(),
            city_of_payment: "Vienna".to_string(),
            sum: amount::Amount {
                amount: 1500,
                unit: ecash::CurrencyUnit::new("eur").expect("unit"),
            },
            files: vec![],
            active_notification: None,
        };

        let json = serde_json::to_value(&data).expect("serialize");
        assert_eq!(json["issue_date"], "2026-08-03");
        assert_eq!(json["maturity_date"], "2026-11-03");
        assert!(
            json.get("currency").is_none(),
            "the shim's field must not reach the wire"
        );

        let parsed: BillData = serde_json::from_value(json).expect("deserialize");
        assert_eq!(parsed.time_of_drawing, data.time_of_drawing);
        assert_eq!(parsed.issue_date, data.issue_date);
        assert_eq!(parsed.time_of_maturity, data.time_of_maturity);
        assert_eq!(parsed.maturity_date, data.maturity_date);
        assert_eq!(parsed.country_of_issuing, data.country_of_issuing);
        assert_eq!(parsed.city_of_issuing, data.city_of_issuing);
        assert_eq!(parsed.country_of_payment, data.country_of_payment);
        assert_eq!(parsed.city_of_payment, data.city_of_payment);
        assert_eq!(parsed.sum, data.sum);
    }
}
