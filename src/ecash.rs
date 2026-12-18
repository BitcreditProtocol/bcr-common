use core::fmt;
// ----- standard library imports
use std::{collections::BTreeMap, ops::Deref, str::FromStr};
// ----- extra library imports
use bitcoin::{
    bip32 as btc32,
    hex::{DisplayHex, FromHex},
    secp256k1 as secp,
};
use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use utoipa::ToSchema;
// ----- local imports
use crate::wire;

// ----- end imports

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("dhke {0}")]
    Dhke(#[from] cashu::dhke::Error),
    #[error("amount {0}")]
    Amount(#[from] cashu::amount::Error),
    #[error("amount overflow {0}")]
    AmountOverflow(String),
    #[error("invalid keyset id")]
    InvalidKeysetId,
    #[error("currency unit {0}")]
    Currency(String),
    #[error("invalid witness signature")]
    InvalidWitnessSignature,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Id {
    V1([u8; 7]),
    V2([u8; 32]),
}

impl Id {
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::V1(body) => [&[0u8][..], body].concat(),
            Self::V2(body) => [&[1u8][..], body].concat(),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        match bytes.split_first() {
            Some((0, body)) => Ok(Self::V1(
                body.try_into().map_err(|_| Error::InvalidKeysetId)?,
            )),
            Some((1, body)) => Ok(Self::V2(
                body.try_into().map_err(|_| Error::InvalidKeysetId)?,
            )),
            _ => Err(Error::InvalidKeysetId),
        }
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::V1(body) => write!(f, "00{}", body.as_hex()),
            Self::V2(body) => write!(f, "01{}", body.as_hex()),
        }
    }
}

impl FromStr for Id {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.split_at_checked(2) {
            Some(("00", body)) => Ok(Self::V1(
                FromHex::from_hex(body).map_err(|_| Error::InvalidKeysetId)?,
            )),
            Some(("01", body)) => Ok(Self::V2(
                FromHex::from_hex(body).map_err(|_| Error::InvalidKeysetId)?,
            )),
            _ => Err(Error::InvalidKeysetId),
        }
    }
}

impl serde::Serialize for Id {
    fn serialize<S>(&self, s: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Id {
    fn deserialize<D>(d: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = <std::string::String as serde::Deserialize>::deserialize(d)?;
        Id::from_str(&s).map_err(serde::de::Error::custom)
    }
}

impl BorshSerialize for Id {
    fn serialize<W: std::io::Write>(&self, writer: &mut W) -> std::io::Result<()> {
        let id_bytes = self.to_bytes();
        BorshSerialize::serialize(&id_bytes, writer)
    }
}

impl BorshDeserialize for Id {
    fn deserialize_reader<R: std::io::Read>(reader: &mut R) -> std::io::Result<Self> {
        let id_bytes: Vec<u8> = BorshDeserialize::deserialize_reader(reader)?;
        Id::from_bytes(&id_bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

impl From<cashu::Id> for Id {
    fn from(id: cashu::Id) -> Self {
        Id::from_str(&id.to_string()).expect("cashu::Id renders a valid keyset id")
    }
}

impl From<Id> for cashu::Id {
    fn from(id: Id) -> Self {
        cashu::Id::from_str(&id.to_string()).expect("ecash::Id renders a valid keyset id")
    }
}

#[derive(Debug, Clone, PartialEq, BorshSerialize, BorshDeserialize)]
pub enum Witness {
    HTLC(HTLCWitness),
    P2PK(P2PKWitness),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, BorshSerialize, BorshDeserialize)]
pub struct HTLCWitness {
    pub preimage: String,
    #[serde(
        default,
        deserialize_with = "deserialize_optional_signatures",
        skip_serializing_if = "Vec::is_empty"
    )]
    #[borsh(
        serialize_with = "wire::borsh::serialize_option_vec_of_strs",
        deserialize_with = "wire::borsh::deserialize_option_vec_of_strs"
    )]
    pub signatures: Vec<secp::schnorr::Signature>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, BorshSerialize, BorshDeserialize)]
pub struct P2PKWitness {
    #[borsh(
        serialize_with = "wire::borsh::serialize_vec_of_strs",
        deserialize_with = "wire::borsh::deserialize_vec_of_strs"
    )]
    pub signatures: Vec<secp::schnorr::Signature>,
}

impl serde::Serialize for Witness {
    fn serialize<S>(&self, s: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let stringified = match self {
            Self::HTLC(witness) => serde_json::to_string(witness),
            Self::P2PK(witness) => serde_json::to_string(witness),
        }
        .map_err(serde::ser::Error::custom)?;
        s.serialize_str(&stringified)
    }
}

impl<'de> serde::Deserialize<'de> for Witness {
    fn deserialize<D>(d: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let stringified = <std::string::String as serde::Deserialize>::deserialize(d)?;
        if let Ok(witness) = serde_json::from_str::<HTLCWitness>(&stringified) {
            return Ok(Self::HTLC(witness));
        }
        serde_json::from_str::<P2PKWitness>(&stringified)
            .map(Self::P2PK)
            .map_err(serde::de::Error::custom)
    }
}

/// cashu holds these as `Option<Vec<String>>`, so an explicit `null` is a
/// valid way to say "no signatures" and must not be a deserialization error
fn deserialize_optional_signatures<'de, D>(
    d: D,
) -> std::result::Result<Vec<secp::schnorr::Signature>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let signatures = <Option<Vec<secp::schnorr::Signature>> as serde::Deserialize>::deserialize(d)?;
    Ok(signatures.unwrap_or_default())
}

fn parse_signatures(signatures: &[String]) -> Result<Vec<secp::schnorr::Signature>> {
    let mut schnorrs = Vec::with_capacity(signatures.len());
    for s in signatures {
        let schnorr =
            secp::schnorr::Signature::from_str(s).map_err(|_| Error::InvalidWitnessSignature)?;
        schnorrs.push(schnorr);
    }
    Ok(schnorrs)
}

impl TryFrom<cashu::Witness> for Witness {
    type Error = Error;
    fn try_from(witness: cashu::Witness) -> Result<Self> {
        match witness {
            cashu::Witness::HTLCWitness(witness) => Ok(Self::HTLC(HTLCWitness {
                preimage: witness.preimage,
                signatures: parse_signatures(witness.signatures.unwrap_or_default().as_slice())?,
            })),
            cashu::Witness::P2PKWitness(witness) => Ok(Self::P2PK(P2PKWitness {
                signatures: parse_signatures(&witness.signatures)?,
            })),
        }
    }
}

impl From<Witness> for cashu::Witness {
    fn from(witness: Witness) -> Self {
        match witness {
            Witness::HTLC(witness) => {
                // an empty vec is cashu's `None`, not `Some([])`
                let signatures = (!witness.signatures.is_empty())
                    .then(|| witness.signatures.iter().map(ToString::to_string).collect());
                Self::HTLCWitness(cashu::HTLCWitness {
                    signatures,
                    preimage: witness.preimage,
                })
            }
            Witness::P2PK(witness) => {
                let signatures = witness.signatures.iter().map(ToString::to_string).collect();
                Self::P2PKWitness(cashu::P2PKWitness { signatures })
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, BorshSerialize, BorshDeserialize)]
pub struct BlindedMessage {
    pub amount: u64,
    #[serde(rename = "id")]
    pub keyset_id: Id,
    #[serde(rename = "B_")]
    #[borsh(
        serialize_with = "wire::borsh::serialize_pubkey_bytes",
        deserialize_with = "wire::borsh::deserialize_pubkey_bytes"
    )]
    pub blinded_secret: cashu::PublicKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witness: Option<Witness>,
}

impl TryFrom<cashu::BlindedMessage> for BlindedMessage {
    type Error = Error;

    fn try_from(message: cashu::BlindedMessage) -> Result<Self> {
        Ok(Self {
            amount: message.amount.to_u64(),
            keyset_id: message.keyset_id.into(),
            blinded_secret: message.blinded_secret,
            witness: message.witness.map(Witness::try_from).transpose()?,
        })
    }
}

impl From<BlindedMessage> for cashu::BlindedMessage {
    fn from(message: BlindedMessage) -> Self {
        Self {
            amount: cashu::Amount::from(message.amount),
            keyset_id: cashu::Id::from(message.keyset_id),
            blinded_secret: message.blinded_secret,
            witness: message.witness.map(Into::into),
        }
    }
}

#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema, BorshSerialize, BorshDeserialize,
)]
pub struct BlindSignature {
    pub amount: u64,
    #[serde(rename = "id")]
    #[schema(value_type = String)]
    pub keyset_id: Id,
    #[serde(rename = "C_")]
    #[borsh(
        serialize_with = "wire::borsh::serialize_as_str",
        deserialize_with = "wire::borsh::deserialize_from_str"
    )]
    pub c: cashu::PublicKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[borsh(
        serialize_with = "wire::borsh::serialize_option_blindsigdleq",
        deserialize_with = "wire::borsh::deserialize_option_blindsigdleq"
    )]
    pub dleq: Option<cashu::BlindSignatureDleq>,
}

impl From<BlindSignature> for cashu::BlindSignature {
    fn from(signature: BlindSignature) -> Self {
        Self {
            amount: cashu::Amount::from(signature.amount),
            keyset_id: signature.keyset_id.into(),
            c: signature.c,
            dleq: signature.dleq,
        }
    }
}

impl From<cashu::BlindSignature> for BlindSignature {
    fn from(signature: cashu::BlindSignature) -> Self {
        Self {
            amount: signature.amount.to_u64(),
            keyset_id: signature.keyset_id.into(),
            c: signature.c,
            dleq: signature.dleq,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Proof {
    pub amount: u64,
    #[serde(rename = "id")]
    #[schema(value_type = String)]
    pub keyset_id: Id,
    #[schema(value_type = String)]
    pub secret: cashu::secret::Secret,
    #[serde(rename = "C")]
    pub c: cashu::PublicKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub witness: Option<Witness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dleq: Option<cashu::ProofDleq>,
    /// P2BK Ephemeral Public Key (NUT-28)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p2pk_e: Option<cashu::PublicKey>,
}

pub type Proofs = Vec<Proof>;

/// `y`, the `hash_to_curve(secret)` point the mint identifies a proof by
pub fn y_of(secret: &cashu::secret::Secret) -> Result<cashu::PublicKey> {
    Ok(cashu::dhke::hash_to_curve(secret.as_bytes())?)
}

impl Proof {
    /// `y`, the `hash_to_curve(secret)` point the mint uses to identify this proof
    pub fn y(&self) -> Result<cashu::PublicKey> {
        y_of(&self.secret)
    }
}

/// Aggregates over a collection of [`Proof`]s. Implemented for `[Proof]`, so it
/// reaches [`Proofs`] and any slice of proofs alike
pub trait ProofsMethods {
    /// Total value of the proofs
    fn total_amount(&self) -> Result<u64>;

    /// `y` of every proof, in order
    fn ys(&self) -> Result<Vec<cashu::PublicKey>>;
}

impl ProofsMethods for [Proof] {
    fn total_amount(&self) -> Result<u64> {
        let mut total = 0u64;
        for p in self.iter() {
            total = match total.checked_add(p.amount) {
                Some(sum) => sum,
                None => {
                    let msg = format!("overflow adding {} to {total}", p.amount);
                    return Err(Error::AmountOverflow(msg));
                }
            };
        }
        Ok(total)
    }

    fn ys(&self) -> Result<Vec<cashu::PublicKey>> {
        self.iter().map(Proof::y).collect()
    }
}

impl TryFrom<cashu::Proof> for Proof {
    type Error = Error;

    fn try_from(proof: cashu::Proof) -> Result<Self> {
        Ok(Self {
            amount: proof.amount.to_u64(),
            keyset_id: proof.keyset_id.into(),
            secret: proof.secret,
            c: proof.c,
            witness: proof.witness.map(Witness::try_from).transpose()?,
            dleq: proof.dleq,
            p2pk_e: proof.p2pk_e,
        })
    }
}

impl From<Proof> for cashu::Proof {
    fn from(proof: Proof) -> Self {
        Self {
            amount: cashu::Amount::from(proof.amount),
            keyset_id: proof.keyset_id.into(),
            secret: proof.secret,
            c: proof.c,
            witness: proof.witness.map(Into::into),
            dleq: proof.dleq,
            p2pk_e: proof.p2pk_e,
        }
    }
}

type KeysType = BTreeMap<u64, String>;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct KeySet {
    #[schema(value_type = String)]
    pub id: Id,
    pub unit: CurrencyUnit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[schema(value_type = KeysType)]
    pub keys: BTreeMap<u64, secp::PublicKey>,
    #[serde(default)]
    pub input_fee_ppk: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_expiry: Option<u64>,
}

impl TryFrom<cashu::KeySet> for KeySet {
    type Error = Error;
    fn try_from(keyset: cashu::KeySet) -> Result<Self> {
        let keys = keyset
            .keys
            .iter()
            .map(|(amount, key)| {
                let secp_key = public_key_cashu2secp(key);
                Ok((amount.to_u64(), secp_key))
            })
            .collect::<Result<BTreeMap<u64, secp::PublicKey>>>()?;
        let unit = keyset.unit.try_into()?;
        Ok(Self {
            id: keyset.id.into(),
            unit,
            active: keyset.active,
            keys,
            input_fee_ppk: keyset.input_fee_ppk,
            final_expiry: keyset.final_expiry,
        })
    }
}

impl From<KeySet> for cashu::KeySet {
    fn from(keyset: KeySet) -> Self {
        let keys_map = keyset
            .keys
            .into_iter()
            .map(|(amount, key)| (cashu::Amount::from(amount), public_key_secp2cashu(&key)))
            .collect::<BTreeMap<cashu::Amount, cashu::PublicKey>>();
        let keys = cashu::nuts::Keys::new(keys_map);
        Self {
            id: keyset.id.into(),
            unit: keyset.unit.into(),
            active: keyset.active,
            keys,
            input_fee_ppk: keyset.input_fee_ppk,
            final_expiry: keyset.final_expiry,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct KeySetInfo {
    #[schema(value_type = String)]
    pub id: Id,
    pub unit: CurrencyUnit,
    pub active: bool,
    pub input_fee_ppk: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_expiry: Option<u64>,
}

impl TryFrom<cashu::KeySetInfo> for KeySetInfo {
    type Error = Error;
    fn try_from(info: cashu::KeySetInfo) -> Result<Self> {
        let unit = info.unit.try_into()?;
        Ok(Self {
            id: info.id.into(),
            unit,
            active: info.active,
            input_fee_ppk: info.input_fee_ppk,
            final_expiry: info.final_expiry,
        })
    }
}

impl From<KeySetInfo> for cashu::KeySetInfo {
    fn from(info: KeySetInfo) -> Self {
        Self {
            id: info.id.into(),
            unit: info.unit.into(),
            active: info.active,
            input_fee_ppk: info.input_fee_ppk,
            final_expiry: info.final_expiry,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MintKeySet {
    pub id: Id,
    pub unit: CurrencyUnit,
    pub keys: BTreeMap<u64, secp::SecretKey>,
    pub input_fee_ppk: u64,
    pub final_expiry: Option<u64>,
}

pub(crate) fn secret_to_public_keymap(
    secrets: BTreeMap<u64, secp::SecretKey>,
) -> BTreeMap<u64, secp::PublicKey> {
    secrets
        .into_iter()
        .map(|(amount, secret)| (amount, secret.public_key(secp::global::SECP256K1)))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MintKeySetInfo {
    pub id: Id,
    pub unit: CurrencyUnit,
    pub active: bool,
    pub valid_from: u64,
    pub derivation_path: btc32::DerivationPath,
    pub derivation_path_index: Option<u32>,
    pub amounts: Vec<u64>,
    pub input_fee_ppk: u64,
    pub final_expiry: Option<u64>,
}

impl TryFrom<cashu::MintKeySet> for MintKeySet {
    type Error = Error;
    fn try_from(keyset: cashu::MintKeySet) -> Result<Self> {
        let unit = keyset.unit.try_into()?;
        let keys = keyset
            .keys
            .iter()
            .map(|(amount, key)| {
                let secp = *key.secret_key.deref();
                (amount.to_u64(), secp)
            })
            .collect();
        Ok(Self {
            id: keyset.id.into(),
            unit,
            keys,
            input_fee_ppk: keyset.input_fee_ppk,
            final_expiry: keyset.final_expiry,
        })
    }
}

impl From<MintKeySet> for cashu::MintKeySet {
    fn from(keyset: MintKeySet) -> Self {
        let keys_map = keyset
            .keys
            .into_iter()
            .map(|(amount, secret)| {
                let pair = cashu::nut01::MintKeyPair::from_secret_key(secret.into());
                (cashu::Amount::from(amount), pair)
            })
            .collect::<BTreeMap<cashu::Amount, cashu::nut01::MintKeyPair>>();
        Self {
            id: keyset.id.into(),
            unit: keyset.unit.into(),
            keys: cashu::nut01::MintKeys::new(keys_map),
            input_fee_ppk: keyset.input_fee_ppk,
            final_expiry: keyset.final_expiry,
        }
    }
}

impl From<MintKeySetInfo> for KeySetInfo {
    fn from(info: MintKeySetInfo) -> Self {
        Self {
            id: info.id,
            unit: info.unit,
            active: info.active,
            input_fee_ppk: info.input_fee_ppk,
            final_expiry: info.final_expiry,
        }
    }
}

impl From<MintKeySet> for KeySet {
    fn from(keyset: MintKeySet) -> Self {
        Self {
            id: keyset.id,
            unit: keyset.unit,
            active: None,
            keys: secret_to_public_keymap(keyset.keys),
            input_fee_ppk: keyset.input_fee_ppk,
            final_expiry: keyset.final_expiry,
        }
    }
}

impl TryFrom<cdk_common::mint::MintKeySetInfo> for MintKeySetInfo {
    type Error = Error;
    fn try_from(info: cdk_common::mint::MintKeySetInfo) -> Result<Self> {
        let unit = info.unit.try_into()?;
        Ok(Self {
            id: info.id.into(),
            unit,
            active: info.active,
            valid_from: info.valid_from,
            derivation_path: info.derivation_path,
            derivation_path_index: info.derivation_path_index,
            amounts: info.amounts,
            input_fee_ppk: info.input_fee_ppk,
            final_expiry: info.final_expiry,
        })
    }
}

impl From<MintKeySetInfo> for cdk_common::mint::MintKeySetInfo {
    fn from(info: MintKeySetInfo) -> Self {
        Self {
            id: info.id.into(),
            unit: info.unit.into(),
            active: info.active,
            valid_from: info.valid_from,
            derivation_path: info.derivation_path,
            derivation_path_index: info.derivation_path_index,
            amounts: info.amounts,
            input_fee_ppk: info.input_fee_ppk,
            final_expiry: info.final_expiry,
            issuer_version: None,
        }
    }
}

impl From<MintKeySetInfo> for cashu::KeySetInfo {
    fn from(info: MintKeySetInfo) -> Self {
        Self {
            id: info.id.into(),
            unit: info.unit.into(),
            active: info.active,
            input_fee_ppk: info.input_fee_ppk,
            final_expiry: info.final_expiry,
        }
    }
}

// TODO: use from_byte_array_compressed when on secp256k1@0.30
pub(crate) fn public_key_secp2cashu(pk: &secp::PublicKey) -> cashu::PublicKey {
    cashu::PublicKey::from_slice(&pk.serialize())
        .expect("secp256k1::PublicKey <-> cashu::PublicKey")
}

pub(crate) fn public_key_cashu2secp(pk: &cashu::PublicKey) -> secp::PublicKey {
    secp::PublicKey::from_slice(&pk.to_bytes()).expect("cashu::PublicKey <-> secp256k1::PublicKey")
}

#[cfg(feature = "test-utils")]
pub mod test_utils {
    use super::*;

    pub fn generate_random_proofs(keyset: &MintKeySet, amounts: &[cashu::Amount]) -> Vec<Proof> {
        let mut proofs: Vec<Proof> = Vec::new();
        for amount in amounts {
            let secp_sk = keyset.keys.get(&amount.to_u64()).expect("keys for amount");
            let secret = cashu::secret::Secret::new(rand::random::<u64>().to_string());
            let (b_, r) = cashu::dhke::blind_message(secret.as_bytes(), None)
                .expect("cdk_dhke::blind_message");
            let sk = cashu::SecretKey::from(*secp_sk);
            let c_ = cashu::dhke::sign_message(&sk, &b_).expect("cdk_dhke::sign_message");
            let pk = cashu::PublicKey::from(secp_sk.public_key(secp::global::SECP256K1));
            let c = cashu::dhke::unblind_message(&c_, &r, &pk).expect("unblind_message");
            let p = Proof {
                amount: amount.to_u64(),
                keyset_id: keyset.id,
                secret,
                c,
                witness: None,
                dleq: None,
                p2pk_e: None,
            };
            proofs.push(p);
        }
        proofs
    }

    pub fn generate_random_blindedmessages(
        kid: cashu::Id,
        amounts: &[cashu::Amount],
    ) -> Vec<(BlindedMessage, cashu::secret::Secret, cashu::SecretKey)> {
        let mut blinds: Vec<(BlindedMessage, cashu::secret::Secret, cashu::SecretKey)> = Vec::new();
        for amount in amounts {
            let secret = cashu::secret::Secret::new(rand::random::<u64>().to_string());
            let (b_, r) = cashu::dhke::blind_message(secret.as_bytes(), None)
                .expect("cdk_dhke::blind_message");
            let b = BlindedMessage {
                amount: amount.to_u64(),
                keyset_id: kid.into(),
                blinded_secret: b_,
                witness: None,
            };
            blinds.push((b, secret, r));
        }
        blinds
    }

    pub fn generate_signatures(
        keyset: &MintKeySet,
        amounts: &[cashu::Amount],
    ) -> Vec<BlindSignature> {
        let a_pk = cashu::PublicKey::from_hex(
            "0244e4420934530b2bdf5161f4c88b3c4f923db158741da51f3bb22b579495862e",
        )
        .unwrap();
        let mut signatures: Vec<BlindSignature> = Vec::new();
        for amount in amounts {
            let s = BlindSignature {
                keyset_id: keyset.id,
                amount: amount.to_u64(),
                c: a_pk,
                dleq: None,
            };
            signatures.push(s);
        }
        signatures
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, ToSchema)]
pub struct CurrencyUnit([char; 4]);
pub const DEFAULT_CURRENCY_UNIT: CurrencyUnit = CurrencyUnit(['s', 'a', 't', '\0']);
impl CurrencyUnit {
    pub fn new(unit: &str) -> Result<Self> {
        // ascii control chars would collide with the `char::default()` padding
        if !unit.chars().all(|c| c.is_ascii_alphanumeric()) {
            let msg = format!("invalid unit: {}", unit);
            return Err(Error::Currency(msg));
        }
        if unit.len() == 3 {
            let inner: [char; 3] = unit
                .to_lowercase()
                .chars()
                .collect::<Vec<char>>()
                .try_into()
                .expect("3 chars");
            let inner = [inner[0], inner[1], inner[2], char::default()];
            Ok(Self(inner))
        } else if unit.len() == 4 {
            let inner: [char; 4] = unit
                .to_lowercase()
                .chars()
                .collect::<Vec<char>>()
                .try_into()
                .expect("4 chars");
            Ok(Self(inner))
        } else {
            let msg = format!("invalid unit length: {}", unit.len());
            Err(Error::Currency(msg))
        }
    }

    pub fn sat() -> Self {
        Self(['s', 'a', 't', '\0'])
    }
    pub fn usd() -> Self {
        Self(['u', 's', 'd', '\0'])
    }
    pub fn btc () -> Self {
        Self(['b', 't', 'c', '\0'])
    }

    /// Decimal digits between this currency's natural unit and the integer a
    /// [`crate::core::amount::Amount`] stores, so that `natural = amount / 10^decimals`: a
    /// `usd` amount counts hundredths of a dollar, a `sat` amount whole satoshis, a `btc`
    /// amount hundred-millionths of a bitcoin.
    ///
    /// `None` for a unit with no known scale -- a conversion refuses it rather than guess
    /// one, since a missing entry would otherwise read as a valuation off by a power of
    /// ten. Patterns are lowercase because [`Self::new`] has already normalized them.
    pub const fn decimals(&self) -> Option<u32> {
        match self.0 {
            ['b', 't', 'c', '\0'] => Some(8),
            ['s', 'a', 't', '\0'] => Some(0),
            ['m', 's', 'a', 't'] => Some(0),
            ['u', 's', 'd', '\0'] => Some(2),
            ['e', 'u', 'r', '\0'] => Some(2),
            _ => None,
        }
    }
}
/// Mirrors `cashu::CurrencyUnit`, whose `Default` is also sat. Lets wire structs that gain a
/// `unit` field use `#[serde(default)]`, so payloads written before the field existed still parse.
impl Default for CurrencyUnit {
    fn default() -> Self {
        DEFAULT_CURRENCY_UNIT
    }
}

impl fmt::Display for CurrencyUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // the padding of a 3-chars unit must not leak out
        let s: String = self
            .0
            .iter()
            .take_while(|c| **c != char::default())
            .collect();
        write!(f, "{}", s)
    }
}

impl FromStr for CurrencyUnit {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Self::new(s)
    }
}

impl TryFrom<cashu::CurrencyUnit> for CurrencyUnit {
    type Error = Error;
    fn try_from(unit: cashu::CurrencyUnit) -> Result<Self> {
        match unit {
            cashu::CurrencyUnit::Msat => Ok(CurrencyUnit::new("msat")?),
            cashu::CurrencyUnit::Sat => Ok(CurrencyUnit::new("sat")?),
            cashu::CurrencyUnit::Usd => Ok(CurrencyUnit::new("usd")?),
            cashu::CurrencyUnit::Eur => Ok(CurrencyUnit::new("eur")?),
            cashu::CurrencyUnit::Custom(custom) => CurrencyUnit::new(&custom),
            cashu::CurrencyUnit::Auth => Err(Error::Currency(String::from("auth invalid unit"))),
            _ => Err(Error::Currency(String::from("unknown unit"))),
        }
    }
}

impl From<CurrencyUnit> for cashu::CurrencyUnit {
    fn from(unit: CurrencyUnit) -> Self {
        let s = unit.to_string();
        match s.as_str() {
            "msat" => cashu::CurrencyUnit::Msat,
            "sat" => cashu::CurrencyUnit::Sat,
            "usd" => cashu::CurrencyUnit::Usd,
            "eur" => cashu::CurrencyUnit::Eur,
            _ => cashu::CurrencyUnit::Custom(s),
        }
    }
}

impl serde::Serialize for CurrencyUnit {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.collect_str(self)
    }
}
impl<'de> serde::Deserialize<'de> for CurrencyUnit {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = <std::string::String as serde::Deserialize>::deserialize(deserializer)?;
        CurrencyUnit::new(&s).map_err(serde::de::Error::custom)
    }
}

impl BorshSerialize for CurrencyUnit {
    fn serialize<W: std::io::Write>(&self, writer: &mut W) -> std::io::Result<()> {
        let s = self.to_string();
        BorshSerialize::serialize(&s, writer)
    }
}

impl BorshDeserialize for CurrencyUnit {
    fn deserialize_reader<R: std::io::Read>(reader: &mut R) -> std::io::Result<Self> {
        let s: String = BorshDeserialize::deserialize_reader(reader)?;
        CurrencyUnit::new(&s).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core, core_tests};

    fn id_fixtures() -> Vec<String> {
        vec![
            String::from("00ad268c4d1f5826"),
            String::from("000f01df73ea149a"),
            String::from("00ffffffffffffff"),
            format!("01{}", "00".repeat(32)),
            format!("01aabbccddeeff00{}", "11".repeat(25)),
            format!("01aabbccddeeff00{}", "22".repeat(25)),
        ]
    }

    #[test]
    fn id_json_wire_compat() {
        for s in id_fixtures() {
            let id = Id::from_str(&s).expect("parse");
            assert_eq!(id.to_string(), s);

            let bytes = serde_json::to_vec(&id).expect("serialize");
            let deserialized: cashu::Id = serde_json::from_slice(&bytes).expect("deserialize");
            assert_eq!(deserialized, cashu::Id::from(id));
            assert_eq!(bytes, serde_json::to_vec(&deserialized).expect("serialize"));
            assert_eq!(bytes, format!("\"{s}\"").into_bytes());

            let back: Id = serde_json::from_slice(&bytes).expect("deserialize");
            assert_eq!(back, id);
            assert_eq!(Id::from(cashu::Id::from(id)), id);
        }
    }

    #[test]
    fn id_borsh_wire_compat() {
        for s in id_fixtures() {
            let id = Id::from_str(&s).expect("parse");
            let kid = cashu::Id::from(id);

            let mut buf = Vec::new();
            BorshSerialize::serialize(&id, &mut buf).expect("serialize");
            let mut upstream = Vec::new();
            wire::borsh::serialize_id_bytes(&kid, &mut upstream).expect("serialize");
            assert_eq!(buf, upstream);
            assert_eq!(buf[..4], (id.to_bytes().len() as u32).to_le_bytes());

            let deserialized: Id = BorshDeserialize::deserialize_reader(&mut upstream.as_slice())
                .expect("deserialize");
            assert_eq!(deserialized, id);
            let upstream_back: cashu::Id =
                wire::borsh::deserialize_id_bytes(&mut buf.as_slice()).expect("deserialize");
            assert_eq!(upstream_back, kid);
        }
    }

    #[test]
    fn id_bytes_wire_compat() {
        for s in id_fixtures() {
            let id = Id::from_str(&s).expect("parse");
            let kid = cashu::Id::from(id);

            assert_eq!(id.to_bytes(), kid.to_bytes());
            assert_eq!(Id::from_bytes(&kid.to_bytes()).expect("deserialize"), id);
            assert_eq!(
                cashu::Id::from_bytes(&id.to_bytes()).expect("deserialize"),
                kid
            );
        }
    }

    #[test]
    fn id_bytes_accept_reject_matches_cashu() {
        let refused = vec![
            vec![0u8],
            vec![0u8; 7],
            vec![0u8; 9],
            vec![1u8; 32],
            vec![1u8; 34],
            [vec![2u8], vec![0u8; 7]].concat(),
            [vec![255u8], vec![0u8; 32]].concat(),
        ];
        for bytes in refused {
            assert!(Id::from_bytes(&bytes).is_err(), "should refuse {bytes:?}");
            assert!(
                cashu::Id::from_bytes(&bytes).is_err(),
                "cashu refuses {bytes:?} too"
            );
        }
        assert!(Id::from_bytes(&[]).is_err());
    }

    #[test]
    fn id_ord_matches_cashu() {
        let strs = id_fixtures();
        let mut ids: Vec<Id> = strs
            .iter()
            .map(|s| Id::from_str(s).expect("parse"))
            .collect();
        let mut kids: Vec<cashu::Id> = strs
            .iter()
            .map(|s| cashu::Id::from_str(s).expect("parse"))
            .collect();
        ids.sort();
        kids.sort();
        assert_eq!(
            ids.into_iter().map(cashu::Id::from).collect::<Vec<_>>(),
            kids
        );
    }

    #[test]
    fn id_accept_reject_matches_cashu() {
        let refused = vec![
            String::new(),
            String::from("0"),
            String::from("00"),
            String::from("00ad268c4d1f582"),
            String::from("00ad268c4d1f58267"),
            format!("01{}", "0".repeat(63)),
            format!("01{}", "0".repeat(65)),
            String::from("02ad268c4d1f5826"),
            String::from("ffad268c4d1f5826"),
            format!("00{}", "11".repeat(32)),
            String::from("01ad268c4d1f5826"),
            String::from("0gad268c4d1f5826"),
            String::from("00ad268c4d1f582g"),
            format!("0é{}", "0".repeat(13)),
        ];
        for s in refused {
            assert!(Id::from_str(&s).is_err(), "should refuse {s:?}");
            assert!(cashu::Id::from_str(&s).is_err(), "cashu refuses {s:?} too");
        }

        let id = Id::from_str("00AD268C4D1F5826").expect("parse");
        assert_eq!(id.to_string(), "00ad268c4d1f5826");
        assert_eq!(
            id,
            Id::from(cashu::Id::from_str("00AD268C4D1F5826").expect("parse"))
        );
    }

    fn random_public_key() -> cashu::PublicKey {
        cashu::PublicKey::from(core::generate_random_keypair().public_key())
    }

    fn random_keyset_id() -> Id {
        let mut bytes = [0; 8];
        bytes[1..].copy_from_slice(&rand::random::<[u8; 7]>());
        Id::from_bytes(&bytes).expect("keyset id")
    }

    fn random_signature() -> secp::schnorr::Signature {
        let bytes: [u8; 64] = std::array::from_fn(|_| rand::random::<u8>());
        secp::schnorr::Signature::from_slice(&bytes).expect("signature")
    }

    fn witness_fixtures() -> Vec<Witness> {
        vec![
            Witness::HTLC(HTLCWitness {
                preimage: String::from("0f1e2d3c"),
                signatures: vec![random_signature(), random_signature()],
            }),
            Witness::HTLC(HTLCWitness {
                preimage: String::from("0f1e2d3c"),
                signatures: vec![],
            }),
            Witness::P2PK(P2PKWitness {
                signatures: vec![random_signature()],
            }),
            Witness::P2PK(P2PKWitness { signatures: vec![] }),
        ]
    }

    /// cashu can express `Some([])`, the mirror cannot - it reads back as `None`
    #[test]
    fn witness_empty_signatures_collapse_to_none() {
        let witness = cashu::Witness::HTLCWitness(cashu::HTLCWitness {
            preimage: String::from("0f1e2d3c"),
            signatures: Some(vec![]),
        });
        let mirrored = Witness::try_from(witness).expect("convert");
        assert_eq!(
            cashu::Witness::from(mirrored),
            cashu::Witness::HTLCWitness(cashu::HTLCWitness {
                preimage: String::from("0f1e2d3c"),
                signatures: None,
            })
        );
    }

    #[test]
    fn witness_rejects_malformed_signature() {
        let witness = cashu::Witness::P2PKWitness(cashu::P2PKWitness {
            signatures: vec![String::from("not-a-signature")],
        });
        assert!(matches!(
            Witness::try_from(witness),
            Err(Error::InvalidWitnessSignature)
        ));
    }

    #[test]
    fn witness_borsh_wire_compat() {
        for witness in witness_fixtures() {
            let kwitness = cashu::Witness::from(witness.clone());

            let buf = borsh::to_vec(&Some(witness.clone())).expect("serialize");
            let mut upstream = Vec::new();
            wire::borsh::serialize_optionproofwitness(&Some(kwitness.clone()), &mut upstream)
                .expect("serialize");
            assert_eq!(buf, upstream);

            let deserialized: Option<Witness> = borsh::from_slice(&upstream).expect("deserialize");
            assert_eq!(deserialized, Some(witness));
            let upstream_back = wire::borsh::deserialize_optionproofwitness(&mut buf.as_slice())
                .expect("deserialize");
            assert_eq!(upstream_back, Some(kwitness));
        }
    }

    #[test]
    fn blindedmessage_borsh_matches_legacy_wrapper() {
        let secret = cashu::secret::Secret::new(rand::random::<u64>().to_string());
        let (blinded_secret, _) =
            cashu::dhke::blind_message(secret.as_bytes(), None).expect("blind message");
        let message = BlindedMessage {
            amount: rand::random::<u16>() as u64,
            keyset_id: random_keyset_id(),
            blinded_secret,
            witness: Some(Witness::P2PK(P2PKWitness {
                signatures: vec![random_signature()],
            })),
        };
        let bytes = borsh::to_vec(&message).expect("serialize");
        let mut legacy = Vec::new();
        wire::borsh::serialize_blindedmessage(&message.clone().into(), &mut legacy)
            .expect("legacy serialize");
        assert_eq!(bytes, legacy, "old wallets decode the wrapper layout");
        let deserialized: BlindedMessage = borsh::from_slice(&bytes).expect("deserialize");
        assert_eq!(deserialized, message);
    }

    #[test]
    fn witness_json_wire_compat() {
        for witness in witness_fixtures() {
            let kwitness = cashu::Witness::from(witness.clone());

            let buf = serde_json::to_vec(&witness).expect("serialize");
            let upstream = serde_json::to_vec(&kwitness).expect("serialize");
            assert_eq!(buf, upstream);

            let deserialized: Witness = serde_json::from_slice(&upstream).expect("deserialize");
            assert_eq!(deserialized, witness);
            let upstream_back: cashu::Witness = serde_json::from_slice(&buf).expect("deserialize");
            assert_eq!(upstream_back, kwitness);
        }
    }

    /// cashu's `Option<Vec<String>>` accepts an explicit `null`, so a peer may
    /// put one on the wire; our flat `Vec` must read it as no signatures
    #[test]
    fn witness_json_accepts_null_signatures() {
        let inner = r#"{"preimage":"0f1e2d3c","signatures":null}"#;
        let payload = serde_json::to_string(inner).expect("stringify");

        let witness: Witness = serde_json::from_str(&payload).expect("deserialize");
        assert_eq!(
            witness,
            Witness::HTLC(HTLCWitness {
                preimage: String::from("0f1e2d3c"),
                signatures: vec![],
            })
        );

        let kwitness: cashu::Witness = serde_json::from_str(&payload).expect("cashu deserialize");
        assert_eq!(cashu::Witness::from(witness), kwitness);
    }

    #[test]
    fn blindedmessage_json_wire_compat() {
        let secret = cashu::secret::Secret::new(rand::random::<u64>().to_string());
        let (blinded_secret, _) =
            cashu::dhke::blind_message(secret.as_bytes(), None).expect("blind message");
        let message = BlindedMessage {
            amount: rand::random::<u16>() as u64,
            keyset_id: random_keyset_id(),
            blinded_secret,
            witness: Some(Witness::HTLC(HTLCWitness {
                preimage: String::from("0f1e2d3c"),
                signatures: vec![random_signature()],
            })),
        };
        let bytes = serde_json::to_vec(&message).expect("serialize");
        let deserialized: cashu::BlindedMessage =
            serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(deserialized.amount.to_u64(), message.amount);
        assert_eq!(Id::from(deserialized.keyset_id), message.keyset_id);
        assert_eq!(deserialized.blinded_secret, message.blinded_secret);
        assert_eq!(
            deserialized
                .witness
                .map(Witness::try_from)
                .transpose()
                .expect("convert"),
            message.witness
        );
    }

    #[test]
    fn blindsignature_json_wire_compat() {
        let signature = BlindSignature {
            amount: rand::random::<u16>() as u64,
            keyset_id: random_keyset_id(),
            c: random_public_key(),
            dleq: None,
        };
        let bytes = serde_json::to_vec(&signature).expect("serialize");
        let deserialized: cashu::BlindSignature =
            serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(deserialized.amount.to_u64(), signature.amount);
        assert_eq!(Id::from(deserialized.keyset_id), signature.keyset_id);
        assert_eq!(deserialized.c, signature.c);
        assert_eq!(deserialized.dleq, signature.dleq);
    }

    #[test]
    fn proof_json_wire_compat() {
        let keyset = core_tests::generate_random_ecash_keyset().1;
        let cashu_proof =
            core_tests::generate_random_ecash_proofs(&keyset, &[cashu::Amount::from(1u64)])
                .remove(0);
        let proof = Proof {
            amount: cashu_proof.amount.to_u64(),
            keyset_id: cashu_proof.keyset_id.into(),
            secret: cashu_proof.secret,
            c: cashu_proof.c,
            witness: cashu_proof
                .witness
                .map(Witness::try_from)
                .transpose()
                .expect("convert"),
            dleq: cashu_proof.dleq,
            p2pk_e: cashu_proof.p2pk_e,
        };
        let bytes = serde_json::to_vec(&proof).expect("serialize");
        let deserialized: cashu::Proof = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(deserialized.secret, proof.secret);
    }

    /// A witness-carrying proof must still read back as a `cashu::Proof`;
    /// `proof_json_wire_compat` only ever sees `witness: None`
    #[test]
    fn proof_with_witness_json_wire_compat() {
        let keyset = core_tests::generate_random_ecash_keyset().1;
        let mut cashu_proof =
            core_tests::generate_random_ecash_proofs(&keyset, &[cashu::Amount::from(1u64)])
                .remove(0);
        cashu_proof.witness = Some(cashu::Witness::HTLCWitness(cashu::HTLCWitness {
            preimage: String::from("0f1e2d3c"),
            signatures: Some(vec![random_signature().to_string()]),
        }));

        let proof = Proof::try_from(cashu_proof.clone()).expect("convert");
        let bytes = serde_json::to_vec(&proof).expect("serialize");
        let deserialized: cashu::Proof = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(deserialized, cashu_proof);
        assert_eq!(Proof::try_from(deserialized).expect("convert"), proof);
    }

    #[test]
    fn keyset_json_wire_compat() {
        let mint_keyset = core_tests::generate_random_ecash_keyset().1;
        let cashu_keyset = core::keys::to_keyset(&mint_keyset, Some(true));
        let keyset = KeySet {
            id: cashu_keyset.id,
            unit: cashu_keyset.unit,
            active: cashu_keyset.active,
            keys: cashu_keyset.keys,
            input_fee_ppk: cashu_keyset.input_fee_ppk,
            final_expiry: cashu_keyset.final_expiry,
        };
        let bytes = serde_json::to_vec(&keyset).expect("serialize");
        let deserialized: cashu::KeySet = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(Id::from(deserialized.id), keyset.id);
    }

    /// `MintKeySet` holds the mint's secret keys and never goes on a wire, so it no
    /// longer mirrors cashu's JSON shape (bare secrets, not `{public_key, secret_key}`
    /// pairs). What must still hold is that the conversions lose no key material and
    /// that the public keys cashu derives are the ones we would derive ourselves.
    #[test]
    fn mintkeyset_cashu_conversions_round_trip() {
        let mint_keyset = core_tests::generate_random_ecash_keyset().1;
        assert!(!mint_keyset.keys.is_empty(), "fixture has keys");

        let cashu_keyset = cashu::MintKeySet::from(mint_keyset.clone());
        for (amount, secret) in mint_keyset.keys.iter() {
            let pair = cashu_keyset
                .keys
                .get(&cashu::Amount::from(*amount))
                .expect("keys for amount");
            assert_eq!(*pair.secret_key.deref(), *secret);
            assert_eq!(
                pair.public_key,
                public_key_secp2cashu(&secret.public_key(secp::global::SECP256K1))
            );
        }

        let back = MintKeySet::try_from(cashu_keyset).expect("convert");
        assert_eq!(back, mint_keyset);

        let bytes = serde_json::to_vec(&mint_keyset).expect("serialize");
        let deserialized: MintKeySet = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(deserialized, mint_keyset);
    }

    /// `y` and `total_amount` must agree with cashu's, since the mint is the one
    /// checking both
    #[test]
    fn proof_utilities_match_cashu() {
        let keyset = core_tests::generate_random_ecash_keyset().1;
        let cashu_proofs = core_tests::generate_random_ecash_proofs(
            &keyset,
            &[cashu::Amount::from(1u64), cashu::Amount::from(8u64)],
        );
        let proofs: Proofs = cashu_proofs
            .iter()
            .cloned()
            .map(Proof::try_from)
            .collect::<Result<_>>()
            .expect("convert");
        for (proof, expected) in proofs.iter().zip(cashu_proofs.iter()) {
            assert_eq!(proof.y().unwrap(), expected.y().unwrap());
        }
        assert_eq!(proofs.ys().unwrap().len(), 2);
        assert_eq!(proofs.total_amount().unwrap(), 9u64);
        assert_eq!(
            proofs.total_amount().unwrap(),
            cashu::nut00::ProofsMethods::total_amount(&cashu_proofs)
                .unwrap()
                .to_u64()
        );
        assert_eq!(Proofs::new().total_amount().unwrap(), 0);
    }

    #[test]
    fn cashu_conversions_round_trip() {
        let keyset = core_tests::generate_random_ecash_keyset().1;
        let c_proof =
            core_tests::generate_random_ecash_proofs(&keyset, &[cashu::Amount::from(1u64)])
                .remove(0);
        let proof = Proof::try_from(c_proof.clone()).unwrap();
        let c_c_proof = cashu::Proof::from(proof.clone());
        assert_eq!(c_c_proof, c_proof);
        let e_info = KeySetInfo {
            id: keyset.id,
            unit: keyset.unit,
            active: true,
            input_fee_ppk: keyset.input_fee_ppk,
            final_expiry: keyset.final_expiry,
        };
        let c_info = cashu::KeySetInfo::from(e_info.clone());
        let e_info2 = KeySetInfo::try_from(c_info.clone()).unwrap();
        assert_eq!(e_info2, e_info);
    }

    #[test]
    fn keyset_conversion_round_trips() {
        let original = KeySet::from(core_tests::generate_random_ecash_keyset().1);
        let copy = KeySet::try_from(cashu::KeySet::from(original.clone())).expect("convert");
        assert_eq!(copy, original);
    }

    #[test]
    fn mint_keyset_info_conversion_round_trips() {
        let original = core_tests::generate_random_ecash_keyset().0;
        let copy =
            MintKeySetInfo::try_from(cdk_common::mint::MintKeySetInfo::from(original.clone()))
                .expect("convert");
        assert_eq!(copy, original);
    }

    fn currency_unit_fixtures() -> Vec<&'static str> {
        vec!["sat", "msat", "usd", "eur", "crs", "csat"]
    }

    #[test]
    fn currency_unit_new_normalizes_case_and_checks_length() {
        assert_eq!(
            CurrencyUnit::new("SAT").expect("3 chars").to_string(),
            "sat"
        );
        assert_eq!(
            CurrencyUnit::new("MsAt").expect("4 chars").to_string(),
            "msat"
        );
        assert_eq!(
            CurrencyUnit::from_str("EUR").expect("parse"),
            CurrencyUnit::new("eur").expect("new")
        );

        for s in ["", "s", "sa", "msats", "bitcoin"] {
            assert!(CurrencyUnit::new(s).is_err(), "should refuse {s:?}");
            assert!(CurrencyUnit::from_str(s).is_err(), "should refuse {s:?}");
        }
    }

    /// A unit with no entry has no scale to convert by, and must stay `None` rather than
    /// fall back to zero -- a wrong scale is a valuation off by a power of ten.
    #[test]
    fn currency_unit_decimals_cover_the_known_units() {
        for (s, expected) in [
            ("btc", Some(8)),
            ("sat", Some(0)),
            ("msat", Some(0)),
            ("usd", Some(2)),
            ("eur", Some(2)),
            ("crs", None),
            ("csat", None),
        ] {
            let unit = CurrencyUnit::new(s).expect("new");
            assert_eq!(unit.decimals(), expected, "{s}");
            // case is normalized away before the lookup
            assert_eq!(
                CurrencyUnit::new(&s.to_uppercase())
                    .expect("new")
                    .decimals(),
                expected,
                "{s}"
            );
        }
        assert_eq!(DEFAULT_CURRENCY_UNIT.decimals(), Some(0));
    }

    #[test]
    fn currency_unit_default_impl_matches_the_constant_and_cashu() {
        assert_eq!(CurrencyUnit::default(), DEFAULT_CURRENCY_UNIT);
        assert_eq!(
            cashu::CurrencyUnit::from(CurrencyUnit::default()),
            cashu::CurrencyUnit::default()
        );
        // a payload written before a `unit` field existed must still parse
        #[derive(serde::Deserialize)]
        struct Legacy {
            amount: u64,
            #[serde(default)]
            unit: CurrencyUnit,
        }
        let parsed: Legacy = serde_json::from_str(r#"{"amount":42}"#).expect("deserialize");
        assert_eq!(parsed.amount, 42);
        assert_eq!(parsed.unit, DEFAULT_CURRENCY_UNIT);
    }

    #[test]
    fn currency_unit_default_is_sat() {
        assert_eq!(
            DEFAULT_CURRENCY_UNIT,
            CurrencyUnit::new("sat").expect("new")
        );
        assert_eq!(DEFAULT_CURRENCY_UNIT.to_string(), "sat");
        assert_eq!(
            cashu::CurrencyUnit::from(DEFAULT_CURRENCY_UNIT),
            cashu::CurrencyUnit::Sat
        );
    }

    /// units arrive from the wire, so a non-ascii string must be an error, not a panic
    #[test]
    fn currency_unit_refuses_non_ascii() {
        for s in ["éur", "€ur", "日本円"] {
            assert!(CurrencyUnit::new(s).is_err(), "should refuse {s:?}");
        }
    }

    #[test]
    fn currency_unit_display_round_trips_from_str() {
        for s in currency_unit_fixtures() {
            let unit = CurrencyUnit::from_str(s).expect("parse");
            assert_eq!(unit.to_string(), s);
            assert_eq!(
                CurrencyUnit::from_str(&unit.to_string()).expect("reparse"),
                unit
            );
        }
    }

    #[test]
    fn currency_unit_json_wire_compat() {
        for s in currency_unit_fixtures() {
            let unit = CurrencyUnit::from_str(s).expect("parse");

            let bytes = serde_json::to_vec(&unit).expect("serialize");
            assert_eq!(bytes, format!("\"{s}\"").into_bytes());

            let deserialized: cashu::CurrencyUnit =
                serde_json::from_slice(&bytes).expect("deserialize");
            assert_eq!(deserialized, cashu::CurrencyUnit::from(unit));
            assert_eq!(bytes, serde_json::to_vec(&deserialized).expect("serialize"));

            let back: CurrencyUnit = serde_json::from_slice(&bytes).expect("deserialize");
            assert_eq!(back, unit);
        }
    }

    #[test]
    fn currency_unit_cashu_conversions_round_trip() {
        let cashu_units = vec![
            cashu::CurrencyUnit::Sat,
            cashu::CurrencyUnit::Msat,
            cashu::CurrencyUnit::Usd,
            cashu::CurrencyUnit::Eur,
            cashu::CurrencyUnit::Custom(String::from("csat")),
        ];
        for cashu_unit in cashu_units {
            let unit = CurrencyUnit::try_from(cashu_unit.clone()).expect("convert");
            assert_eq!(unit.to_string(), cashu_unit.to_string());
            assert_eq!(cashu::CurrencyUnit::from(unit), cashu_unit);
        }

        for s in currency_unit_fixtures() {
            let unit = CurrencyUnit::from_str(s).expect("parse");
            let cashu_unit = cashu::CurrencyUnit::from(unit);
            assert_eq!(cashu_unit, cashu::CurrencyUnit::from_str(s).expect("parse"));
            assert_eq!(CurrencyUnit::try_from(cashu_unit).expect("convert"), unit);
        }
    }

    /// cashu's `Custom` variant accepts any string, so the mint can legitimately put a unit
    /// on the wire that our fixed-width type cannot hold: we must refuse it, never panic
    /// and never silently truncate it
    #[test]
    fn currency_unit_deserialize_refuses_units_cashu_accepts() {
        for s in ["", "b", "bi", "bitcoin", "日本円", "éur", "s\u{1}t"] {
            let cashu_unit = cashu::CurrencyUnit::Custom(String::from(s));
            let bytes = serde_json::to_vec(&cashu_unit).expect("serialize");

            // cashu happily round-trips it
            let back: cashu::CurrencyUnit = serde_json::from_slice(&bytes).expect("deserialize");
            assert_eq!(back, cashu_unit, "cashu accepts {s:?}");

            assert!(
                serde_json::from_slice::<CurrencyUnit>(&bytes).is_err(),
                "should refuse {s:?}"
            );
            assert!(CurrencyUnit::try_from(cashu_unit).is_err(), "refuse {s:?}");
        }
    }

    /// cashu trims and lowercases on the way out, so these reach us as units we can hold
    #[test]
    fn currency_unit_deserialize_accepts_cashu_normalized_customs() {
        for (custom, expected) in [(" CSAT ", "csat"), ("CRS", "crs"), ("\tcsat\n", "csat")] {
            let cashu_unit = cashu::CurrencyUnit::Custom(String::from(custom));
            let bytes = serde_json::to_vec(&cashu_unit).expect("serialize");
            assert_eq!(bytes, format!("\"{expected}\"").into_bytes());

            let unit: CurrencyUnit = serde_json::from_slice(&bytes).expect("deserialize");
            assert_eq!(unit, CurrencyUnit::new(expected).expect("new"));
        }
    }

    /// a malformed payload must be a deserialization error, not a panic
    #[test]
    fn currency_unit_deserialize_refuses_non_strings() {
        for json in [
            "123",
            "null",
            "true",
            r#"["s","a","t"]"#,
            r#"{"unit":"sat"}"#,
        ] {
            assert!(
                serde_json::from_str::<CurrencyUnit>(json).is_err(),
                "should refuse {json}"
            );
        }
    }

    /// whatever we emit, cashu must read back as the same unit
    #[test]
    fn currency_unit_serialize_is_readable_by_cashu() {
        for s in currency_unit_fixtures() {
            let unit = CurrencyUnit::from_str(s).expect("parse");
            let bytes = serde_json::to_vec(&unit).expect("serialize");

            let cashu_unit: cashu::CurrencyUnit =
                serde_json::from_slice(&bytes).expect("cashu deserialize");
            assert_eq!(cashu_unit, cashu::CurrencyUnit::from(unit), "{s:?}");
            assert_eq!(cashu_unit.to_string(), unit.to_string(), "{s:?}");
            assert!(
                !bytes.contains(&0),
                "{s:?} leaks its padding onto the wire: {}",
                String::from_utf8_lossy(&bytes)
            );
        }
    }

    #[test]
    fn currency_unit_refuses_unrepresentable_cashu_units() {
        assert!(CurrencyUnit::try_from(cashu::CurrencyUnit::Auth).is_err());
        assert!(
            CurrencyUnit::try_from(cashu::CurrencyUnit::Custom(String::from("bitcoin"))).is_err()
        );
    }

    #[test]
    fn keyset_info_json_wire_compat() {
        let (_, mint_keyset) = core_tests::generate_random_ecash_keyset();
        let keyset_info = KeySetInfo {
            id: mint_keyset.id,
            unit: mint_keyset.unit,
            active: true,
            input_fee_ppk: mint_keyset.input_fee_ppk,
            final_expiry: mint_keyset.final_expiry,
        };
        let bytes = serde_json::to_vec(&keyset_info).expect("serialize");
        let deserialized: cashu::KeySetInfo = serde_json::from_slice(&bytes).expect("deserialize");
        assert_eq!(Id::from(deserialized.id), keyset_info.id);
    }
}
