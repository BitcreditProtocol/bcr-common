// ----- standard library imports
use std::collections::BTreeMap;
// ----- extra library imports
use bitcoin::{
    XOnlyPublicKey,
    hashes::{Hash, sha256::Hash as Sha256Hash},
    secp256k1 as secp,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
// ----- local imports
use crate::{
    core::BillId,
    ecash,
    wire::{
        attestation::AttestedFingerprints, bill as wire_bill, common::secp_compat,
        exchange as wire_exchange, keys as wire_keys,
    },
};

// ----- end imports

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PathRequest {
    #[schema(value_type = String)]
    pub origin_mint_url: reqwest::Url,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicKeyResponse {
    pub public_key: secp::PublicKey,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OfflineResponse {
    pub offline: bool,
    /// Frozen-tip digest the wallet signs exchanges against. `Some` iff `offline`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_digest: Option<[u8; 32]>,
}

///--------------------------- Connected Mint
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectedMintResponse {
    pub mint: reqwest::Url,
    pub clowder: reqwest::Url,
    #[schema(value_type = String)]
    pub node_id: secp::PublicKey,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConnectedMintsResponse {
    pub mints: Vec<ConnectedMintResponse>,
}

///--------------------------- Exchange
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExchangeRequest {
    pub alpha_proofs: Vec<cashu::Proof>,
    pub exchange_path: Vec<secp::PublicKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExchangeResponse {
    pub beta_proofs: Vec<cashu::Proof>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubstituteExchangeRequest {
    pub proofs: Vec<wire_keys::ProofFingerprint>,
    pub locks: Vec<Sha256Hash>,
    pub wallet_pubkey: secp::PublicKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubstituteExchangeResponse {
    pub outputs: Vec<cashu::Proof>,
    pub signature: secp::schnorr::Signature,
}

///--------------------------- Alpha State
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub enum SimpleAlphaState {
    /// Last seen timestamp
    Online(u64),
    /// Last seen timestamp
    Interim(u64),
    /// Last seen timestamp
    Offline(u64),
    /// Pre Rabid
    Rabid(String),
    /// Post Rabid
    ConfiscatedRabid(bitcoin::Txid, secp::PublicKey, String),
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AlphaStateResponse {
    pub state: SimpleAlphaState,
}

///--------------------------- Wallet-side Event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WalletEvent {
    Swap {
        minted: Vec<cashu::BlindSignature>,
    },
    Mint {
        minted: Vec<cashu::BlindSignature>,
    },
    Melt {
        #[serde(with = "secp_compat::vec")]
        burned: Vec<secp::PublicKey>,
        qid: String,
    },
}

///--------------------------- Redemption activation Event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedemptionActivationEvent {
    pub keyset_id: ecash::KeySetInfo,
    pub ebills: Vec<wire_bill::BillShortDescription>,
}

///--------------------------- Perceived State
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
pub enum MintState {
    Online,
    Offline,
    Interim,
    Rabid,
}
/// One outage as the alpha's Betas collectively hold it against the alpha.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq, Default)]
pub struct PendingOutage {
    pub evidence_digest: [u8; 32],
    #[schema(value_type = Option<String>)]
    pub substitute: Option<secp::PublicKey>,
    pub betas_holding: usize,
    pub pending_exchanges: usize,
    pub pending_amount: u64,
}

/// Reflects what the majority of Beta mints think about the current Alpha mint
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PerceivedState {
    #[schema(value_type = Option<String>)]
    pub substitute_beta: Option<secp::PublicKey>,
    pub alpha_state: MintState,
    /// Earliest beta-reported offline onset, Unix seconds; `Some` iff `alpha_state != Online`.
    pub offline_since: Option<u64>,
    /// Outages the Betas still hold against this alpha; empty once it is online.
    #[serde(default)]
    pub pending_outages: Vec<PendingOutage>,
}

///--------------------------- Accounting

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SupplyResponse {
    pub credit: u64,
    pub debit: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BitcoinAmountResponse {
    #[schema(value_type = u64)]
    pub amount: bitcoin::Amount,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EbillAmountResponse {
    pub amount: u64,
    /// Ebill value, not on-chain bitcoin: a bill can be issued in any currency
    #[serde(default)]
    pub unit: ecash::CurrencyUnit,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EiouAmountResponse {
    pub amount: u64,
}

/// Collateral backing eCash and circulating supply information regarding eCash
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Coverage {
    pub debit_circulating_supply: u64,
    pub credit_circulating_supply: u64,
    #[schema(value_type = u64)]
    pub onchain_collateral: bitcoin::Amount,
    #[schema(value_type = u64)]
    pub ebill_collateral: bitcoin::Amount,
    pub eiou_collateral: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MintCollateralResponse {
    #[schema(value_type = u64)]
    pub onchain: bitcoin::Amount,
    #[schema(value_type = u64)]
    pub ebill: bitcoin::Amount,
    pub eiou: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MintCirculatingSupplyResponse {
    pub debit: u64,
    pub credit: u64,
}

///--------------------------- Clowder Node Information

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ClowderNodeInfo {
    #[schema(value_type = String)]
    pub change_address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
    /// Address dedicated to receiving brc-20 eIOU tokens
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub eiou_address: Option<bitcoin::Address<bitcoin::address::NetworkUnchecked>>,
    /// FROST aggregated public key
    #[schema(value_type = String)]
    pub multisig_agg_xonly: XOnlyPublicKey,
    #[schema(value_type = String)]
    #[serde(with = "secp_compat")]
    pub node_id: secp::PublicKey,
    pub uptime_timestamp: u64,
    pub version: String,
    #[schema(value_type = String)]
    pub network: bitcoin::Network,
}

///--------------------------- Onchain Mint Information

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OnchainAddressRequest {
    #[schema(value_type = String)]
    pub quote_id: uuid::Uuid,
    pub keyset_id: cashu::Id,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OnchainAddressResponse {
    #[schema(value_type = String)]
    pub address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VerifyMintPaymentResponse {
    #[schema(value_type = u64)]
    pub amount: bitcoin::Amount,
    pub settled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VerifyMintPaymentRequest {
    #[schema(value_type = String)]
    pub quote_id: uuid::Uuid,
    pub keyset_id: cashu::Id,
    pub min_confirmations: u32,
    #[schema(value_type = u64)]
    pub payment_amount: bitcoin::Amount,
    pub expiry: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MintDepositsResponse {
    pub deposits: Vec<crate::wire::mint::OnchainMintDeposit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VerifyMintReclaimRequest {
    #[schema(value_type = String)]
    pub quote_id: uuid::Uuid,
    pub keyset_id: cashu::Id,
    pub min_confirmations: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VerifyMintReclaimResponse {
    #[schema(value_type = u64)]
    pub uncredited: bitcoin::Amount,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VerifyEbillMintPaymentRequest {
    #[schema(value_type = String)]
    pub bill_id: BillId,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeriveEbillPaymentAddressRequest {
    #[schema(value_type = String)]
    pub alpha_node_id: secp::PublicKey,
    #[schema(value_type = String)]
    pub bill_id: BillId,
    pub block_id: u64,
    #[schema(value_type = String)]
    pub previous_block_hash: Sha256Hash,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeriveEbillPaymentAddressResponse {
    #[schema(value_type = String)]
    pub payment_address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
}

///--------------------------- Keyset Creation

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeysetCreationRequest {
    pub id: cashu::Id,
    pub expiry: u64,
    pub unit: cashu::CurrencyUnit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeysetCreationResponse {
    #[serde(with = "secp_compat::btreemap_values")]
    pub public_keys: BTreeMap<u64, secp::PublicKey>,
    pub id: cashu::Id,
    pub expiry: u64,
    pub unit: cashu::CurrencyUnit,
}

///--------------------------- Mint Onchain

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintOnchainRequest {
    pub keyset_id: cashu::Id,
    pub quote_id: uuid::Uuid,
    pub amount: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reclaim: Option<Box<MintOnchainReclaim>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintOnchainReclaim {
    pub amount: u64,
    pub wallet_key: secp::PublicKey,
    pub outputs: Vec<cashu::BlindedMessage>,
    pub signature: secp::schnorr::Signature,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintOnchainResponse {
    pub signatures: Vec<cashu::BlindSignature>,
}

///--------------------------- Redemption

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestToPayEbillRequest {
    pub payment_address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
    pub bill_id: crate::core::BillId,
    pub block_id: u64,
    pub previous_block_hash: bitcoin::hashes::sha256::Hash,
    pub amount: bitcoin::Amount,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestToPayEbillResponse {}

///--------------------------- Register Ebill

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterEbillRequest {
    pub bill_id: crate::core::BillId,
    pub amount: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<cashu::CurrencyUnit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterEbillResponse {}

///--------------------------- Mint Ebill

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintEbillRequest {
    pub keyset_id: cashu::Id,
    pub quote_id: uuid::Uuid,
    pub bill_id: crate::core::BillId,
    pub amount: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintEbillResponse {
    pub signatures: Vec<cashu::BlindSignature>,
}

///--------------------------- Mint Foreign eCash

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintForeignEcashRequest {
    pub proofs: Vec<cashu::Proof>,
    pub exchange_path: Vec<secp::PublicKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintForeignEcashResponse {
    pub proofs: Vec<cashu::Proof>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintForeignOfflineEcashRequest {
    pub fingerprints: Vec<wire_keys::ProofFingerprint>,
    pub hashes: Vec<bitcoin::hashes::sha256::Hash>,
    #[serde(with = "secp_compat")]
    pub wallet_pk: secp::PublicKey,
    /// Required on offline issuances. Optional (with `wallet_signature`) only so
    /// older ledger entries re-serialize byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exchange_digest: Option<[u8; 32]>,
    /// Over the exchange digest; only wallet-signed reports can spend its proofs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallet_signature: Option<secp::schnorr::Signature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintForeignOfflineEcashResponse {
    pub proofs: Vec<cashu::Proof>,
}

///--------------------------- Offline Spend (Alpha's recovery ledger entries)
/// One exchange marked spent on Alpha's chain. Carries the wallet's signed
/// claim verbatim so any Beta can authenticate the spend on its own.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineSpendRequest {
    pub exchange: wire_exchange::ExchangeBroadcast,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineSpendResponse {}

/// Streamed after the spend entries. A Beta resumes lease acks once this
/// marker is on the chain and every exchange it witnessed is spent on it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutageCloseRequest {
    pub evidence_digest: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutageCloseResponse {}

///--------------------------- Burn (a mint retiring its own eCash)
/// Takes eCash out of circulation that nothing backs: an exchange HTLC that expired
/// unclaimed leaves its issuer holding value it never collected collateral for.
/// Spends the proofs without issuing anything, so supply falls by their amount.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BurnRequest {
    pub proofs: Vec<cashu::Proof>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BurnResponse {}

/// The treasury releases the credit it holds, once the bill behind its keyset has paid.
/// Issues nothing, so supply falls by the amount of the proofs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BurnHeldCreditRequest {
    pub proofs: Vec<cashu::Proof>,
    /// Hash of the earlier `BillPayment` entry for the bill behind the keyset.
    pub bill_payment: Sha256Hash,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BurnHeldCreditResponse {}

///--------------------------- Offline Redeem (Alpha issues against a spend entry)
/// Carries the wallet's claim verbatim, so any Beta can judge the issuance from the
/// spend entry already on the chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineRedeemRequest {
    pub redemption: wire_exchange::RedeemOfflineExchangeRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineRedeemResponse {
    pub signatures: Vec<cashu::BlindSignature>,
}

/// What the node authorised; the mint issues against this, never the request's total.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RedeemOfflineExchangeAuthorization {
    pub amount: u64,
}

///--------------------------- Lease Acknowledgment

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaseAckRequest {
    pub alpha_id: secp::PublicKey,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaseAckResponse {
    pub beta_id: secp::PublicKey,
    pub alpha_id: secp::PublicKey,
    pub tip_seq: u64,
    /// Echoes the request timestamp; signed so an old ack cannot renew a lease.
    pub timestamp: u64,
    pub signature: secp::schnorr::Signature,
}

/// Domain separation tag for a Beta lease acknowledgment signature.
pub const DOMAIN_TAG_LEASE: &[u8] = b"bcr/exchange/lease/v1";

/// `SHA256(DOMAIN_TAG_LEASE || alpha_id || beta_id || tip_seq || timestamp)`.
pub fn lease_ack_message(
    alpha_id: &secp::PublicKey,
    beta_id: &secp::PublicKey,
    tip_seq: u64,
    timestamp: u64,
) -> secp::Message {
    let mut msg = Vec::with_capacity(DOMAIN_TAG_LEASE.len() + 33 + 33 + 8 + 8);
    msg.extend_from_slice(DOMAIN_TAG_LEASE);
    msg.extend_from_slice(&alpha_id.serialize());
    msg.extend_from_slice(&beta_id.serialize());
    msg.extend_from_slice(&tip_seq.to_be_bytes());
    msg.extend_from_slice(&timestamp.to_be_bytes());
    secp::Message::from_digest(*Sha256Hash::hash(&msg).as_ref())
}

impl LeaseAckResponse {
    /// True only for a verified ack to this exact poll: same alpha and timestamp.
    pub fn authenticates(&self, request: &LeaseAckRequest) -> bool {
        self.alpha_id == request.alpha_id
            && self.timestamp == request.timestamp
            && self.verify().is_ok()
    }

    pub fn verify(&self) -> Result<(), secp::Error> {
        let msg = lease_ack_message(&self.alpha_id, &self.beta_id, self.tip_seq, self.timestamp);
        secp::global::SECP256K1.verify_schnorr(
            &self.signature,
            &msg,
            &self.beta_id.x_only_public_key().0,
        )
    }
}

///--------------------------- Mint EIOU

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintEiouRequest {
    pub keyset_id: cashu::Id,
    pub quote_id: uuid::Uuid,
    pub amount: u64,
    pub expiry: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintEiouResponse {}

///--------------------------- Melt Onchain

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeltOnchainRequest {
    pub quote: uuid::Uuid,
    pub address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
    pub amount: bitcoin::Amount,
    pub inputs: Vec<cashu::Proof>,
    pub fees: Vec<cashu::BlindSignature>,
    pub commitment: secp::schnorr::Signature,
    /// total tx fee the user pays; None = legacy dynamic-fee path
    /// optional to keep ledger entries byte-identical under CBOR re-serialization
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_fee: Option<bitcoin::Amount>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credit_stored: Vec<cashu::BlindSignature>,
    /// One per `credit_stored` signature, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credit_held: Vec<HeldCredit>,
    /// Must be spent together with the melt: the ledger exposes their secrets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exchange_proofs: Vec<cashu::Proof>,
}

/// What the treasury holds behind a `credit_stored` signature: `Y = hash_to_curve(x)`, the
/// unblinded signature and the blinding factor. Spending the proof needs the secret `x`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeldCredit {
    pub y: cashu::PublicKey,
    pub c: cashu::PublicKey,
    pub r: cashu::SecretKey,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeltOnchainResponse {
    pub txid: bitcoin::Txid,
}

///--------------------------- Melt Quote Onchain

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeltQuoteOnchainRequest {
    pub quote_id: uuid::Uuid,
    pub inputs: AttestedFingerprints,
    pub address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
    pub admin_fees: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub credit_fee: u64,
    pub network_fees: bitcoin::Amount,
    pub expiry: u64,
    #[serde(with = "secp_compat")]
    pub wallet_key: secp::PublicKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeltQuoteOnchainResponse {
    pub commitment: secp::schnorr::Signature,
}

///--------------------------- Mint Quote Onchain

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintQuoteOnchainRequest {
    pub quote_id: uuid::Uuid,
    pub address: String,
    pub payment_amount: bitcoin::Amount,
    pub expiry: u64,
    pub blinded_messages: Vec<cashu::nuts::BlindedMessage>,
    #[serde(with = "secp_compat")]
    pub wallet_key: secp::PublicKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintQuoteOnchainResponse {
    pub commitment: secp::schnorr::Signature,
}

///--------------------------- Offline Exchange Sign

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineExchangeSignRequest {
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineExchangeSignResponse {
    pub signature: secp::schnorr::Signature,
}

///--------------------------- Swap Commitment

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapCommitmentRequest {
    pub inputs: AttestedFingerprints,
    pub outputs: Vec<cashu::BlindedMessage>,
    pub expiry: u64,
    #[serde(with = "secp_compat")]
    pub wallet_key: secp::PublicKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapCommitmentResponse {
    pub commitment: secp::schnorr::Signature,
}

///--------------------------- Swap

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapRequest {
    pub proofs: Vec<cashu::Proof>,
    pub blinds: Vec<cashu::BlindedMessage>,
    pub commitment: secp::schnorr::Signature,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapResponse {
    pub signatures: Vec<cashu::BlindSignature>,
    pub fees: Vec<cashu::BlindSignature>,
}

///--------------------------- Heartbeat

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeartbeatResponse {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeartbeatRequest {
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintSwapRequest {
    pub proofs: Vec<cashu::Proof>,
    pub signatures: Vec<cashu::BlindSignature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntermintOriginResponse {
    pub node_id: secp::PublicKey,
    pub mint_url: reqwest::Url,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProofsRequest {
    pub proofs: Vec<cashu::Proof>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FingerprintRequest {
    pub proofs: Vec<wire_keys::ProofFingerprint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProofsResponse {
    pub proofs: Vec<cashu::Proof>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntermintValidProofs {
    pub valid_proofs: Vec<cashu::Proof>,
    pub amount: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidFingerprints {
    pub valid_proofs: Vec<wire_keys::ProofFingerprint>,
    pub amount: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckStateRequest {
    #[serde(with = "secp_compat::vec")]
    pub ys: Vec<secp::PublicKey>,
    pub ids: Vec<cashu::Id>,
}

///--------------------------- Reply envelope

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum ClowderRejection {
    #[error("proof at index {index} already spent")]
    AlreadySpent { index: u32 },
    #[error("commitment inputs reserved")]
    InputsReserved,
    #[error("commitment outputs reserved")]
    OutputsReserved,
    #[error("commitment not found")]
    CommitmentNotFound,
    #[error("commitment mismatch")]
    CommitmentMismatch,
    #[error("signature at index {index} already issued")]
    DuplicateSignature { index: u32 },
    #[error("expired")]
    Expired,
    #[error("invalid fees")]
    InvalidFees,
    #[error("mint lease expired")]
    LeaseExpired,
    #[error("request could not be decoded")]
    Malformed,
    #[error("proof failed verification")]
    InvalidProof,
    #[error("{0}")]
    InvalidRequest(String),
    #[error("{0} not found")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("signing service unavailable, retry later")]
    SigningUnavailable,
    #[error("ledger busy, retry later")]
    LedgerBusy,
    #[error("storage unavailable, retry later")]
    StorageUnavailable,
    #[error("mint is syncing, retry later")]
    Syncing,
    #[error("internal error: {0}")]
    Internal(String),
}

impl ClowderRejection {
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::SigningUnavailable | Self::LedgerBusy | Self::StorageUnavailable | Self::Syncing
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ClowderReply<T> {
    Ok(T),
    Err(ClowderRejection),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cbor_roundtrip<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
        let mut bytes = Vec::new();
        ciborium::into_writer(value, &mut bytes).expect("serialize");
        ciborium::from_reader(bytes.as_slice()).expect("deserialize")
    }

    #[test]
    fn clowder_reply_ok_roundtrip() {
        let keypair = secp::Keypair::new_global(&mut rand::thread_rng());
        let msg = secp::Message::from_digest([9u8; 32]);
        let commitment = secp::global::SECP256K1.sign_schnorr(&msg, &keypair);
        let reply = ClowderReply::Ok(SwapCommitmentResponse { commitment });
        match cbor_roundtrip(&reply) {
            ClowderReply::Ok(r) => assert_eq!(r.commitment, commitment),
            ClowderReply::Err(e) => panic!("expected Ok, got {e}"),
        }
    }

    #[test]
    fn clowder_reply_err_roundtrip() {
        let reply = ClowderReply::<SwapCommitmentResponse>::Err(ClowderRejection::AlreadySpent {
            index: 3,
        });
        match cbor_roundtrip(&reply) {
            ClowderReply::Err(ClowderRejection::AlreadySpent { index }) => assert_eq!(index, 3),
            other => panic!("expected AlreadySpent, got {other:?}"),
        }
    }

    #[test]
    fn clowder_rejection_variants_roundtrip() {
        let rejections = [
            ClowderRejection::Malformed,
            ClowderRejection::InvalidProof,
            ClowderRejection::InvalidRequest("expiry is more than 24h ahead".into()),
            ClowderRejection::NotFound("reserve 1".into()),
            ClowderRejection::Conflict("proof already spent".into()),
            ClowderRejection::SigningUnavailable,
            ClowderRejection::LedgerBusy,
            ClowderRejection::StorageUnavailable,
            ClowderRejection::Syncing,
            ClowderRejection::Internal("boom".into()),
        ];
        for rejection in rejections {
            assert_eq!(cbor_roundtrip(&rejection), rejection);
        }
    }

    #[test]
    fn only_retry_later_rejections_are_transient() {
        let transient = [
            ClowderRejection::SigningUnavailable,
            ClowderRejection::LedgerBusy,
            ClowderRejection::StorageUnavailable,
            ClowderRejection::Syncing,
        ];
        let verdicts = [
            ClowderRejection::Malformed,
            ClowderRejection::InvalidProof,
            ClowderRejection::InvalidRequest(String::new()),
            ClowderRejection::NotFound(String::new()),
            ClowderRejection::Conflict(String::new()),
            ClowderRejection::Expired,
            ClowderRejection::LeaseExpired,
            ClowderRejection::Internal(String::new()),
        ];
        assert!(transient.iter().all(ClowderRejection::is_transient));
        assert!(!verdicts.iter().any(ClowderRejection::is_transient));
        for rejection in transient {
            assert!(rejection.to_string().ends_with("retry later"));
        }
    }

    /// Ledger entries are hashed and signature-verified over their CBOR bytes,
    /// and historical entries are re-serialized and re-verified. A request
    /// without `network_fee` must keep its legacy byte encoding.
    #[test]
    fn melt_onchain_request_legacy_cbor_compat() {
        #[derive(Serialize, Deserialize)]
        struct LegacyMeltOnchainRequest {
            quote: uuid::Uuid,
            address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
            amount: bitcoin::Amount,
            inputs: Vec<cashu::Proof>,
            fees: Vec<cashu::BlindSignature>,
            commitment: secp::schnorr::Signature,
        }

        let keypair = secp::Keypair::new_global(&mut rand::thread_rng());
        let msg = secp::Message::from_digest([7u8; 32]);
        let commitment = secp::global::SECP256K1.sign_schnorr(&msg, &keypair);
        let quote = uuid::Uuid::from_u128(42);
        let address: bitcoin::Address<bitcoin::address::NetworkUnchecked> =
            "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080"
                .parse()
                .expect("valid address");
        let amount = bitcoin::Amount::from_sat(2000);

        let legacy = LegacyMeltOnchainRequest {
            quote,
            address: address.clone(),
            amount,
            inputs: vec![],
            fees: vec![],
            commitment,
        };
        let current = MeltOnchainRequest {
            quote,
            address,
            amount,
            inputs: vec![],
            fees: vec![],
            commitment,
            network_fee: None,
            credit_stored: vec![],
            credit_held: vec![],
            exchange_proofs: vec![],
        };

        let mut legacy_bytes = Vec::new();
        ciborium::into_writer(&legacy, &mut legacy_bytes).expect("serialize legacy");
        let mut current_bytes = Vec::new();
        ciborium::into_writer(&current, &mut current_bytes).expect("serialize current");
        assert_eq!(
            legacy_bytes, current_bytes,
            "None must re-serialize byte-identical to the legacy encoding"
        );

        let decoded: MeltOnchainRequest =
            ciborium::from_reader(legacy_bytes.as_slice()).expect("decode legacy blob");
        assert_eq!(decoded.network_fee, None);

        let with_fee = MeltOnchainRequest {
            network_fee: Some(bitcoin::Amount::from_sat(250)),
            ..current
        };
        let back = cbor_roundtrip(&with_fee);
        assert_eq!(back.network_fee, Some(bitcoin::Amount::from_sat(250)));
    }

    #[test]
    fn melt_onchain_credit_exchange_fields_roundtrip() {
        let (_, keyset) = crate::core::test_utils::generate_random_ecash_keyset();
        let proofs = crate::core::test_utils::generate_random_ecash_proofs(
            &keyset,
            &[cashu::Amount::from(4u64), cashu::Amount::from(8u64)],
        );
        let keypair = secp::Keypair::new_global(&mut rand::thread_rng());
        let commitment =
            secp::global::SECP256K1.sign_schnorr(&secp::Message::from_digest([7u8; 32]), &keypair);
        let request = MeltOnchainRequest {
            quote: uuid::Uuid::from_u128(42),
            address: "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080"
                .parse()
                .expect("valid address"),
            amount: bitcoin::Amount::from_sat(2000),
            inputs: vec![],
            fees: vec![],
            commitment,
            network_fee: None,
            credit_stored: vec![],
            credit_held: vec![],
            exchange_proofs: proofs.clone(),
        };
        let back = cbor_roundtrip(&request);
        assert_eq!(back.exchange_proofs, proofs);
        assert!(back.credit_stored.is_empty() && back.credit_held.is_empty());
    }

    #[test]
    fn melt_onchain_credit_held_and_burn_held_credit_roundtrip() {
        let (_, keyset) = crate::core::test_utils::generate_random_ecash_keyset();
        let proofs = crate::core::test_utils::generate_random_ecash_proofs(
            &keyset,
            &[cashu::Amount::from(4u64)],
        );
        let stored = vec![cashu::BlindSignature {
            amount: proofs[0].amount,
            keyset_id: proofs[0].keyset_id,
            c: proofs[0].c,
            dleq: None,
        }];
        let held = vec![HeldCredit {
            y: proofs[0].y().expect("y"),
            c: proofs[0].c,
            r: cashu::SecretKey::generate(),
        }];
        let keypair = secp::Keypair::new_global(&mut rand::thread_rng());
        let commitment =
            secp::global::SECP256K1.sign_schnorr(&secp::Message::from_digest([7u8; 32]), &keypair);
        let request = MeltOnchainRequest {
            quote: uuid::Uuid::from_u128(42),
            address: "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080"
                .parse()
                .expect("valid address"),
            amount: bitcoin::Amount::from_sat(2000),
            inputs: vec![],
            fees: vec![],
            commitment,
            network_fee: None,
            credit_stored: stored.clone(),
            credit_held: held.clone(),
            exchange_proofs: vec![],
        };
        let back = cbor_roundtrip(&request);
        assert_eq!(back.credit_stored, stored);
        assert_eq!(back.credit_held, held);

        let burn = BurnHeldCreditRequest {
            proofs: proofs.clone(),
            bill_payment: bitcoin::hashes::Hash::hash(&[9u8]),
        };
        let back = cbor_roundtrip(&burn);
        assert_eq!(back.proofs, proofs);
        assert_eq!(back.bill_payment, burn.bill_payment);
    }

    #[test]
    fn mint_foreign_offline_ecash_request_legacy_cbor_compat() {
        #[derive(Serialize, Deserialize)]
        struct LegacyMintForeignOfflineEcashRequest {
            fingerprints: Vec<wire_keys::ProofFingerprintV1>,
            hashes: Vec<bitcoin::hashes::sha256::Hash>,
            wallet_pk: cashu::PublicKey,
        }

        let keypair = secp::Keypair::new_global(&mut rand::thread_rng());
        let wallet_pk = keypair.public_key();
        let hashes = vec![bitcoin::hashes::Hash::hash(&[1u8])];
        let fingerprints = vec![wire_keys::sample_fingerprint()];

        let legacy = LegacyMintForeignOfflineEcashRequest {
            fingerprints: wire_keys::fingerprints_to_v1(&fingerprints),
            hashes: hashes.clone(),
            wallet_pk: ecash::public_key_secp2cashu(&wallet_pk),
        };
        let current = MintForeignOfflineEcashRequest {
            fingerprints,
            hashes,
            wallet_pk,
            exchange_digest: None,
            wallet_signature: None,
        };

        let mut legacy_bytes = Vec::new();
        ciborium::into_writer(&legacy, &mut legacy_bytes).expect("serialize legacy");
        let mut current_bytes = Vec::new();
        ciborium::into_writer(&current, &mut current_bytes).expect("serialize current");
        assert_eq!(
            legacy_bytes, current_bytes,
            "None must re-serialize byte-identical to the legacy encoding"
        );

        let decoded: MintForeignOfflineEcashRequest =
            ciborium::from_reader(legacy_bytes.as_slice()).expect("decode legacy blob");
        assert_eq!(decoded.exchange_digest, None);
        assert_eq!(decoded.wallet_signature, None);

        let msg = secp::Message::from_digest([5u8; 32]);
        let with_digest = MintForeignOfflineEcashRequest {
            exchange_digest: Some([5u8; 32]),
            wallet_signature: Some(secp::global::SECP256K1.sign_schnorr(&msg, &keypair)),
            ..current
        };
        let back = cbor_roundtrip(&with_digest);
        assert_eq!(back.exchange_digest, Some([5u8; 32]));
        assert_eq!(back.wallet_signature, with_digest.wallet_signature);
    }

    #[test]
    fn offline_spend_request_cbor_roundtrip() {
        let wallet = secp::Keypair::new_global(&mut rand::thread_rng());
        let req = OfflineSpendRequest {
            exchange: wire_exchange::tests_support::sample_broadcast(&wallet),
        };
        let back = cbor_roundtrip(&req);
        assert_eq!(back.exchange.exchange_digest, req.exchange.exchange_digest);
        assert_eq!(back.exchange.wallet_pk, req.exchange.wallet_pk);

        // A Beta that never saw the broadcast can still authenticate the spend.
        back.exchange.verify().expect("spend carries its own proof");

        let mut forged = req.clone();
        forged.exchange.fingerprints = wire_exchange::tests_support::sample_fingerprints(&[8]);
        assert!(
            forged.exchange.verify().is_err(),
            "naming other proofs needs a wallet signature nobody has"
        );
    }

    #[test]
    fn offline_redeem_request_cbor_roundtrip() {
        let wallet = secp::Keypair::new_global(&mut rand::thread_rng());
        let alpha = secp::Keypair::new_global(&mut rand::thread_rng()).public_key();
        let outputs = wire_exchange::tests_support::sample_outputs(&[1, 2]);
        let req = OfflineRedeemRequest {
            redemption: wire_exchange::RedeemOfflineExchangeRequest::new(
                &alpha, [7u8; 32], outputs, &wallet,
            ),
        };
        let back = cbor_roundtrip(&req);
        assert_eq!(
            back.redemption.exchange_digest,
            req.redemption.exchange_digest
        );

        // A Beta reading the entry off the chain can judge the issuance itself.
        // `verify` sums `cashu::BlindedMessage` outputs, so it stays on cashu's amount type
        let amount = cashu::Amount::from(3_u64);
        back.redemption
            .verify(&alpha, &wallet.public_key(), amount)
            .expect("entry carries its own proof");

        let mut forged = req.clone();
        forged.redemption.outputs = wire_exchange::tests_support::sample_outputs(&[1, 2]);
        assert!(
            forged
                .redemption
                .verify(&alpha, &wallet.public_key(), amount)
                .is_err(),
            "naming other outputs needs a wallet signature nobody has"
        );
    }

    #[test]
    fn lease_ack_response_sign_verify() {
        let alpha = secp::Keypair::new_global(&mut rand::thread_rng());
        let beta = secp::Keypair::new_global(&mut rand::thread_rng());
        let msg = lease_ack_message(&alpha.public_key(), &beta.public_key(), 42, 100);
        let signature = secp::global::SECP256K1.sign_schnorr(&msg, &beta);
        let ack = LeaseAckResponse {
            beta_id: beta.public_key(),
            alpha_id: alpha.public_key(),
            tip_seq: 42,
            timestamp: 100,
            signature,
        };
        ack.verify().unwrap();

        let request = LeaseAckRequest {
            alpha_id: alpha.public_key(),
            timestamp: 100,
        };
        assert!(ack.authenticates(&request));

        let ack_for_another_poll = LeaseAckRequest {
            timestamp: 101,
            ..request
        };
        assert!(!ack.authenticates(&ack_for_another_poll));

        let stale = LeaseAckResponse {
            timestamp: 101,
            ..ack
        };
        assert!(stale.verify().is_err());
    }

    /// Every clowder message whose key field became `secp::PublicKey`, against the
    /// shape it replaced. These travel as cbor over nats, so a stored one must still decode.
    mod wire_compat {
        use super::*;
        use crate::{ecash, wire::common::assert_wire_compat};

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        enum WalletEventV1 {
            Swap {
                minted: Vec<cashu::BlindSignature>,
            },
            Mint {
                minted: Vec<cashu::BlindSignature>,
            },
            Melt {
                burned: Vec<cashu::PublicKey>,
                qid: String,
            },
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct ClowderNodeInfoV1 {
            change_address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
            #[serde(default)]
            eiou_address: Option<bitcoin::Address<bitcoin::address::NetworkUnchecked>>,
            multisig_agg_xonly: XOnlyPublicKey,
            node_id: cashu::PublicKey,
            uptime_timestamp: u64,
            version: String,
            network: bitcoin::Network,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct KeysetCreationResponseV1 {
            public_keys: BTreeMap<u64, cashu::PublicKey>,
            id: cashu::Id,
            expiry: u64,
            unit: cashu::CurrencyUnit,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct MeltQuoteOnchainRequestV1 {
            quote_id: uuid::Uuid,
            inputs: crate::wire::attestation::AttestedFingerprintsV1,
            address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
            admin_fees: u64,
            network_fees: bitcoin::Amount,
            expiry: u64,
            wallet_key: cashu::PublicKey,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct MintQuoteOnchainRequestV1 {
            quote_id: uuid::Uuid,
            address: String,
            payment_amount: bitcoin::Amount,
            expiry: u64,
            blinded_messages: Vec<cashu::nuts::BlindedMessage>,
            wallet_key: cashu::PublicKey,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct SwapCommitmentRequestV1 {
            inputs: crate::wire::attestation::AttestedFingerprintsV1,
            outputs: Vec<cashu::BlindedMessage>,
            expiry: u64,
            wallet_key: cashu::PublicKey,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct CheckStateRequestV1 {
            ys: Vec<cashu::PublicKey>,
            ids: Vec<cashu::Id>,
        }

        fn key() -> secp::PublicKey {
            secp::Keypair::new_global(&mut rand::thread_rng()).public_key()
        }

        fn as_cashu(key: &secp::PublicKey) -> cashu::PublicKey {
            ecash::public_key_secp2cashu(key)
        }

        fn address() -> bitcoin::Address<bitcoin::address::NetworkUnchecked> {
            "bcrt1qw508d6qejxtdg4y5r3zarvary0c5xw7kygt080"
                .parse()
                .expect("valid address")
        }

        fn sample_id() -> cashu::Id {
            cashu::Id::from_bytes(&[0, 173, 38, 140, 77, 31, 88, 38]).expect("id")
        }

        fn attested() -> AttestedFingerprints {
            let keypair = secp::Keypair::new_global(&mut rand::thread_rng());
            AttestedFingerprints {
                inputs: vec![wire_keys::sample_fingerprint()],
                attestation: crate::wire::attestation::IssuanceAttestation {
                    beta_id: keypair.public_key(),
                    fp_digest: [1u8; 32],
                    coords_mac: [2u8; 32],
                    signature: secp::global::SECP256K1
                        .sign_schnorr(&secp::Message::from_digest([3u8; 32]), &keypair),
                },
            }
        }

        #[test]
        fn wallet_event_melt_wire_compat() {
            let burned = vec![key(), key()];
            let event = WalletEvent::Melt {
                burned: burned.clone(),
                qid: "quote-1".to_string(),
            };
            let v1 = WalletEventV1::Melt {
                burned: burned.iter().map(as_cashu).collect(),
                qid: "quote-1".to_string(),
            };
            assert_wire_compat(&event, &v1);
        }

        #[test]
        fn clowder_node_info_wire_compat() {
            let node_id = key();
            let multisig_agg_xonly = key().x_only_public_key().0;
            let info = ClowderNodeInfo {
                change_address: address(),
                eiou_address: None,
                multisig_agg_xonly,
                node_id,
                uptime_timestamp: 1_700_000_000,
                version: "1.2.3".to_string(),
                network: bitcoin::Network::Regtest,
            };
            let v1 = ClowderNodeInfoV1 {
                change_address: address(),
                eiou_address: None,
                multisig_agg_xonly,
                node_id: as_cashu(&node_id),
                uptime_timestamp: 1_700_000_000,
                version: "1.2.3".to_string(),
                network: bitcoin::Network::Regtest,
            };
            assert_wire_compat(&info, &v1);
        }

        #[test]
        fn keyset_creation_response_wire_compat() {
            let public_keys: BTreeMap<u64, secp::PublicKey> =
                [1u64, 2, 4, 8].into_iter().map(|a| (a, key())).collect();
            let response = KeysetCreationResponse {
                public_keys: public_keys.clone(),
                id: sample_id(),
                expiry: 99,
                unit: cashu::CurrencyUnit::Sat,
            };
            let v1 = KeysetCreationResponseV1 {
                public_keys: public_keys.iter().map(|(a, k)| (*a, as_cashu(k))).collect(),
                id: sample_id(),
                expiry: 99,
                unit: cashu::CurrencyUnit::Sat,
            };
            assert_wire_compat(&response, &v1);
        }

        #[test]
        fn melt_quote_onchain_request_wire_compat() {
            let wallet_key = key();
            let inputs = attested();
            let quote_id = uuid::Uuid::from_u128(7);
            let request = MeltQuoteOnchainRequest {
                quote_id,
                inputs: inputs.clone(),
                address: address(),
                admin_fees: 10,
                credit_fee: 0,
                network_fees: bitcoin::Amount::from_sat(250),
                expiry: 99,
                wallet_key,
            };
            let v1 = MeltQuoteOnchainRequestV1 {
                quote_id,
                inputs: crate::wire::attestation::attested_fingerprints_to_v1(&inputs),
                address: address(),
                admin_fees: 10,
                network_fees: bitcoin::Amount::from_sat(250),
                expiry: 99,
                wallet_key: as_cashu(&wallet_key),
            };
            assert_wire_compat(&request, &v1);
        }

        #[test]
        fn melt_quote_onchain_request_credit_fee_roundtrip() {
            let request = MeltQuoteOnchainRequest {
                quote_id: uuid::Uuid::from_u128(7),
                inputs: attested(),
                address: address(),
                admin_fees: 10,
                credit_fee: 3,
                network_fees: bitcoin::Amount::from_sat(250),
                expiry: 99,
                wallet_key: key(),
            };
            assert_eq!(cbor_roundtrip(&request).credit_fee, 3);
        }

        #[test]
        fn mint_quote_onchain_request_wire_compat() {
            let wallet_key = key();
            let quote_id = uuid::Uuid::from_u128(8);
            let request = MintQuoteOnchainRequest {
                quote_id,
                address: "an-address".to_string(),
                payment_amount: bitcoin::Amount::from_sat(1000),
                expiry: 99,
                blinded_messages: vec![],
                wallet_key,
            };
            let v1 = MintQuoteOnchainRequestV1 {
                quote_id,
                address: "an-address".to_string(),
                payment_amount: bitcoin::Amount::from_sat(1000),
                expiry: 99,
                blinded_messages: vec![],
                wallet_key: as_cashu(&wallet_key),
            };
            assert_wire_compat(&request, &v1);
        }

        #[test]
        fn swap_commitment_request_wire_compat() {
            let wallet_key = key();
            let inputs = attested();
            let request = SwapCommitmentRequest {
                inputs: inputs.clone(),
                outputs: vec![],
                expiry: 99,
                wallet_key,
            };
            let v1 = SwapCommitmentRequestV1 {
                inputs: crate::wire::attestation::attested_fingerprints_to_v1(&inputs),
                outputs: vec![],
                expiry: 99,
                wallet_key: as_cashu(&wallet_key),
            };
            assert_wire_compat(&request, &v1);
        }

        #[test]
        fn check_state_request_wire_compat() {
            let ys = vec![key(), key(), key()];
            let request = CheckStateRequest {
                ys: ys.clone(),
                ids: vec![sample_id()],
            };
            let v1 = CheckStateRequestV1 {
                ys: ys.iter().map(as_cashu).collect(),
                ids: vec![sample_id()],
            };
            assert_wire_compat(&request, &v1);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeysetRequest {
    pub keyset: ecash::KeySet,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuccessResponse {
    pub success: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastOfflineResponse {
    pub timestamp: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmountResponse {
    pub amount: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintUrlRequest {
    pub mint_url: reqwest::Url,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MintUrlResponse {
    pub mint_url: reqwest::Url,
}

///--------------------------- Generic Onchain information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnchainFeesEstimateRequest {
    /// the target amount to send onchain
    pub target: bitcoin::Amount,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnchainFeesEstimateResponse {
    pub fees: bitcoin::Amount,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnchainTxEstimateRequest {
    /// the target amount to send onchain
    pub amount: bitcoin::Amount,
    /// when set, the recipient output is sized from its script type
    #[serde(default)]
    pub address: Option<bitcoin::Address<bitcoin::address::NetworkUnchecked>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnchainTxEstimateResponse {
    /// estimated tx virtual size in vbytes for sending the requested amount
    pub tx_vsize: u64,
    /// current fee rates per confirmation target
    pub feerates: Vec<crate::wire::melt::FeeRateEstimate>,
}

///--------------------------- Reserve funding
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct AddReserveRequest {
    #[schema(value_type = String)]
    pub reserve_id: uuid::Uuid,
    #[schema(value_type = u64)]
    pub amount: bitcoin::Amount,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct AddReserveResponse {
    #[schema(value_type = String)]
    pub reserve_id: uuid::Uuid,
    #[schema(value_type = String)]
    pub address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
    #[schema(value_type = u64)]
    pub amount: bitcoin::Amount,
    pub status: AddReserveStatus,
}

#[derive(
    Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq, strum::EnumDiscriminants,
)]
#[strum_discriminants(
    derive(strum::Display, strum::EnumString),
    strum(serialize_all = "lowercase")
)]
pub enum AddReserveStatus {
    Pending,
    Completed {
        #[schema(value_type = String)]
        outpoint: bitcoin::OutPoint,
    },
    FundingMismatch,
}

///--------------------------- Onchain transaction history
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type")]
pub enum OnChainOperationType {
    Mint {
        #[schema(value_type = String)]
        quote_id: uuid::Uuid,
    },
    Melt {
        #[schema(value_type = String)]
        quote_id: uuid::Uuid,
    },
    EbillPayment {
        #[schema(value_type = String)]
        bill_id: BillId,
    },
    AddReserve {
        #[schema(value_type = String)]
        reserve_id: uuid::Uuid,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OnChainOperation {
    pub op_type: OnChainOperationType,
    #[schema(value_type = Vec<String>)]
    /// The txids of the onchain transactions that are part of this operation. For example, a mint operation may have multiple txids if the mint was funded by multiple transactions.
    pub txids: Vec<bitcoin::Txid>,
    #[schema(value_type = i64)]
    #[serde(with = "bitcoin::amount::serde::as_sat")]
    /// The amount of the operation in satoshis. For example, for a mint operation, this would be the amount of satoshis that were minted.
    pub amount: bitcoin::SignedAmount,
    /// The timestamp of the operation in Unix seconds. This is the time when the operation was completed onchain.
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OnchainOperationsResponse {
    pub operations: Vec<OnChainOperation>,
}

///--------------------------- per-keyset outstanding eCash balance
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KeysetBalance {
    #[schema(value_type = String)]
    pub keyset_id: ecash::Id,
    pub expiry: u64,
    pub balance: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct KeysetsBalanceResponse {
    pub balances: Vec<KeysetBalance>,
}

///--------------------------- e-iou deposits
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct EiouDepositRequest {
    #[schema(value_type = String)]
    pub request_id: uuid::Uuid,
    /// Whole brc-20 tokens, not sats: the eIOU ticker is deployed with `dec = 0`.
    pub amount: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub struct EiouDepositResponse {
    #[schema(value_type = String)]
    pub request_id: uuid::Uuid,
    #[schema(value_type = String)]
    pub address: bitcoin::Address<bitcoin::address::NetworkUnchecked>,
    /// The declared amount — what gets credited as collateral.
    pub amount: u64,
    pub status: EiouDepositStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
pub enum EiouDepositStatus {
    Pending,
    Completed {
        /// The indexer's tip watermark when the credit was observed.
        block_height: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type")]
pub enum EiouOperationType {
    Deposit {
        #[schema(value_type = String)]
        request_id: uuid::Uuid,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EiouOperation {
    pub op_type: EiouOperationType,
    /// Whole brc-20 tokens, not sats: the eIOU ticker is deployed with `dec = 0`.
    pub amount: u64,
    /// The bitcoin block the credit landed in, as recorded on the ledger entry.
    pub block_height: u64,
    /// Unix seconds, from that block's header.
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EiouOperationsResponse {
    pub operations: Vec<EiouOperation>,
}
