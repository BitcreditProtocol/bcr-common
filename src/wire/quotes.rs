// ----- standard library imports
// ----- extra library imports
use bitcoin::secp256k1 as secp;
use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
// ----- local imports
use crate::{
    core::{BillId, NodeId, amount},
    ecash,
    wire::{
        bill::{BillIdentParticipant, BillParticipant},
        borsh::{
            deserialize_bill_date, deserialize_from_str, deserialize_vec_of_strs, serialize_as_str,
            serialize_bill_date, serialize_vec_of_strs,
        },
        common::secp_compat,
    },
};

// ----- end imports

///--------------------------- Enquire mint quote
#[derive(BorshSerialize, BorshDeserialize, Serialize, Deserialize, Debug, Clone, ToSchema)]
pub struct SharedBill {
    #[schema(value_type = String)]
    pub bill_id: BillId,
    pub data: String, // The base58 encoded, encrypted, borshed BillBlockPlaintextWrappers of the bill
    #[borsh(
        serialize_with = "serialize_vec_of_strs",
        deserialize_with = "deserialize_vec_of_strs"
    )]
    #[schema(value_type = Vec<String>)]
    pub file_urls: Vec<url::Url>,
    pub hash: String,
    pub signature: String,
    #[borsh(
        serialize_with = "serialize_as_str",
        deserialize_with = "deserialize_from_str"
    )]
    #[schema(value_type = String)]
    pub receiver: bitcoin::PublicKey,
}

/// `SharedBill` as it is laid out today, frozen.
///
/// Nothing here changed when sums gained a unit -- this struct holds none -- and that is
/// the point: [`EnquireRequest`] wraps it and [`SignedEnquireRequest`] carries a schnorr
/// signature over those borsh bytes, so a field added, reordered, or re-attributed here
/// invalidates every signature made by another build, silently and across process
/// boundaries. The compat test against this copy is what makes that change loud.
#[derive(BorshSerialize, BorshDeserialize, Serialize, Deserialize, Debug, Clone, ToSchema)]
pub struct SharedBillV1 {
    #[schema(value_type = String)]
    pub bill_id: BillId,
    pub data: String,
    #[borsh(
        serialize_with = "serialize_vec_of_strs",
        deserialize_with = "deserialize_vec_of_strs"
    )]
    #[schema(value_type = Vec<String>)]
    pub file_urls: Vec<url::Url>,
    pub hash: String,
    pub signature: String,
    #[borsh(
        serialize_with = "serialize_as_str",
        deserialize_with = "deserialize_from_str"
    )]
    #[schema(value_type = String)]
    pub receiver: bitcoin::PublicKey,
}

/// Lossless both ways: the two layouts differ in name only, so a caller can move between
/// the v1 and v2 endpoints with `.into()`.
impl From<SharedBill> for SharedBillV1 {
    fn from(bill: SharedBill) -> Self {
        Self {
            bill_id: bill.bill_id,
            data: bill.data,
            file_urls: bill.file_urls,
            hash: bill.hash,
            signature: bill.signature,
            receiver: bill.receiver,
        }
    }
}

impl From<SharedBillV1> for SharedBill {
    fn from(bill: SharedBillV1) -> Self {
        Self {
            bill_id: bill.bill_id,
            data: bill.data,
            file_urls: bill.file_urls,
            hash: bill.hash,
            signature: bill.signature,
            receiver: bill.receiver,
        }
    }
}

/// [`EnquireRequest`] as the v1 endpoint takes it, over [`SharedBillV1`].
#[derive(Debug, ToSchema, BorshSerialize, BorshDeserialize)]
pub struct EnquireRequestV1 {
    pub content: SharedBillV1,
    #[borsh(
        serialize_with = "serialize_as_str",
        deserialize_with = "deserialize_from_str"
    )]
    /// corresponding secret key must be used later in key_client::mint request
    pub minting_pubkey: cashu::PublicKey,
}

#[derive(Debug, Serialize, Deserialize, BorshSerialize, BorshDeserialize, ToSchema)]
pub struct BillInfo {
    #[schema(value_type = String)]
    pub id: BillId,
    pub drawee: BillIdentParticipant,
    pub drawer: BillIdentParticipant,
    pub payee: BillParticipant,
    pub endorsees: Vec<BillParticipant>,
    pub sum: amount::Amount,
    #[borsh(
        serialize_with = "serialize_bill_date",
        deserialize_with = "deserialize_bill_date"
    )]
    #[serde(with = "crate::wire::bill_date")]
    pub maturity_date: time::Date,
    #[borsh(
        serialize_with = "serialize_vec_of_strs",
        deserialize_with = "deserialize_vec_of_strs"
    )]
    #[schema(value_type = Vec<String>)]
    pub file_urls: Vec<url::Url>, // urls of files, encrypted and uploaded for the mint to the mint's relay
}

///--------------------------- Enquire mint quote
#[derive(Debug, ToSchema, BorshSerialize, BorshDeserialize)]
pub struct EnquireRequest {
    pub content: SharedBill,
    #[borsh(
        serialize_with = "serialize_as_str",
        deserialize_with = "deserialize_from_str"
    )]
    /// corresponding secret key must be used later in key_client::mint request
    #[schema(value_type = String)]
    pub minting_pubkey: secp::PublicKey,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SignedEnquireRequest {
    pub content: String, // base64, borsh serialized EnquireRequest
    #[schema(value_type = String)]
    pub signature: secp::schnorr::Signature,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct EnquireReply {
    pub id: uuid::Uuid,
}

/// --------------------------- Look up quote
/// StatusReply for quote status look up by users
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(tag = "status")]
pub enum StatusReply {
    Pending,
    Canceled {
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
    },
    Denied {
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
    },
    Offered {
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        #[serde(with = "time::serde::rfc3339")]
        expiration_date: time::OffsetDateTime,
        discounted: u64,
        #[schema(value_type = String)]
        #[serde(with = "secp_compat")]
        wallet_pubkey: secp::PublicKey,
    },
    OfferExpired {
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
        discounted: u64,
    },
    Accepted {
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
        #[schema(value_type = String)]
        #[serde(with = "secp_compat")]
        wallet_pubkey: secp::PublicKey,
    },
    Rejected {
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
        discounted: u64,
    },
    MintingEnabled {
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
        #[schema(value_type = String)]
        #[serde(with = "secp_compat")]
        wallet_pubkey: secp::PublicKey,
        minted_amount: u64,
    },
    FailedEbillValidation {
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
        #[schema(value_type = String)]
        #[serde(with = "secp_compat")]
        wallet_pubkey: secp::PublicKey,
    },
}

/// --------------------------- List quotes
#[derive(Debug, Default, Serialize, Deserialize, IntoParams)]
pub struct ListParam {
    #[serde(default, with = "crate::wire::bill_date::option")]
    pub bill_maturity_date_from: Option<time::Date>,
    #[serde(default, with = "crate::wire::bill_date::option")]
    pub bill_maturity_date_to: Option<time::Date>,
    pub status: Option<InfoReplyDiscriminants>,
    #[param(value_type = Option<String>)]
    pub bill_id: Option<BillId>,
    #[param(value_type = Option<String>)]
    pub bill_drawee_id: Option<NodeId>,
    #[param(value_type = Option<String>)]
    pub bill_drawer_id: Option<NodeId>,
    #[param(value_type = Option<String>)]
    pub bill_payer_id: Option<NodeId>,
    #[param(value_type = Option<String>)]
    pub bill_holder_id: Option<NodeId>,
    #[param(value_type = Option<String>)]
    pub bill_currency_unit: Option<ecash::CurrencyUnit>,
    pub sort: Option<ListSort>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, strum::Display)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ListSort {
    BillMaturityDateDesc,
    BillMaturityDateAsc,
    SubmittedDesc,
    SubmittedAsc,
    AmountDesc,
    AmountAsc,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ListReply {
    pub quotes: Vec<uuid::Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LightInfo {
    pub id: uuid::Uuid,
    pub status: InfoReplyDiscriminants,
    pub sum: amount::Amount,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ListReplyLight {
    pub quotes: Vec<LightInfo>,
}

pub use super::common::{PaginatedResponse, Pagination};

/// --------------------------- Quote info request
#[derive(Debug, Serialize, Deserialize, ToSchema, strum::EnumDiscriminants)]
#[serde(rename_all = "PascalCase", tag = "status")]
#[strum_discriminants(derive(Serialize, Deserialize, ToSchema, strum::Display))]
pub enum InfoReply {
    Pending {
        id: uuid::Uuid,
        bill: BillInfo,
        #[serde(with = "time::serde::rfc3339")]
        submitted: time::OffsetDateTime,
        #[serde(with = "time::serde::rfc3339")]
        suggested_expiration: time::OffsetDateTime,
    },
    Canceled {
        id: uuid::Uuid,
        bill: BillInfo,
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
    },
    Offered {
        id: uuid::Uuid,
        bill: BillInfo,
        #[serde(with = "time::serde::rfc3339")]
        ttl: time::OffsetDateTime,
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
    },
    OfferExpired {
        id: uuid::Uuid,
        bill: BillInfo,
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
        discounted: u64,
    },
    Denied {
        id: uuid::Uuid,
        bill: BillInfo,
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
    },
    Accepted {
        id: uuid::Uuid,
        bill: BillInfo,
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
    },
    Rejected {
        id: uuid::Uuid,
        bill: BillInfo,
        #[serde(with = "time::serde::rfc3339")]
        tstamp: time::OffsetDateTime,
        discounted: u64,
    },
    MintingEnabled {
        id: uuid::Uuid,
        bill: BillInfo,
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
        fee: u64,
    },
    FailedEbillValidation {
        id: uuid::Uuid,
        bill: BillInfo,
        #[schema(value_type = String)]
        keyset_id: ecash::Id,
        discounted: u64,
    },
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ListPendingQueryRequest {
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub since: Option<time::OffsetDateTime>,
}

/// --------------------------- Update quote status request
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "PascalCase", tag = "action")]
pub enum UpdateQuoteRequest {
    Deny,
    Offer {
        discounted: u64,
        #[serde(default, with = "time::serde::rfc3339::option")]
        ttl: Option<time::OffsetDateTime>,
    },
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "PascalCase", tag = "status")]
pub enum UpdateQuoteResponse {
    Denied,
    Offered {
        discounted: u64,
        #[serde(with = "time::serde::rfc3339")]
        ttl: time::OffsetDateTime,
    },
}

/// --------------------------- Resolve quote
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "PascalCase", tag = "action")]
pub enum ResolveOffer {
    Reject,
    Accept,
}

/// --------------------------- Get encrypted bill file from request to mint
#[derive(Debug, Serialize, Deserialize, IntoParams, ToSchema)]
pub struct RequestEncryptedFileUrlPayload {
    #[schema(value_type = String)]
    pub file_url: url::Url,
}

/// --------------------------- Enable minting of accepted quote
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct EnableMintingRequest {}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct EnableMintingResponse {}

///--------------------------- Fetch Data based on a shared bill
#[derive(BorshSerialize, BorshDeserialize, Serialize, Deserialize, Debug, Clone, ToSchema)]
pub struct SharedBillData {
    #[schema(value_type = String)]
    pub bill_id: BillId,
    pub data: String, // The base58 encoded, encrypted, borshed BillBlockPlaintextWrappers of the bill
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecash;

    #[test]
    fn tstamp_json_wire_compat() {
        let reply = StatusReply::Canceled {
            tstamp: time::macros::datetime!(2026-08-03 12:00:00 UTC),
        };
        let json = serde_json::to_string(&reply).unwrap();
        assert_eq!(
            json,
            r#"{"status":"Canceled","tstamp":"2026-08-03T12:00:00Z"}"#
        );
        let deserialized: StatusReply = serde_json::from_str(&json).unwrap();
        assert!(
            matches!(deserialized, StatusReply::Canceled { tstamp } if tstamp.unix_timestamp() == 1_785_758_400)
        );
    }

    fn sample_bill_info() -> BillInfo {
        let (_, participant) = crate::wire::test_utils::random_identity_public_data();
        BillInfo {
            id: crate::core::test_utils::random_bill_id(),
            drawee: participant.clone(),
            drawer: participant.clone(),
            payee: BillParticipant::Ident(participant.clone()),
            endorsees: vec![],
            sum: amount::Amount {
                amount: 1500,
                ..Default::default()
            },
            maturity_date: time::macros::date!(2026 - 11 - 03),
            file_urls: vec![],
        }
    }

    /// A quote's sum has no keyset id beside it, so it carries its own unit. Bodies
    /// written before `Amount` sent a bare integer, and those still read back as sat.
    #[test]
    fn quote_sums_carry_their_unit() {
        let eur = ecash::CurrencyUnit::new("eur").expect("unit");

        let light = LightInfo {
            id: uuid::Uuid::nil(),
            status: InfoReplyDiscriminants::Offered,
            sum: amount::Amount {
                amount: 1500,
                unit: eur,
            },
        };
        let json = serde_json::to_value(&light).expect("serialize");
        assert_eq!(json["sum"]["amount"], 1500);
        assert_eq!(json["sum"]["unit"], "eur");

        let legacy = serde_json::json!({
            "id": uuid::Uuid::nil(),
            "status": "Offered",
            "sum": 1500,
        });
        let parsed: LightInfo = serde_json::from_value(legacy).expect("deserialize");
        assert_eq!(parsed.sum.amount, 1500);
        assert_eq!(parsed.sum.unit, ecash::DEFAULT_CURRENCY_UNIT);

        // the bill inside a quote reply carries its unit the same way
        let bill = BillInfo {
            sum: amount::Amount {
                amount: 1500,
                unit: eur,
            },
            ..sample_bill_info()
        };
        let json = serde_json::to_value(&bill).expect("serialize");
        assert_eq!(json["sum"]["amount"], 1500);
        assert_eq!(json["sum"]["unit"], "eur");
    }

    fn sample_shared_bill() -> SharedBill {
        SharedBill {
            bill_id: crate::core::test_utils::random_bill_id(),
            data: String::from("base58-encrypted-blocks"),
            file_urls: vec![url::Url::parse("https://relay.example/file").expect("url")],
            hash: String::from("hash"),
            signature: String::from("signature"),
            receiver: bitcoin::PublicKey::new(crate::core::generate_random_keypair().public_key()),
        }
    }

    /// `SharedBill` is what `SignedEnquireRequest` signs, so its borsh bytes must stay
    /// exactly what they were. The frozen copy is the alarm: if this fails, every
    /// signature made by a deployed peer stops verifying.
    #[test]
    fn shared_bill_borsh_encoding_is_frozen() {
        let bill = sample_shared_bill();
        let v1 = SharedBillV1 {
            bill_id: bill.bill_id.clone(),
            data: bill.data.clone(),
            file_urls: bill.file_urls.clone(),
            hash: bill.hash.clone(),
            signature: bill.signature.clone(),
            receiver: bill.receiver,
        };

        let bytes = borsh::to_vec(&bill).expect("serialize");
        let v1_bytes = borsh::to_vec(&v1).expect("serialize");
        assert_eq!(bytes, v1_bytes);

        // and each layout reads the other's bytes whole, with nothing left over
        let parsed = SharedBillV1::try_from_slice(&bytes).expect("deserialize");
        assert_eq!(borsh::to_vec(&parsed).expect("serialize"), v1_bytes);
        let back = SharedBill::try_from_slice(&v1_bytes).expect("deserialize");
        assert_eq!(borsh::to_vec(&back).expect("serialize"), bytes);
    }

    /// The two enquire payloads differ only in which `SharedBill` they name, so the v1 and
    /// v2 endpoints send identical bytes today. The split is what lets them diverge later
    /// without a third version, and the conversion keeps callers from caring which they
    /// hold.
    #[test]
    fn the_two_enquire_payloads_agree_byte_for_byte() {
        let bill = sample_shared_bill();
        let minting_pubkey = crate::core::generate_random_keypair().public_key();

        let v2 = EnquireRequest {
            content: bill.clone(),
            minting_pubkey,
        };
        let v1 = EnquireRequestV1 {
            content: SharedBillV1::from(bill.clone()),
            minting_pubkey: ecash::public_key_secp2cashu(&minting_pubkey),
        };
        assert_eq!(
            borsh::to_vec(&v1).expect("serialize"),
            borsh::to_vec(&v2).expect("serialize")
        );

        // and the conversion is lossless both ways
        let round_tripped = SharedBill::from(SharedBillV1::from(bill.clone()));
        assert_eq!(
            borsh::to_vec(&round_tripped).expect("serialize"),
            borsh::to_vec(&bill).expect("serialize")
        );
    }

    /// The two enquire versions must not collide on a path.
    #[test]
    fn the_versioned_endpoints_are_distinct() {
        use crate::client::admin::quote::web_ep;
        assert_ne!(web_ep::ENQUIRE_V1_EXT, web_ep::ENQUIRE_V2_EXT);
        assert_ne!(web_ep::ENQUIRE_V1, web_ep::ENQUIRE_V2);
    }

    #[test]
    fn option_tstamp_json_wire_compat() {
        let request = UpdateQuoteRequest::Offer {
            discounted: 7,
            ttl: Some(time::macros::datetime!(2026-08-03 12:00:00 UTC)),
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            json,
            r#"{"action":"Offer","discounted":7,"ttl":"2026-08-03T12:00:00Z"}"#
        );
        let request = UpdateQuoteRequest::Offer {
            discounted: 7,
            ttl: None,
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"action":"Offer","discounted":7,"ttl":null}"#);
        // a payload predating the optional ttl still parses
        let missing: UpdateQuoteRequest =
            serde_json::from_str(r#"{"action":"Offer","discounted":7}"#).unwrap();
        assert!(matches!(
            missing,
            UpdateQuoteRequest::Offer { ttl: None, .. }
        ));
    }

    #[test]
    fn option_bill_date_json_wire_compat() {
        let params = ListParam {
            bill_maturity_date_from: Some(time::macros::date!(2026 - 08 - 03)),
            ..Default::default()
        };
        let json = serde_json::to_value(&params).unwrap();
        assert_eq!(json["bill_maturity_date_from"], "2026-08-03");
        assert_eq!(json["bill_maturity_date_to"], serde_json::Value::Null);
        let deserialized: ListParam = serde_json::from_value(json).unwrap();
        assert_eq!(
            deserialized.bill_maturity_date_from,
            Some(time::macros::date!(2026 - 08 - 03))
        );
        let missing: ListParam = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.bill_maturity_date_from, None);
    }

    /// The quote messages as they were laid out before their key fields became
    /// `secp::PublicKey`.
    mod wire_compat {
        use super::*;
        use crate::{cashu, core, core_tests, ecash, wire::common::assert_wire_compat};

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "status")]
        enum StatusReplyV1 {
            Offered {
                keyset_id: cashu::Id,
                #[serde(with = "time::serde::rfc3339")]
                expiration_date: time::OffsetDateTime,
                discounted: u64,
                wallet_pubkey: cashu::PublicKey,
            },
            Accepted {
                keyset_id: cashu::Id,
                discounted: u64,
                wallet_pubkey: cashu::PublicKey,
            },
            MintingEnabled {
                keyset_id: cashu::Id,
                discounted: u64,
                wallet_pubkey: cashu::PublicKey,
                minted_amount: u64,
            },
            FailedEbillValidation {
                keyset_id: cashu::Id,
                discounted: u64,
                wallet_pubkey: cashu::PublicKey,
            },
        }

        #[derive(BorshSerialize, BorshDeserialize)]
        struct EnquireRequestV1 {
            content: SharedBill,
            #[borsh(
                serialize_with = "serialize_as_str",
                deserialize_with = "deserialize_from_str"
            )]
            minting_pubkey: cashu::PublicKey,
        }

        fn keyset_id() -> ecash::Id {
            ecash::Id::from_bytes(&[0, 173, 38, 140, 77, 31, 88, 38]).expect("id")
        }

        fn key() -> secp::PublicKey {
            core::generate_random_keypair().public_key()
        }

        fn as_cashu(key: &secp::PublicKey) -> cashu::PublicKey {
            ecash::public_key_secp2cashu(key)
        }

        #[test]
        fn status_reply_offered_wire_compat() {
            let wallet_pubkey = key();
            let expiration_date = time::macros::datetime!(2026-08-03 12:00:00 UTC);
            assert_wire_compat(
                &StatusReply::Offered {
                    keyset_id: keyset_id(),
                    expiration_date,
                    discounted: 1200,
                    wallet_pubkey,
                },
                &StatusReplyV1::Offered {
                    keyset_id: keyset_id().into(),
                    expiration_date,
                    discounted: 1200,
                    wallet_pubkey: as_cashu(&wallet_pubkey),
                },
            );
        }

        #[test]
        fn status_reply_accepted_wire_compat() {
            let wallet_pubkey = key();
            assert_wire_compat(
                &StatusReply::Accepted {
                    keyset_id: keyset_id(),
                    discounted: 1200,
                    wallet_pubkey,
                },
                &StatusReplyV1::Accepted {
                    keyset_id: keyset_id().into(),
                    discounted: 1200,
                    wallet_pubkey: as_cashu(&wallet_pubkey),
                },
            );
        }

        #[test]
        fn status_reply_minting_enabled_wire_compat() {
            let wallet_pubkey = key();
            assert_wire_compat(
                &StatusReply::MintingEnabled {
                    keyset_id: keyset_id(),
                    discounted: 1200,
                    wallet_pubkey,
                    minted_amount: 1000,
                },
                &StatusReplyV1::MintingEnabled {
                    keyset_id: keyset_id().into(),
                    discounted: 1200,
                    wallet_pubkey: as_cashu(&wallet_pubkey),
                    minted_amount: 1000,
                },
            );
        }

        #[test]
        fn status_reply_failed_ebill_validation_wire_compat() {
            let wallet_pubkey = key();
            assert_wire_compat(
                &StatusReply::FailedEbillValidation {
                    keyset_id: keyset_id(),
                    discounted: 1200,
                    wallet_pubkey,
                },
                &StatusReplyV1::FailedEbillValidation {
                    keyset_id: keyset_id().into(),
                    discounted: 1200,
                    wallet_pubkey: as_cashu(&wallet_pubkey),
                },
            );
        }

        /// `EnquireRequest` is borshed and then schnorr-signed, so a diverging byte here
        /// would invalidate every signature already issued over one.
        #[test]
        fn enquire_request_borsh_wire_compat() {
            let minting_pubkey = key();
            let content = SharedBill {
                bill_id: core_tests::random_bill_id(),
                data: "payload".to_string(),
                file_urls: vec![],
                hash: "a-hash".to_string(),
                signature: "a-signature".to_string(),
                receiver: bitcoin::PublicKey::new(key()),
            };
            let request = EnquireRequest {
                content: content.clone(),
                minting_pubkey,
            };
            let v1 = EnquireRequestV1 {
                content,
                minting_pubkey: as_cashu(&minting_pubkey),
            };
            let bytes = borsh::to_vec(&request).expect("serialize");
            let v1_bytes = borsh::to_vec(&v1).expect("serialize");
            assert_eq!(bytes, v1_bytes, "borsh encodings diverge");
            let back: EnquireRequest =
                borsh::from_slice(&v1_bytes).expect("the new type reads a v1 blob");
            assert_eq!(borsh::to_vec(&back).expect("serialize"), bytes);
            assert_eq!(back.minting_pubkey, minting_pubkey);
        }
    }
}
