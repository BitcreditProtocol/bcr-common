// ----- standard library imports
// ----- extra library imports
use bitcoin::{bip32 as btc32, secp256k1 as secp};
use cashu::nut02 as cdk02;
use rand::RngCore;
// ----- local imports
use crate::{
    core::{BillId, NodeId, generate_random_keypair},
    ecash,
};

// ----- end imports

pub fn random_bill_id() -> BillId {
    let keypair = generate_random_keypair();
    BillId::new(keypair.public_key(), bitcoin::Network::Testnet)
}

pub fn random_node_id() -> NodeId {
    let keypair = generate_random_keypair();
    NodeId::new(keypair.public_key(), bitcoin::Network::Testnet)
}

pub fn node_id_from_pub_key(pub_key: secp::PublicKey) -> NodeId {
    NodeId::new(pub_key, bitcoin::Network::Testnet)
}

pub fn generate_random_ecash_keyset() -> (ecash::MintKeySetInfo, ecash::MintKeySet) {
    let path = btc32::DerivationPath::master();
    let mut random_seed = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut random_seed);
    let amounts = (0..10).map(|i| 2u64.pow(i)).collect::<Vec<u64>>();
    let set = cashu::MintKeySet::generate_from_seed(
        secp::global::SECP256K1,
        &random_seed,
        &amounts,
        cashu::CurrencyUnit::Sat,
        path.clone(),
        0,
        None,
        cdk02::KeySetVersion::Version01,
    );
    let info = ecash::MintKeySetInfo {
        id: set.id.into(),
        active: true,
        unit: ecash::DEFAULT_CURRENCY_UNIT,
        amounts,
        valid_from: 0,
        final_expiry: None,
        derivation_path_index: None,
        derivation_path: path,
        input_fee_ppk: 0,
    };
    (info, set.try_into().unwrap())
}

pub fn generate_random_ecash_proofs(
    keyset: &ecash::MintKeySet,
    amounts: &[cashu::Amount],
) -> Vec<cashu::Proof> {
    let mut proofs: Vec<cashu::Proof> = Vec::new();
    for amount in amounts {
        let secp_sk = keyset.keys.get(&amount.to_u64()).expect("keys for amount");
        let secret = cashu::secret::Secret::new(rand::random::<u64>().to_string());
        let (b_, r) =
            cashu::dhke::blind_message(secret.as_bytes(), None).expect("cdk_dhke::blind_message");
        let sk = cashu::SecretKey::from(*secp_sk);
        let c_ = cashu::dhke::sign_message(&sk, &b_).expect("cdk_dhke::sign_message");
        let pk = cashu::PublicKey::from(secp_sk.public_key(secp::global::SECP256K1));
        let c = cashu::dhke::unblind_message(&c_, &r, &pk).expect("unblind_message");
        proofs.push(cashu::Proof::new(*amount, keyset.id.into(), secret, c));
    }
    proofs
}

pub fn generate_random_ecash_blindedmessages(
    kid: cashu::Id,
    amounts: &[cashu::Amount],
) -> Vec<(
    cashu::BlindedMessage,
    cashu::secret::Secret,
    cashu::SecretKey,
)> {
    let mut blinds: Vec<(
        cashu::BlindedMessage,
        cashu::secret::Secret,
        cashu::SecretKey,
    )> = Vec::new();
    for amount in amounts {
        let secret = cashu::secret::Secret::new(rand::random::<u64>().to_string());
        let (b_, r) =
            cashu::dhke::blind_message(secret.as_bytes(), None).expect("cdk_dhke::blind_message");
        blinds.push((cashu::BlindedMessage::new(*amount, kid, b_), secret, r));
    }
    blinds
}

pub fn generate_ecash_signatures(
    keyset: &ecash::MintKeySet,
    amounts: &[cashu::Amount],
) -> Vec<cashu::BlindSignature> {
    let a_pk = cashu::PublicKey::from_hex(
        "0244e4420934530b2bdf5161f4c88b3c4f923db158741da51f3bb22b579495862e",
    )
    .unwrap();
    let mut signatures: Vec<cashu::BlindSignature> = Vec::new();
    for amount in amounts {
        signatures.push(cashu::BlindSignature {
            keyset_id: keyset.id.into(),
            amount: *amount,
            c: a_pk,
            dleq: None,
        });
    }
    signatures
}
