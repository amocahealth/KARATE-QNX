/// Healthy fast cycles required before Warning returns to Normal.
pub const GOOD_CYCLES_TO_CLEAR_WARNING: u32 = 10;

/// Latched operating state. Failsafe stays until an operator reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum RunState {
    Normal = 0,
    Warning = 1,
    Failsafe = 2,
}

impl RunState {
    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Normal),
            1 => Some(Self::Warning),
            2 => Some(Self::Failsafe),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Warning => "Warning",
            Self::Failsafe => "Failsafe",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stimulus {
    GoodCycle,
    LatencyWarn,
    DeadlineMiss,
    SensorInvalid,
    CriticalAnomaly,
    OperatorReset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    state: RunState,
    good_streak: u32,
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

impl Machine {
    pub fn new() -> Self {
        Self {
            state: RunState::Normal,
            good_streak: 0,
        }
    }

    pub fn state(&self) -> RunState {
        self.state
    }

    pub fn good_streak(&self) -> u32 {
        self.good_streak
    }

    pub fn apply(&mut self, stimulus: Stimulus) -> RunState {
        match self.state {
            RunState::Failsafe => {
                if stimulus == Stimulus::OperatorReset {
                    self.state = RunState::Normal;
                    self.good_streak = 0;
                }
            }
            RunState::Normal => match stimulus {
                Stimulus::GoodCycle | Stimulus::OperatorReset => {}
                Stimulus::LatencyWarn => {
                    self.state = RunState::Warning;
                    self.good_streak = 0;
                }
                Stimulus::DeadlineMiss | Stimulus::SensorInvalid | Stimulus::CriticalAnomaly => {
                    self.state = RunState::Failsafe;
                    self.good_streak = 0;
                }
            },
            RunState::Warning => match stimulus {
                Stimulus::GoodCycle => {
                    self.good_streak = self.good_streak.saturating_add(1);
                    if self.good_streak >= GOOD_CYCLES_TO_CLEAR_WARNING {
                        self.state = RunState::Normal;
                        self.good_streak = 0;
                    }
                }
                Stimulus::LatencyWarn => {
                    self.good_streak = 0;
                }
                Stimulus::DeadlineMiss | Stimulus::SensorInvalid | Stimulus::CriticalAnomaly => {
                    self.state = RunState::Failsafe;
                    self.good_streak = 0;
                }
                Stimulus::OperatorReset => {
                    self.state = RunState::Normal;
                    self.good_streak = 0;
                }
            },
        }
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_transitions() {
        let mut machine = Machine::new();
        assert_eq!(machine.apply(Stimulus::GoodCycle), RunState::Normal);
        assert_eq!(machine.apply(Stimulus::OperatorReset), RunState::Normal);
        assert_eq!(machine.apply(Stimulus::LatencyWarn), RunState::Warning);
        machine = Machine::new();
        assert_eq!(machine.apply(Stimulus::DeadlineMiss), RunState::Failsafe);
        machine = Machine::new();
        assert_eq!(machine.apply(Stimulus::SensorInvalid), RunState::Failsafe);
        machine = Machine::new();
        assert_eq!(machine.apply(Stimulus::CriticalAnomaly), RunState::Failsafe);
    }

    #[test]
    fn warning_recovers_after_ten_good_cycles_and_resets_streak() {
        let mut machine = Machine::new();
        machine.apply(Stimulus::LatencyWarn);
        for _ in 0..9 {
            assert_eq!(machine.apply(Stimulus::GoodCycle), RunState::Warning);
        }
        assert_eq!(machine.good_streak(), 9);
        machine.apply(Stimulus::LatencyWarn);
        assert_eq!(machine.state(), RunState::Warning);
        assert_eq!(machine.good_streak(), 0);
        for _ in 0..9 {
            machine.apply(Stimulus::GoodCycle);
        }
        assert_eq!(machine.apply(Stimulus::GoodCycle), RunState::Normal);
        assert_eq!(machine.good_streak(), 0);
    }

    #[test]
    fn warning_escalates_and_can_be_reset() {
        let mut machine = Machine::new();
        machine.apply(Stimulus::LatencyWarn);
        assert_eq!(machine.apply(Stimulus::DeadlineMiss), RunState::Failsafe);

        machine = Machine::new();
        machine.apply(Stimulus::LatencyWarn);
        assert_eq!(machine.apply(Stimulus::SensorInvalid), RunState::Failsafe);

        machine = Machine::new();
        machine.apply(Stimulus::LatencyWarn);
        assert_eq!(machine.apply(Stimulus::CriticalAnomaly), RunState::Failsafe);

        machine = Machine::new();
        machine.apply(Stimulus::LatencyWarn);
        assert_eq!(machine.apply(Stimulus::OperatorReset), RunState::Normal);
    }

    #[test]
    fn failsafe_is_latched_until_operator_reset() {
        let mut machine = Machine::new();
        machine.apply(Stimulus::DeadlineMiss);
        for stimulus in [
            Stimulus::GoodCycle,
            Stimulus::LatencyWarn,
            Stimulus::DeadlineMiss,
            Stimulus::SensorInvalid,
            Stimulus::CriticalAnomaly,
        ] {
            assert_eq!(machine.apply(stimulus), RunState::Failsafe);
        }
        assert_eq!(machine.apply(Stimulus::OperatorReset), RunState::Normal);
        assert_eq!(machine.apply(Stimulus::GoodCycle), RunState::Normal);
    }
}
