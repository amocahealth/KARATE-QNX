use crate::deadline::{classify, DeadlineBudget, TimingClass};
use crate::machine::{Machine, RunState, Stimulus};
use crate::metrics::{cycles_to_ns, LatencyStats};
use crate::model::{
    format_line, write_line, Anomaly, Command, FaultKind, MetricsBlob, SharedSnap, StatusBlob,
    FAST_PERIOD_NS,
};
use crate::profile::DeviceProfile;

/// One device profile plus the shared deadline and failsafe policy.
pub struct Engine<P> {
    profile: P,
    machine: Machine,
    metrics: LatencyStats,
    budget: DeadlineBudget,
    cycles_per_sec: u64,
    pending: Option<Command>,
    profile_fault: FaultKind,
    stall_armed: bool,
    warn_armed: bool,
    last_anomaly: Anomaly,
}

impl<P: DeviceProfile> Engine<P> {
    pub fn new(profile: P, cycles_per_sec: u64) -> Self {
        Self {
            profile,
            machine: Machine::new(),
            metrics: LatencyStats::default(),
            budget: DeadlineBudget::from_cycles_per_sec(cycles_per_sec),
            cycles_per_sec,
            pending: None,
            profile_fault: FaultKind::None,
            stall_armed: false,
            warn_armed: false,
            last_anomaly: Anomaly::None,
        }
    }

    pub fn state(&self) -> RunState {
        self.machine.state()
    }

    pub fn budget(&self) -> DeadlineBudget {
        self.budget
    }

    pub fn misses(&self) -> u64 {
        self.metrics.misses()
    }

    pub fn good_streak(&self) -> u32 {
        self.machine.good_streak()
    }

    pub fn post(&mut self, command: Command) {
        self.pending = Some(command);
    }

    pub fn arm_fault(&mut self, fault: FaultKind) {
        match fault {
            FaultKind::None => {}
            FaultKind::Stall => self.stall_armed = true,
            other => self.profile_fault = other,
        }
    }

    /// Logical fast cycle. The caller supplies the measured elapsed cycles.
    /// A stall armed for the platform loop is left armed; [`Self::take_stall`]
    /// is how the runtime spends it inside the measured window.
    pub fn step(&mut self, elapsed_cycles: u64) -> SharedSnap {
        self.apply_pending();
        self.work_fast();
        self.account(elapsed_cycles)
    }

    pub fn apply_pending(&mut self) {
        let Some(command) = self.pending.take() else {
            return;
        };
        match command {
            Command::Setpoint(value) => {
                self.profile.set_setpoint(value);
            }
            Command::Fault(fault) => self.arm_fault(fault),
            Command::LatencyWarn => self.warn_armed = true,
            Command::Reset => self.reset(),
        }
    }

    pub fn take_stall(&mut self) -> bool {
        let armed = self.stall_armed;
        self.stall_armed = false;
        armed
    }

    /// One-shot late cycle. The runtime spends it inside the measured window,
    /// the same way as [`Self::take_stall`].
    pub fn take_warn(&mut self) -> bool {
        let armed = self.warn_armed;
        self.warn_armed = false;
        armed
    }

    pub fn work_fast(&mut self) {
        let fault = self.profile_fault;
        self.profile_fault = FaultKind::None;
        self.last_anomaly = self.profile.on_fast(fault, FAST_PERIOD_NS);
    }

    pub fn on_slow(&mut self) -> SharedSnap {
        self.profile.on_slow();
        self.snapshot()
    }

    pub fn account(&mut self, elapsed_cycles: u64) -> SharedSnap {
        let class = classify(elapsed_cycles, self.budget);
        let stimulus = stimulus_from(class, self.last_anomaly);
        self.machine.apply(stimulus);
        if self.machine.state() == RunState::Failsafe {
            self.profile.enter_failsafe();
        }
        self.metrics.record(elapsed_cycles, class);
        self.snapshot()
    }

    pub fn reset(&mut self) {
        self.machine.apply(Stimulus::OperatorReset);
        self.profile.exit_failsafe();
        self.stall_armed = false;
        self.warn_armed = false;
        self.profile_fault = FaultKind::None;
    }

    pub fn snapshot(&self) -> SharedSnap {
        let min_ns = cycles_to_ns(self.metrics.min_cycles(), self.cycles_per_sec);
        let avg_ns = cycles_to_ns(self.metrics.avg_cycles(), self.cycles_per_sec);
        let max_ns = cycles_to_ns(self.metrics.max_cycles(), self.cycles_per_sec);
        let mut sample = crate::model::SampleBlob::zero();
        self.profile.fill_sample(&mut sample);
        let state = self.machine.state() as u32;
        let profile = self.profile.id() as u32;
        let status = StatusBlob {
            state,
            profile,
            misses: self.metrics.misses(),
            cycles: self.metrics.cycles(),
            lat_min_ns: min_ns,
            lat_avg_ns: avg_ns,
            lat_max_ns: max_ns,
            alarm: u32::from(self.profile.alarm()),
            sample_valid: u32::from(self.profile.sample_valid()),
        };
        let metrics = MetricsBlob {
            misses: self.metrics.misses(),
            cycles: self.metrics.cycles(),
            lat_min_cycles: self.metrics.min_cycles(),
            lat_avg_cycles: self.metrics.avg_cycles(),
            lat_max_cycles: self.metrics.max_cycles(),
            lat_min_ns: min_ns,
            lat_avg_ns: avg_ns,
            lat_max_ns: max_ns,
            state,
            profile,
        };
        let text = format_line(&status, &self.profile.live_suffix());
        let mut snap = SharedSnap::zero();
        snap.status = status;
        snap.metrics = metrics;
        snap.sample = sample;
        snap.line_len = write_line(&mut snap.line, &text);
        snap
    }
}

fn stimulus_from(class: TimingClass, anomaly: Anomaly) -> Stimulus {
    if class == TimingClass::Miss {
        return Stimulus::DeadlineMiss;
    }
    match anomaly {
        Anomaly::SensorInvalid => Stimulus::SensorInvalid,
        Anomaly::Critical => Stimulus::CriticalAnomaly,
        Anomaly::None => match class {
            TimingClass::Ok => Stimulus::GoodCycle,
            TimingClass::Warn => Stimulus::LatencyWarn,
            TimingClass::Miss => Stimulus::DeadlineMiss,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Command;
    use crate::profile::{InfusionProfile, PacemakerProfile, VitalsProfile};

    fn vitals() -> Engine<VitalsProfile> {
        Engine::new(VitalsProfile::new(), 1_000_000_000)
    }

    #[test]
    fn clean_cycles_stay_normal_with_no_misses() {
        let mut engine = vitals();
        for _ in 0..20 {
            let snap = engine.step(500);
            assert_eq!(snap.status.state, RunState::Normal as u32);
            assert_eq!(snap.status.misses, 0);
        }
        assert!(engine.snapshot().line_str().contains("profile=vitals"));
    }

    #[test]
    fn deadline_miss_latches_failsafe_until_reset() {
        let mut engine = vitals();
        engine.step(500);
        let snap = engine.step(engine.budget().miss_cycles + 1);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.status.misses, 1);
        assert_eq!(snap.status.alarm, 1);
        assert_eq!(snap.status.sample_valid, 0);
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.status.misses, 1);
        engine.post(Command::Reset);
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Normal as u32);
        assert_eq!(snap.status.alarm, 0);
        assert_eq!(snap.status.sample_valid, 1);
    }

    #[test]
    fn warning_clears_after_ten_good_cycles() {
        let mut engine = vitals();
        let snap = engine.step(engine.budget().warn_cycles + 1);
        assert_eq!(snap.status.state, RunState::Warning as u32);
        assert_eq!(snap.status.misses, 0);
        for _ in 0..9 {
            assert_eq!(engine.step(500).status.state, RunState::Warning as u32);
        }
        assert_eq!(engine.step(500).status.state, RunState::Normal as u32);
    }

    #[test]
    fn sensor_fault_and_heart_rate_limit_fail_safe() {
        let mut engine = vitals();
        engine.on_slow();
        engine.post(Command::Fault(FaultKind::Sensor));
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.status.sample_valid, 0);
        assert!(snap.line_str().contains("last_hr=72"));

        let mut engine = vitals();
        engine.step(500);
        engine.post(Command::Setpoint(3_000));
        let snap = engine.step(500);
        assert_eq!(snap.sample.hr_bpm, 30);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert!(snap.line_str().contains("last_hr=72"));
    }

    #[test]
    fn infusion_occlusion_commands_zero_flow() {
        let mut engine = Engine::new(InfusionProfile::new(), 1_000_000_000);
        engine.step(500);
        engine.post(Command::Fault(FaultKind::Occlusion));
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.sample.command_ml_h_x100, 0);
        assert_eq!(snap.sample.occlusion, 1);
        assert!(snap.line_str().contains("cmd_ml_h=0.00"));
        engine.post(Command::Reset);
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Normal as u32);
        assert_eq!(snap.sample.command_ml_h_x100, 2_500);
        assert_eq!(snap.sample.occlusion, 0);
    }

    #[test]
    fn miss_outranks_a_clean_profile_and_critical_outranks_warn() {
        let mut engine = vitals();
        let snap = engine.step(engine.budget().miss_cycles + 8);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);

        let mut engine = vitals();
        engine.post(Command::Setpoint(3_000));
        let snap = engine.step(engine.budget().warn_cycles + 1);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.status.misses, 0);
    }

    #[test]
    fn pacemaker_pause_latches_failsafe_and_ignores_a_later_setpoint() {
        let mut engine = Engine::new(PacemakerProfile::new(), 1_000_000_000);
        engine.post(Command::Fault(FaultKind::Arrhythmia));
        let mut snap = engine.step(500);
        for _ in 0..120 {
            if snap.status.state == RunState::Failsafe as u32 {
                break;
            }
            snap = engine.step(500);
        }
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert!(snap.line_str().contains("paced=60"));
        assert!(snap.line_str().contains("mode=VVI"));
        engine.post(Command::Setpoint(9_000));
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert!(snap.line_str().contains("paced=60"));
        engine.post(Command::Reset);
        let snap = engine.step(500);
        assert_eq!(snap.status.state, RunState::Normal as u32);
        assert!(snap.line_str().contains("paced=70"));
        assert!(snap.line_str().contains("mode=AAI"));
    }
}
