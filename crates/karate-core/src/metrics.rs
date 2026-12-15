use crate::deadline::TimingClass;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LatencyStats {
    min_cycles: u64,
    max_cycles: u64,
    sum_cycles: u128,
    samples: u64,
    misses: u64,
}

impl LatencyStats {
    pub fn record(&mut self, elapsed_cycles: u64, class: TimingClass) {
        if self.samples == 0 || elapsed_cycles < self.min_cycles {
            self.min_cycles = elapsed_cycles;
        }
        if elapsed_cycles > self.max_cycles {
            self.max_cycles = elapsed_cycles;
        }
        self.sum_cycles = self.sum_cycles.saturating_add(u128::from(elapsed_cycles));
        self.samples = self.samples.saturating_add(1);
        if class == TimingClass::Miss {
            self.misses = self.misses.saturating_add(1);
        }
    }

    pub fn min_cycles(&self) -> u64 {
        self.min_cycles
    }

    pub fn max_cycles(&self) -> u64 {
        self.max_cycles
    }

    pub fn avg_cycles(&self) -> u64 {
        if self.samples == 0 {
            0
        } else {
            (self.sum_cycles / u128::from(self.samples)) as u64
        }
    }

    pub fn cycles(&self) -> u64 {
        self.samples
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }
}

pub fn cycles_to_ns(cycles: u64, cycles_per_sec: u64) -> u64 {
    if cycles_per_sec == 0 {
        return 0;
    }
    ((u128::from(cycles) * 1_000_000_000) / u128::from(cycles_per_sec)) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_min_avg_max_and_misses() {
        let mut stats = LatencyStats::default();
        assert_eq!(stats.avg_cycles(), 0);
        stats.record(30, TimingClass::Ok);
        stats.record(10, TimingClass::Warn);
        stats.record(50, TimingClass::Miss);
        assert_eq!(stats.min_cycles(), 10);
        assert_eq!(stats.max_cycles(), 50);
        assert_eq!(stats.avg_cycles(), 30);
        assert_eq!(stats.cycles(), 3);
        assert_eq!(stats.misses(), 1);
    }

    #[test]
    fn converts_cycles_without_overflow() {
        assert_eq!(cycles_to_ns(0, 1_000_000_000), 0);
        assert_eq!(cycles_to_ns(1_000_000_000, 1_000_000_000), 1_000_000_000);
        assert_eq!(cycles_to_ns(2_000_000, 1_000_000_000), 2_000_000);
        assert_eq!(cycles_to_ns(10, 0), 0);
    }
}
