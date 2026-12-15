/// Cycles allowed for one fast control cycle.
///
/// A sample is late when it is strictly over a threshold, so a cycle that
/// lands on the warn or miss budget still counts as the lower class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadlineBudget {
    pub warn_cycles: u64,
    pub miss_cycles: u64,
}

impl DeadlineBudget {
    /// Warn at 1 ms and miss at 2 ms of `cycles_per_sec`.
    pub fn from_cycles_per_sec(cycles_per_sec: u64) -> Self {
        let warn_cycles = cycles_per_sec / 1_000;
        let miss_cycles = (cycles_per_sec / 500).max(warn_cycles.saturating_add(1));
        Self {
            warn_cycles,
            miss_cycles,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingClass {
    Ok,
    Warn,
    Miss,
}

pub fn classify(elapsed_cycles: u64, budget: DeadlineBudget) -> TimingClass {
    if elapsed_cycles > budget.miss_cycles {
        TimingClass::Miss
    } else if elapsed_cycles > budget.warn_cycles {
        TimingClass::Warn
    } else {
        TimingClass::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> DeadlineBudget {
        DeadlineBudget::from_cycles_per_sec(1_000_000_000)
    }

    #[test]
    fn budgets_are_one_and_two_milliseconds() {
        let budget = budget();
        assert_eq!(budget.warn_cycles, 1_000_000);
        assert_eq!(budget.miss_cycles, 2_000_000);
    }

    #[test]
    fn boundaries_use_strict_greater_than() {
        let budget = budget();
        assert_eq!(classify(budget.warn_cycles, budget), TimingClass::Ok);
        assert_eq!(classify(budget.warn_cycles + 1, budget), TimingClass::Warn);
        assert_eq!(classify(budget.miss_cycles, budget), TimingClass::Warn);
        assert_eq!(classify(budget.miss_cycles + 1, budget), TimingClass::Miss);
    }
}
