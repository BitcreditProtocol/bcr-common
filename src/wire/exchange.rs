// ----- standard library imports
// ----- extra library imports
use bitcoin::hashes::{Hash, sha256::Hash as Sha256};
use bitcoin::secp256k1::{self as secp, Message, SECP256K1};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
// ----- local imports
use crate::{
    ecash,
    wire::{attestation::fp_digest, borsh as wire_borsh, common::secp_compat, keys as wire_keys},
};

// ----- end imports

/// Domain separation tag for the offline exchange digest.
pub const DOMAIN_TAG_EXCHANGE: &[u8] = b"bcr/exchange/offline/v1";

/// `SHA256(DOMAIN_TAG_EXCHANGE || alpha_id || evidence_digest || fp_digest(fps)
/// || sorted hash locks || wallet_pk)`. Order-independent over fingerprints and
/// hashes; excludes the substitute key (any substitute may complete it) and the
/// frozen tip (`evidence_digest` pins it).
pub fn exchange_digest(
    alpha_id: &secp::PublicKey,
    evidence_digest: &[u8; 32],
    fingerprints: &[wire_keys::ProofFingerprint],
    hashes: &[Sha256],
    wallet_pk: &secp::PublicKey,
) -> [u8; 32] {
    let fps = fp_digest(fingerprints);
    let mut sorted: Vec<[u8; 32]> = hashes.iter().map(|h| h.to_byte_array()).collect();
    sorted.sort_unstable();
    let mut msg =
        Vec::with_capacity(DOMAIN_TAG_EXCHANGE.len() + 33 + 32 + 32 + 32 * sorted.len() + 33);
    msg.extend_from_slice(DOMAIN_TAG_EXCHANGE);
    msg.extend_from_slice(&alpha_id.serialize());
    msg.extend_from_slice(evidence_digest);
    msg.extend_from_slice(&fps);
    for hash in &sorted {
        msg.extend_from_slice(hash);
    }
    msg.extend_from_slice(&wallet_pk.serialize());
    Sha256::hash(&msg).to_byte_array()
}

/// The message both parties sign; the digest is already domain-tagged.
pub fn exchange_message(exchange_digest: &[u8; 32]) -> Message {
    Message::from_digest(*exchange_digest)
}

/// Domain separation tag for the offline exchange redemption digest.
pub const DOMAIN_TAG_REDEEM: &[u8] = b"bcr/exchange/redeem/v1";

/// `SHA256(borsh(outputs))`. Order-preserving, unlike `fp_digest`: the mint returns
/// signatures positionally.
pub fn outputs_digest(outputs: &[ecash::BlindedMessage]) -> [u8; 32] {
    let bytes = borsh::to_vec(outputs).expect("borsh serialization of blinded messages");
    Sha256::hash(&bytes).to_byte_array()
}

/// `SHA256(DOMAIN_TAG_REDEEM || alpha_id || exchange_digest || outputs_digest(outputs))`.
pub fn redemption_digest(
    alpha_id: &secp::PublicKey,
    exchange_digest: &[u8; 32],
    outputs: &[ecash::BlindedMessage],
) -> [u8; 32] {
    let mut msg = Vec::with_capacity(DOMAIN_TAG_REDEEM.len() + 33 + 32 + 32);
    msg.extend_from_slice(DOMAIN_TAG_REDEEM);
    msg.extend_from_slice(&alpha_id.serialize());
    msg.extend_from_slice(exchange_digest);
    msg.extend_from_slice(&outputs_digest(outputs));
    Sha256::hash(&msg).to_byte_array()
}

/// The message the wallet signs; the digest is already domain-tagged.
pub fn redemption_message(redemption_digest: &[u8; 32]) -> Message {
    Message::from_digest(*redemption_digest)
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ExchangeError {
    #[error("schnorr signature verification failed: {0}")]
    Signature(#[from] secp::Error),
    #[error("exchange digest does not match its fields")]
    DigestMismatch,
    #[error("redemption outputs do not total the amount claimable")]
    AmountMismatch,
}

///--------------------------- Online ExchangeRequest
#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct OnlineExchangeRequest {
    pub proofs: Vec<cashu::Proof>,
    #[schema(value_type = Vec<String>)]
    pub exchange_path: Vec<secp::PublicKey>,
}

///--------------------------- Online ExchangeResponse
#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct OnlineExchangeResponse {
    pub proofs: Vec<cashu::Proof>,
}

///--------------------------- Offline ExchangeRequest (Wallet -> Substitute)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct OfflineExchangeRequest {
    pub fingerprints: Vec<wire_keys::ProofFingerprint>,
    pub hashes: Vec<bitcoin::hashes::sha256::Hash>,
    #[serde(with = "secp_compat")]
    pub wallet_pk: secp::PublicKey,
    /// Over the exchange digest; only wallet-signed reports can spend its proofs.
    pub wallet_signature: secp::schnorr::Signature,
}

///--------------------------- Exchange Broadcast (Substitute -> Alpha's Betas)
/// Fire-and-forget. Grants nothing, but gates reopening: a Beta withholds its
/// lease ack until every exchange it received is spent on Alpha's chain. Each
/// Beta enforces only what it saw, so no quorum is needed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExchangeBroadcast {
    pub alpha_id: secp::PublicKey,
    pub evidence_digest: [u8; 32],
    pub exchange_digest: [u8; 32],
    pub fingerprints: Vec<wire_keys::ProofFingerprint>,
    pub hashes: Vec<Sha256>,
    #[serde(with = "secp_compat")]
    pub wallet_pk: secp::PublicKey,
    pub wallet_signature: secp::schnorr::Signature,
}

impl ExchangeBroadcast {
    /// Self-contained: the broadcast carries everything its digest commits to.
    pub fn verify(&self) -> Result<(), ExchangeError> {
        let expected = exchange_digest(
            &self.alpha_id,
            &self.evidence_digest,
            &self.fingerprints,
            &self.hashes,
            &self.wallet_pk,
        );
        if expected != self.exchange_digest {
            return Err(ExchangeError::DigestMismatch);
        }
        SECP256K1.verify_schnorr(
            &self.wallet_signature,
            &exchange_message(&self.exchange_digest),
            &self.wallet_pk.x_only_public_key().0,
        )?;
        Ok(())
    }
}

///--------------------------- Exchange Entry (Substitute -> Alpha at close)
/// One exchange, signed by both wallet and substitute. Alpha admits a spend
/// only from a wallet-signed exchange, so no unsigned report can burn anyone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExchangeEntry {
    pub fingerprints: Vec<wire_keys::ProofFingerprint>,
    pub hashes: Vec<Sha256>,
    #[serde(with = "secp_compat")]
    pub wallet_pk: secp::PublicKey,
    /// Over the exchange digest.
    pub wallet_signature: secp::schnorr::Signature,
    /// Over the exchange digest.
    pub substitute_signature: secp::schnorr::Signature,
}

impl ExchangeEntry {
    /// The digest this entry's signatures commit to, under the given outage.
    pub fn exchange_digest(
        &self,
        alpha_id: &secp::PublicKey,
        evidence_digest: &[u8; 32],
    ) -> [u8; 32] {
        exchange_digest(
            alpha_id,
            evidence_digest,
            &self.fingerprints,
            &self.hashes,
            &self.wallet_pk,
        )
    }

    /// The wallet's half of this entry, as the broadcast an Alpha puts on
    /// its chain at close.
    pub fn into_broadcast(
        self,
        alpha_id: secp::PublicKey,
        evidence_digest: [u8; 32],
    ) -> ExchangeBroadcast {
        let exchange_digest = self.exchange_digest(&alpha_id, &evidence_digest);
        ExchangeBroadcast {
            alpha_id,
            evidence_digest,
            exchange_digest,
            fingerprints: self.fingerprints,
            hashes: self.hashes,
            wallet_pk: self.wallet_pk,
            wallet_signature: self.wallet_signature,
        }
    }

    /// Verifies both signatures against the digest recomputed from the entry's
    /// own fields, so no field can be swapped after signing.
    pub fn verify(
        &self,
        alpha_id: &secp::PublicKey,
        evidence_digest: &[u8; 32],
        substitute_id: &secp::PublicKey,
    ) -> Result<[u8; 32], ExchangeError> {
        let digest = self.exchange_digest(alpha_id, evidence_digest);
        let msg = exchange_message(&digest);
        SECP256K1.verify_schnorr(
            &self.wallet_signature,
            &msg,
            &self.wallet_pk.x_only_public_key().0,
        )?;
        SECP256K1.verify_schnorr(
            &self.substitute_signature,
            &msg,
            &substitute_id.x_only_public_key().0,
        )?;
        Ok(digest)
    }
}

///--------------------------- Record Offline Exchange (Substitute mint -> its node)
/// The digests the mint issues under, returned once the node has verified and
/// broadcast the exchange.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecordOfflineExchangeResponse {
    pub evidence_digest: [u8; 32],
    pub exchange_digest: [u8; 32],
}

///--------------------------- Redeem Offline Exchange (Wallet -> Alpha)
/// Claims an exchange the alpha spent at close but never issued against. The authority
/// is the key the spend entry recorded, so the request names none of its own.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedeemOfflineExchangeRequest {
    pub exchange_digest: [u8; 32],
    pub outputs: Vec<ecash::BlindedMessage>,
    /// Over the redemption digest.
    pub wallet_signature: secp::schnorr::Signature,
}

impl RedeemOfflineExchangeRequest {
    pub fn new(
        alpha_id: &secp::PublicKey,
        exchange_digest: [u8; 32],
        outputs: Vec<ecash::BlindedMessage>,
        wallet_kp: &secp::Keypair,
    ) -> Self {
        let digest = redemption_digest(alpha_id, &exchange_digest, &outputs);
        Self {
            exchange_digest,
            outputs,
            wallet_signature: SECP256K1.sign_schnorr(&redemption_message(&digest), wallet_kp),
        }
    }

    /// Takes `amount` so no caller can authorise a redemption without checking value.
    pub fn verify(
        &self,
        alpha_id: &secp::PublicKey,
        wallet_pk: &secp::PublicKey,
        amount: u64,
    ) -> Result<(), ExchangeError> {
        // Checked: the outputs are attacker-chosen, and a plain sum would wrap in
        // release and let a set totalling `amount` mod 2^64 claim the exchange.
        let total = self
            .outputs
            .iter()
            .try_fold(0u64, |acc, output| acc.checked_add(output.amount))
            .ok_or(ExchangeError::AmountMismatch)?;
        if total != amount {
            return Err(ExchangeError::AmountMismatch);
        }
        let digest = redemption_digest(alpha_id, &self.exchange_digest, &self.outputs);
        SECP256K1.verify_schnorr(
            &self.wallet_signature,
            &redemption_message(&digest),
            &wallet_pk.x_only_public_key().0,
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RedeemOfflineExchangeResponse {
    pub signatures: Vec<cashu::BlindSignature>,
}

///--------------------------- Offline ExchangePayload
#[derive(Debug, Clone, borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct OfflineExchangePayload {
    #[borsh(
        serialize_with = "wire_borsh::serialize_vecof_cdkproof",
        deserialize_with = "wire_borsh::deserialize_vecof_cdkproof"
    )]
    pub proofs: Vec<cashu::Proof>,
}

///--------------------------- Offline ExchangeResponse
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OfflineExchangeResponse {
    pub content: String, // b64 borsh-serialized OfflineExchangePayload
    #[schema(value_type = String)]
    pub signature: secp::schnorr::Signature,
}

///--------------------------- HtlcSwapAttemptRequest
#[derive(Debug, Serialize, Deserialize, Clone, ToSchema)]
pub struct HtlcSwapAttemptRequest {
    pub preimage: String,
}

///--------------------------- RequestToMintFromForeignECash
#[derive(Debug, borsh::BorshSerialize, borsh::BorshDeserialize, ToSchema)]
pub struct RequestToMintFromForeignECashPayload {
    pub foreign_amount_sat: u64,
    pub nonce: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RequestToMintFromForeignECash {
    pub payload: String, // b64 borsh payload
    #[schema(value_type = String)]
    pub signature: secp::schnorr::Signature,
}

/// Shared with the other wire modules that embed an exchange.
#[cfg(test)]
pub mod tests_support {
    use super::*;
    use crate::core_tests;

    pub fn sample_fingerprints(amounts: &[u64]) -> Vec<wire_keys::ProofFingerprint> {
        let (_, keyset) = core_tests::generate_random_ecash_keyset();
        let amounts: Vec<cashu::Amount> = amounts.iter().map(|a| cashu::Amount::from(*a)).collect();
        core_tests::generate_random_ecash_proofs(&keyset, &amounts)
            .into_iter()
            .map(|p| wire_keys::ProofFingerprint::try_from(p).expect("fp"))
            .collect()
    }

    pub fn sample_hashes(n: u8) -> Vec<Sha256> {
        (0..n).map(|i| Sha256::hash(&[i])).collect()
    }

    pub fn wallet() -> secp::Keypair {
        secp::Keypair::new_global(&mut rand::thread_rng())
    }

    pub fn sample_outputs(amounts: &[u64]) -> Vec<ecash::BlindedMessage> {
        let (_, keyset) = core_tests::generate_random_ecash_keyset();
        let amounts: Vec<cashu::Amount> = amounts.iter().map(|a| cashu::Amount::from(*a)).collect();
        ecash::test_utils::generate_random_blindedmessages(keyset.id.into(), &amounts)
            .into_iter()
            .map(|(msg, _, _)| msg)
            .collect()
    }

    pub fn sample_broadcast(wallet_kp: &secp::Keypair) -> ExchangeBroadcast {
        let alpha_id = wallet().public_key();
        let evidence_digest = [3u8; 32];
        let fingerprints = sample_fingerprints(&[8]);
        let hashes = sample_hashes(1);
        let wallet_pk = wallet_kp.public_key();
        let digest = exchange_digest(
            &alpha_id,
            &evidence_digest,
            &fingerprints,
            &hashes,
            &wallet_pk,
        );
        ExchangeBroadcast {
            alpha_id,
            evidence_digest,
            exchange_digest: digest,
            fingerprints,
            hashes,
            wallet_pk,
            wallet_signature: SECP256K1.sign_schnorr(&exchange_message(&digest), wallet_kp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;

    #[test]
    fn exchange_digest_is_order_independent() {
        let alpha = wallet().public_key();
        let evidence = [3u8; 32];
        let mut fps = sample_fingerprints(&[1, 2, 4]);
        let mut hashes = sample_hashes(3);
        let wpk = wallet().public_key();
        let original = exchange_digest(&alpha, &evidence, &fps, &hashes, &wpk);
        fps.reverse();
        hashes.swap(0, 2);
        assert_eq!(
            exchange_digest(&alpha, &evidence, &fps, &hashes, &wpk),
            original
        );
    }

    #[test]
    fn exchange_digest_binds_every_field() {
        let alpha = wallet().public_key();
        let evidence = [3u8; 32];
        let fps = sample_fingerprints(&[1, 2]);
        let hashes = sample_hashes(2);
        let wpk = wallet().public_key();
        let original = exchange_digest(&alpha, &evidence, &fps, &hashes, &wpk);

        assert_ne!(
            exchange_digest(&wallet().public_key(), &evidence, &fps, &hashes, &wpk),
            original
        );
        assert_ne!(
            exchange_digest(&alpha, &[4u8; 32], &fps, &hashes, &wpk),
            original
        );
        assert_ne!(
            exchange_digest(
                &alpha,
                &evidence,
                &sample_fingerprints(&[1, 2]),
                &hashes,
                &wpk
            ),
            original
        );
        assert_ne!(
            exchange_digest(&alpha, &evidence, &fps, &sample_hashes(3), &wpk),
            original
        );
        assert_ne!(
            exchange_digest(&alpha, &evidence, &fps, &hashes, &wallet().public_key()),
            original
        );
    }

    #[test]
    fn exchange_digest_is_dleq_independent() {
        let alpha = wallet().public_key();
        let evidence = [3u8; 32];
        let fps = sample_fingerprints(&[1]);
        let hashes = sample_hashes(1);
        let wpk = wallet().public_key();
        let original = exchange_digest(&alpha, &evidence, &fps, &hashes, &wpk);
        let mut stripped = fps.clone();
        stripped[0].dleq = None;
        assert_eq!(
            exchange_digest(&alpha, &evidence, &stripped, &hashes, &wpk),
            original
        );
    }

    #[test]
    fn broadcast_is_self_verifying() {
        let wallet_kp = wallet();
        let broadcast = sample_broadcast(&wallet_kp);
        broadcast.verify().expect("authentic broadcast verifies");

        // A substitute cannot swap in another redemption key ...
        let mut swapped = broadcast.clone();
        swapped.wallet_pk = wallet().public_key();
        assert!(swapped.verify().is_err());

        // ... nor name proofs the wallet never signed for.
        let mut foreign = broadcast.clone();
        foreign.fingerprints = sample_fingerprints(&[8]);
        assert_eq!(foreign.verify(), Err(ExchangeError::DigestMismatch));

        // A forged digest fails before any signature is consulted.
        let mut forged = broadcast.clone();
        forged.exchange_digest = [9u8; 32];
        assert_eq!(forged.verify(), Err(ExchangeError::DigestMismatch));
    }

    #[test]
    fn entry_requires_both_signatures() {
        let wallet_kp = wallet();
        let substitute = wallet();
        let alpha_id = wallet().public_key();
        let evidence = [3u8; 32];
        let fingerprints = sample_fingerprints(&[8]);
        let hashes = sample_hashes(1);
        let wallet_pk = wallet_kp.public_key();
        let digest = exchange_digest(&alpha_id, &evidence, &fingerprints, &hashes, &wallet_pk);
        let msg = exchange_message(&digest);
        let entry = ExchangeEntry {
            fingerprints,
            hashes,
            wallet_pk,
            wallet_signature: SECP256K1.sign_schnorr(&msg, &wallet_kp),
            substitute_signature: SECP256K1.sign_schnorr(&msg, &substitute),
        };
        let verified = entry
            .verify(&alpha_id, &evidence, &substitute.public_key())
            .expect("dual-signed entry verifies");
        assert_eq!(verified, digest);

        // The wrong substitute cannot claim the entry as its own.
        assert!(
            entry
                .verify(&alpha_id, &evidence, &wallet().public_key())
                .is_err()
        );

        // A replay under another outage yields a different digest; nothing verifies.
        assert!(
            entry
                .verify(&alpha_id, &[7u8; 32], &substitute.public_key())
                .is_err()
        );

        // Marking foreign proofs spent needs a wallet signature it never gave.
        let mut foreign = entry.clone();
        foreign.fingerprints = sample_fingerprints(&[8]);
        assert!(
            foreign
                .verify(&alpha_id, &evidence, &substitute.public_key())
                .is_err()
        );
    }

    // A broadcast built from an entry carries the same digest and still verifies.
    #[test]
    fn entry_and_broadcast_agree_on_one_claim() {
        let wallet_kp = wallet();
        let substitute = wallet();
        let alpha_id = wallet().public_key();
        let evidence = [3u8; 32];
        let fingerprints = sample_fingerprints(&[8]);
        let hashes = sample_hashes(1);
        let wallet_pk = wallet_kp.public_key();
        let digest = exchange_digest(&alpha_id, &evidence, &fingerprints, &hashes, &wallet_pk);
        let msg = exchange_message(&digest);
        let entry = ExchangeEntry {
            fingerprints,
            hashes,
            wallet_pk,
            wallet_signature: SECP256K1.sign_schnorr(&msg, &wallet_kp),
            substitute_signature: SECP256K1.sign_schnorr(&msg, &substitute),
        };

        let broadcast = entry.into_broadcast(alpha_id, evidence);
        assert_eq!(broadcast.exchange_digest, digest);
        broadcast
            .verify()
            .expect("an entry's wallet half stands on its own");
    }

    #[test]
    fn offline_exchange_request_json_roundtrip() {
        let wallet_kp = wallet();
        let broadcast = sample_broadcast(&wallet_kp);
        let request = OfflineExchangeRequest {
            fingerprints: broadcast.fingerprints.clone(),
            hashes: broadcast.hashes.clone(),
            wallet_pk: broadcast.wallet_pk,
            wallet_signature: broadcast.wallet_signature,
        };
        let json = serde_json::to_string(&request).expect("serialize");
        let back: OfflineExchangeRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.wallet_signature, request.wallet_signature);
        assert_eq!(back.fingerprints.len(), request.fingerprints.len());
    }

    #[test]
    fn broadcast_and_entry_cbor_roundtrip() {
        let wallet_kp = wallet();
        let broadcast = sample_broadcast(&wallet_kp);
        let mut bytes = Vec::new();
        ciborium::into_writer(&broadcast, &mut bytes).expect("serialize");
        let back: ExchangeBroadcast = ciborium::from_reader(bytes.as_slice()).expect("deserialize");
        back.verify()
            .expect("round-tripped broadcast still verifies");
        assert_eq!(back.exchange_digest, broadcast.exchange_digest);
    }

    #[test]
    fn redemption_digest_binds_every_field() {
        let alpha = wallet().public_key();
        let exchange = [7u8; 32];
        let outputs = sample_outputs(&[1, 2]);
        let original = redemption_digest(&alpha, &exchange, &outputs);

        assert_ne!(
            redemption_digest(&wallet().public_key(), &exchange, &outputs),
            original
        );
        assert_ne!(redemption_digest(&alpha, &[8u8; 32], &outputs), original);
        assert_ne!(
            redemption_digest(&alpha, &exchange, &sample_outputs(&[1, 2])),
            original
        );

        // Same blinded secrets, different amount: the digest still has to move.
        let mut inflated = outputs.clone();
        inflated[0].amount = 64_u64;
        assert_ne!(redemption_digest(&alpha, &exchange, &inflated), original);

        let mut rekeyed = outputs.clone();
        rekeyed[0].keyset_id = sample_outputs(&[1])[0].keyset_id;
        assert_ne!(redemption_digest(&alpha, &exchange, &rekeyed), original);
    }

    #[test]
    fn redemption_digest_is_order_sensitive() {
        let alpha = wallet().public_key();
        let exchange = [7u8; 32];
        let mut outputs = sample_outputs(&[1, 2]);
        let original = redemption_digest(&alpha, &exchange, &outputs);
        outputs.swap(0, 1);
        assert_ne!(redemption_digest(&alpha, &exchange, &outputs), original);
    }

    #[test]
    fn redemption_request_verifies_against_the_recorded_key() {
        let alpha = wallet().public_key();
        let wallet_kp = wallet();
        let wallet_pk = wallet_kp.public_key();
        let amount = 3_u64;
        let req = RedeemOfflineExchangeRequest::new(
            &alpha,
            [7u8; 32],
            sample_outputs(&[1, 2]),
            &wallet_kp,
        );

        req.verify(&alpha, &wallet_pk, amount).expect("own claim");

        // Another wallet cannot claim a spend entry recorded for this one.
        let other = wallet().public_key();
        assert!(matches!(
            req.verify(&alpha, &other, amount),
            Err(ExchangeError::Signature(_))
        ));
        // Nor replayed at another alpha, or against another exchange of this one.
        assert!(
            req.verify(&wallet().public_key(), &wallet_pk, amount)
                .is_err()
        );
        let mut moved = req.clone();
        moved.exchange_digest = [9u8; 32];
        assert!(moved.verify(&alpha, &wallet_pk, amount).is_err());
    }

    #[test]
    fn redemption_totalling_more_than_claimable_is_refused() {
        let alpha = wallet().public_key();
        let wallet_kp = wallet();
        let wallet_pk = wallet_kp.public_key();
        let req = RedeemOfflineExchangeRequest::new(
            &alpha,
            [7u8; 32],
            sample_outputs(&[1, 2]),
            &wallet_kp,
        );

        // Correctly signed for its own outputs, but the entry owes less than they ask.
        assert!(matches!(
            req.verify(&alpha, &wallet_pk, 2_u64),
            Err(ExchangeError::AmountMismatch)
        ));
        // Overflowing outputs report a mismatch rather than panicking the mint.
        let mut overflowing = req.clone();
        overflowing.outputs[0].amount = u64::MAX;
        overflowing.outputs[1].amount = u64::MAX;
        assert!(matches!(
            overflowing.verify(&alpha, &wallet_pk, 3_u64),
            Err(ExchangeError::AmountMismatch)
        ));
        // u64::MAX + 4 is 3 once it wraps, so an unchecked sum would let these two
        // outputs claim an exchange owing 3. Only a release build wraps, which is why
        // the pair above cannot stand in for this one: it merely panics in debug.
        let mut wrapping = req.clone();
        wrapping.outputs[0].amount = u64::MAX;
        wrapping.outputs[1].amount = 4;
        assert!(matches!(
            wrapping.verify(&alpha, &wallet_pk, 3_u64),
            Err(ExchangeError::AmountMismatch)
        ));
    }

    #[test]
    fn redemption_request_json_roundtrip() {
        let alpha = wallet().public_key();
        let wallet_kp = wallet();
        let req = RedeemOfflineExchangeRequest::new(
            &alpha,
            [7u8; 32],
            sample_outputs(&[1, 2]),
            &wallet_kp,
        );
        let back: RedeemOfflineExchangeRequest =
            serde_json::from_str(&serde_json::to_string(&req).expect("ser")).expect("de");
        assert_eq!(back.exchange_digest, req.exchange_digest);
        assert_eq!(back.wallet_signature, req.wallet_signature);
        back.verify(&alpha, &wallet_kp.public_key(), 3_u64)
            .expect("survives the wire");
    }

    /// The three exchange messages as they were laid out before `wallet_pk` became
    /// `secp::PublicKey`. They reach Alpha's betas as cbor, and a spend entry
    /// already on a chain must keep decoding.
    mod wire_compat {
        use super::*;
        use crate::{ecash, wire::common::assert_wire_compat};
        use bitcoin::hex::DisplayHex;
        use serde::{Deserialize, Serialize};

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct OfflineExchangeRequestV1 {
            fingerprints: Vec<wire_keys::ProofFingerprintV1>,
            hashes: Vec<bitcoin::hashes::sha256::Hash>,
            wallet_pk: cashu::PublicKey,
            wallet_signature: secp::schnorr::Signature,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct ExchangeBroadcastV1 {
            alpha_id: secp::PublicKey,
            evidence_digest: [u8; 32],
            exchange_digest: [u8; 32],
            fingerprints: Vec<wire_keys::ProofFingerprintV1>,
            hashes: Vec<Sha256>,
            wallet_pk: cashu::PublicKey,
            wallet_signature: secp::schnorr::Signature,
        }

        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct ExchangeEntryV1 {
            fingerprints: Vec<wire_keys::ProofFingerprintV1>,
            hashes: Vec<Sha256>,
            wallet_pk: cashu::PublicKey,
            wallet_signature: secp::schnorr::Signature,
            substitute_signature: secp::schnorr::Signature,
        }

        #[test]
        fn offline_exchange_request_wire_compat() {
            let wallet_kp = wallet();
            let request = OfflineExchangeRequest {
                fingerprints: sample_fingerprints(&[8]),
                hashes: sample_hashes(1),
                wallet_pk: wallet_kp.public_key(),
                wallet_signature: SECP256K1.sign_schnorr(&exchange_message(&[7u8; 32]), &wallet_kp),
            };
            let v1 = OfflineExchangeRequestV1 {
                fingerprints: wire_keys::fingerprints_to_v1(&request.fingerprints),
                hashes: request.hashes.clone(),
                wallet_pk: ecash::public_key_secp2cashu(&request.wallet_pk),
                wallet_signature: request.wallet_signature,
            };
            assert_wire_compat(&request, &v1);
        }

        #[test]
        fn exchange_broadcast_wire_compat() {
            let broadcast = sample_broadcast(&wallet());
            let v1 = ExchangeBroadcastV1 {
                alpha_id: broadcast.alpha_id,
                evidence_digest: broadcast.evidence_digest,
                exchange_digest: broadcast.exchange_digest,
                fingerprints: wire_keys::fingerprints_to_v1(&broadcast.fingerprints),
                hashes: broadcast.hashes.clone(),
                wallet_pk: ecash::public_key_secp2cashu(&broadcast.wallet_pk),
                wallet_signature: broadcast.wallet_signature,
            };
            assert_wire_compat(&broadcast, &v1);
        }

        #[test]
        fn exchange_entry_wire_compat() {
            let wallet_kp = wallet();
            let signature = SECP256K1.sign_schnorr(&exchange_message(&[9u8; 32]), &wallet_kp);
            let entry = ExchangeEntry {
                fingerprints: sample_fingerprints(&[2, 4]),
                hashes: sample_hashes(2),
                wallet_pk: wallet_kp.public_key(),
                wallet_signature: signature,
                substitute_signature: signature,
            };
            let v1 = ExchangeEntryV1 {
                fingerprints: wire_keys::fingerprints_to_v1(&entry.fingerprints),
                hashes: entry.hashes.clone(),
                wallet_pk: ecash::public_key_secp2cashu(&entry.wallet_pk),
                wallet_signature: entry.wallet_signature,
                substitute_signature: entry.substitute_signature,
            };
            assert_wire_compat(&entry, &v1);
        }

        /// Fixed inputs, so the digests below are reproducible. Random keysets
        /// would make a frozen vector impossible.
        fn frozen_key(n: u8) -> secp::PublicKey {
            secp::SecretKey::from_slice(&[n; 32])
                .expect("valid secret key")
                .public_key(SECP256K1)
        }

        fn frozen_keyset_id() -> ecash::Id {
            ecash::Id::from_bytes(&[0, 173, 38, 140, 77, 31, 88, 38]).expect("keyset id")
        }

        /// Given in an order that is neither sorted by `y` nor by `c`, and with the
        /// two keys swapped between the fields, so that `fp_digest`'s sort by `y` is
        /// the only one that reproduces the vector.
        fn frozen_fingerprints() -> Vec<wire_keys::ProofFingerprint> {
            vec![
                wire_keys::ProofFingerprint {
                    keyset_id: frozen_keyset_id(),
                    amount: 8,
                    y: frozen_key(6),
                    c: frozen_key(15),
                    dleq: None,
                },
                wire_keys::ProofFingerprint {
                    keyset_id: frozen_keyset_id(),
                    amount: 2,
                    y: frozen_key(15),
                    c: frozen_key(6),
                    dleq: None,
                },
            ]
        }

        fn frozen_hashes() -> Vec<Sha256> {
            vec![Sha256::hash(&[0u8]), Sha256::hash(&[1u8])]
        }

        /// [`exchange_digest`] as it was written before the key type changed:
        /// `cashu::PublicKey::to_bytes()` for the keys, and an [`fp_digest`] over
        /// [`wire_keys::ProofFingerprintV1`]. Spelled out rather than called so a
        /// change to the production layout cannot reach both sides at once.
        fn pre_migration_exchange_digest(
            alpha_id: &cashu::PublicKey,
            evidence_digest: &[u8; 32],
            fingerprints: &[wire_keys::ProofFingerprintV1],
            hashes: &[Sha256],
            wallet_pk: &cashu::PublicKey,
        ) -> [u8; 32] {
            let mut canonical = fingerprints.to_vec();
            canonical.iter_mut().for_each(|fp| fp.dleq = None);
            canonical.sort_unstable_by_key(|fp| fp.y);
            let fps = Sha256::hash(&borsh::to_vec(&canonical).expect("borsh fingerprints"))
                .to_byte_array();
            let mut sorted: Vec<[u8; 32]> = hashes.iter().map(|h| h.to_byte_array()).collect();
            sorted.sort_unstable();

            let mut msg = Vec::new();
            msg.extend_from_slice(DOMAIN_TAG_EXCHANGE);
            msg.extend_from_slice(&alpha_id.to_bytes());
            msg.extend_from_slice(evidence_digest);
            msg.extend_from_slice(&fps);
            for hash in &sorted {
                msg.extend_from_slice(hash);
            }
            msg.extend_from_slice(&wallet_pk.to_bytes());
            Sha256::hash(&msg).to_byte_array()
        }

        /// The digest is what signatures already in the wild commit to, so it has to
        /// survive the key swap byte for byte. `cashu::PublicKey::to_bytes()` and
        /// `secp::PublicKey::serialize()` are both the 33-byte compressed form, and
        /// `fp_digest` sorts by `y` and borsh-encodes it through `Display`, which is
        /// the same hex either way -- `cashu::PublicKey` derives `Ord` and `Display`
        /// straight through to the `secp::PublicKey` it wraps.
        ///
        /// Rebuilding the digest the old way proves that today; pinning the result
        /// keeps any later change to the layout from quietly invalidating those
        /// signatures. A failure here means every signature ever issued is void, not
        /// that the constant needs updating.
        ///
        /// The vector is not self-reported: it was produced by checking out d2787ed
        /// -- the last commit before `ProofFingerprint`'s keys changed in 990a134 and
        /// `wallet_pk` in d32f439 -- and running `exchange_digest` there on these same
        /// inputs.
        #[test]
        fn exchange_digest_matches_the_pre_migration_construction() {
            let alpha_id = frozen_key(1);
            let wallet_pk = frozen_key(2);
            let evidence_digest = [3u8; 32];
            let fingerprints = frozen_fingerprints();
            let hashes = frozen_hashes();

            let digest = exchange_digest(
                &alpha_id,
                &evidence_digest,
                &fingerprints,
                &hashes,
                &wallet_pk,
            );

            assert_eq!(
                digest,
                pre_migration_exchange_digest(
                    &ecash::public_key_secp2cashu(&alpha_id),
                    &evidence_digest,
                    &wire_keys::fingerprints_to_v1(&fingerprints),
                    &hashes,
                    &ecash::public_key_secp2cashu(&wallet_pk),
                ),
            );

            assert_eq!(
                digest.as_hex().to_string(),
                "a88d1c72e5b2ddfcf427302d6fd137b3908ec62cac3ce1101fa238a6fe5d4677",
            );
        }

        fn frozen_blinded_secret(n: u8) -> cashu::PublicKey {
            cashu::PublicKey::from_slice(&frozen_key(n).serialize()).expect("blinded secret")
        }

        fn frozen_signature(n: u8) -> secp::schnorr::Signature {
            secp::schnorr::Signature::from_slice(&[n; 64]).expect("signature")
        }

        fn frozen_output(
            amount: u64,
            n: u8,
            witness: Option<ecash::Witness>,
        ) -> ecash::BlindedMessage {
            ecash::BlindedMessage {
                amount,
                keyset_id: frozen_keyset_id(),
                blinded_secret: frozen_blinded_secret(n),
                witness,
            }
        }

        /// Outputs with no witness at all, which is every redemption this crate can
        /// build: each blinded-message factory sets `witness: None`.
        fn frozen_outputs() -> Vec<ecash::BlindedMessage> {
            vec![frozen_output(8, 1, None), frozen_output(2, 2, None)]
        }

        /// `outputs_digest` moved from `wire_borsh::serialize_vecof_blindedmessage` over
        /// `cashu::BlindedMessage` to the derived borsh of `ecash::BlindedMessage`, and a
        /// wallet's redemption signature commits to those bytes. The vectors below were
        /// produced by running `outputs_digest` on master (144201e) over the equivalent
        /// `cashu::BlindedMessage` values, so an equality here is a cross-version claim,
        /// not the current code agreeing with itself.
        ///
        /// Everything but the HTLC witness survives: field order, the `u64` amount,
        /// `ecash::Id::to_bytes()` against `cashu::Id::to_bytes()`, and
        /// `serialize_pubkey_bytes` against the legacy `[u8; 33]`.
        #[test]
        fn outputs_digest_matches_the_pre_migration_encoding() {
            let preimage = String::from("0f1e2d3c");

            assert_eq!(
                outputs_digest(&frozen_outputs()).as_hex().to_string(),
                "2c921519413aacac42583d79d88b02b95d84bb05b3b7cfd051a50293222ee583",
                "witness-less outputs must encode exactly as they did before",
            );

            let htlc_signed = vec![frozen_output(
                8,
                1,
                Some(ecash::Witness::HTLC(ecash::HTLCWitness {
                    preimage: preimage.clone(),
                    signatures: vec![frozen_signature(9)],
                })),
            )];
            assert_eq!(
                outputs_digest(&htlc_signed).as_hex().to_string(),
                "7598ee2e09f211789ef269f3b95aacc50d9bfdbe8360480d2f29b2006a3aaa82",
            );

            let p2pk_signed = vec![frozen_output(
                8,
                1,
                Some(ecash::Witness::P2PK(ecash::P2PKWitness {
                    signatures: vec![frozen_signature(9)],
                })),
            )];
            assert_eq!(
                outputs_digest(&p2pk_signed).as_hex().to_string(),
                "21770abb32105494a0bb0d8f2df60284c0ad11c7115394631d430e9e59670217",
            );

            let p2pk_empty = vec![frozen_output(
                8,
                1,
                Some(ecash::Witness::P2PK(ecash::P2PKWitness {
                    signatures: vec![],
                })),
            )];
            assert_eq!(
                outputs_digest(&p2pk_empty).as_hex().to_string(),
                "44474f4ab5bb7af3ada55ca2a87aae7b2c12ff2004dc7953e2d7f3a787200868",
            );
        }

        /// The one case the migration does not preserve. `ecash::HTLCWitness.signatures`
        /// is a flat `Vec`, so cashu's `None` and `Some([])` both arrive as `vec![]` and
        /// borsh back out as `None`. Legacy `Some([])` wrote five bytes, legacy `None`
        /// wrote one, and only the latter is reproducible now.
        ///
        /// A v1 redemption whose outputs carried an HTLC witness with an explicit empty
        /// signature array therefore will not verify. Nothing in this crate can build
        /// such an output -- every blinded-message factory sets `witness: None` -- so this
        /// is pinned as a known divergence rather than fixed. Fixing it means restoring
        /// `Option<Vec<Signature>>` on `ecash::HTLCWitness`, since the type as written
        /// cannot hold the distinction at all.
        #[test]
        fn empty_htlc_signatures_do_not_survive_the_migration() {
            let empty = vec![frozen_output(
                8,
                1,
                Some(ecash::Witness::HTLC(ecash::HTLCWitness {
                    preimage: String::from("0f1e2d3c"),
                    signatures: vec![],
                })),
            )];
            let digest = outputs_digest(&empty).as_hex().to_string();

            // master's `Some([])`: lost.
            assert_ne!(
                digest, "c1a9d2e318dc0b6555d20513a5c4b6db01c17bf7343d2ca9ebab531230144c47",
                "if this now matches, the Option was restored and the test above should assert it",
            );
            // master's `None`: what an empty vec collapses to.
            assert_eq!(
                digest,
                "7bba40207eafc6fca8c3e2b03dbc9c9b6c9f056dc724fee988e9c88ad55c06b5",
            );
        }

        /// `alpha_id` was already a `secp::PublicKey` before the migration, so only
        /// `fp_digest` and `outputs_digest` could move this one. Outputs are non-empty
        /// deliberately: an empty slice borsh-encodes to four zero bytes under any output
        /// type, so it would pin nothing about the encoding this digest depends on.
        /// Vector taken from master (144201e).
        #[test]
        fn redemption_digest_is_frozen() {
            let digest = redemption_digest(&frozen_key(1), &[5u8; 32], &frozen_outputs());
            assert_eq!(
                digest.as_hex().to_string(),
                "62ea8989bfb45b57a7bbca4a010a737c3ef89d470aa3228fb3b0fbec0e6009c6",
            );
        }
    }
}
