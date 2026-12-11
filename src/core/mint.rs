// ----- standard library imports
use std::cmp::Reverse;
// ----- extra library imports
use bitcoin::{
    hashes::{Hash, sha256::Hash as Sha256Hash},
    secp256k1 as secp,
};
// ----- local imports

// ----- end imports

pub fn issued<T>(committed: &[T], amount: impl Fn(&T) -> u64, received: u64) -> Vec<&T> {
    let mut order: Vec<usize> = (0..committed.len()).collect();
    order.sort_by_key(|&i| Reverse(amount(&committed[i])));
    let mut left = received;
    order.retain(|&i| {
        left.checked_sub(amount(&committed[i]))
            .map(|rest| left = rest)
            .is_some()
    });
    order.sort_unstable();
    order.into_iter().map(|i| &committed[i]).collect()
}

pub fn quote_id(wallet_key: &secp::PublicKey) -> uuid::Uuid {
    let digest = Sha256Hash::hash(&wallet_key.serialize());
    let mut id = [0u8; 16];
    id.copy_from_slice(&digest.as_byte_array()[..16]);
    uuid::Uuid::from_bytes(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(issued: Vec<&u64>) -> u64 {
        issued.into_iter().sum()
    }

    #[test]
    fn one_blind_per_denomination_issues_the_received_amount() {
        let committed: Vec<u64> = (0..50).map(|i| 1 << i).collect();
        let half_supply = 10_500_000 * 100_000_000;
        for received in [0, 1, 546, 123_456_789, half_supply, (1 << 50) - 1] {
            assert_eq!(total(issued(&committed, |a| *a, received)), received);
        }
        assert_eq!(total(issued(&committed, |a| *a, 1 << 50)), (1 << 50) - 1);
    }

    #[test]
    fn fixed_split_is_issued_whole_in_committed_order_once_covered() {
        let committed = [2, 8, 2, 1];
        assert_eq!(issued(&committed, |a| *a, 13), [&2, &8, &2, &1]);
        assert_eq!(issued(&committed, |a| *a, 99), [&2, &8, &2, &1]);
        assert_eq!(issued(&committed, |a| *a, 12), [&2, &8, &2]);
        assert_eq!(issued(&committed, |a| *a, 10), [&2, &8]);
        assert!(issued(&committed, |a| *a, 0).is_empty());
    }

    #[test]
    fn quote_id_commits_to_the_wallet_key() {
        let key = crate::core::generate_random_keypair().public_key();
        let other = crate::core::generate_random_keypair().public_key();
        assert_eq!(quote_id(&key), quote_id(&key));
        assert_ne!(quote_id(&key), quote_id(&other));
    }
}
