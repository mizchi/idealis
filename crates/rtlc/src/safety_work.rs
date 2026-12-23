use std::sync::atomic::{AtomicU64, Ordering};

/// What a worker borrows at a time, so that it counts most of its work alone.
pub(crate) const WORK_BLOCK: u64 = 4096;

/// The work that the workers of one round may spend together. A worker keeps
/// what it has borrowed: another one can be refused while some of it is left.
pub(crate) struct WorkBudget {
    maximum: u64,
    lent: AtomicU64,
}

impl WorkBudget {
    pub fn new(maximum: u64) -> Self {
        Self {
            maximum,
            lent: AtomicU64::new(0),
        }
    }
    /// Lends at least `count` if that much is left, and otherwise the rest.
    pub fn borrow(&self, count: u64) -> u64 {
        let requested = count.max(WORK_BLOCK);
        let mut lent = self.lent.load(Ordering::Relaxed);
        loop {
            let grant = requested.min(self.maximum - lent);
            match self.lent.compare_exchange_weak(
                lent,
                lent + grant,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return grant,
                Err(actual) => lent = actual,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{WORK_BLOCK, WorkBudget};

    #[test]
    fn a_small_request_borrows_a_block_and_a_large_one_exactly_its_size() {
        let budget = WorkBudget::new(3 * WORK_BLOCK);
        assert_eq!(budget.borrow(1), WORK_BLOCK);
        assert_eq!(budget.borrow(WORK_BLOCK + 1), WORK_BLOCK + 1);
        assert_eq!(budget.borrow(1), WORK_BLOCK - 1);
        assert_eq!(budget.borrow(1), 0);
        assert_eq!(budget.borrow(u64::MAX), 0);
    }

    #[test]
    fn concurrent_workers_borrow_exactly_the_budget() {
        for maximum in [0, 1, 4095, 4096, 4097, 1_000_003, 4_295_067_299] {
            let budget = WorkBudget::new(maximum);
            let count = maximum / 500;
            let lent: u64 = std::thread::scope(|scope| {
                let handles: Vec<_> = (0..8)
                    .map(|_| {
                        scope.spawn(|| {
                            let mut lent = 0;
                            loop {
                                let grant = budget.borrow(count);
                                lent += grant;
                                if grant == 0 {
                                    return lent;
                                }
                            }
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| handle.join().unwrap())
                    .sum()
            });
            assert_eq!(lent, maximum);
        }
    }
}
