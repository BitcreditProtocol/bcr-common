// ----- standard library imports
use std::cmp::Reverse;
// ----- extra library imports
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
}
