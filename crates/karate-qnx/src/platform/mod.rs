use std::process::ExitCode;

use karate_core::{Engine, FaultKind, ProfileId};

pub mod host;
mod ui;

#[cfg(target_os = "nto")]
pub mod nto;

pub const HOST_CPS: u64 = 1_000_000_000;
pub const HOST_STEP_CYCLES: u64 = 50_000;
pub const DEMO_FAULT_CYCLE: u64 = 200;

/// One fast cycle. `clock` is sampled around the profile step.
/// An armed stall spins until the clock moves past the miss budget.
pub fn run_cycle<P, C>(engine: &mut Engine<P>, clock: &mut C) -> karate_core::SharedSnap
where
    P: karate_core::DeviceProfile,
    C: FnMut() -> u64,
{
    engine.apply_pending();
    let start = clock();
    if engine.take_stall() {
        let limit = engine.budget().miss_cycles;
        while clock().wrapping_sub(start) <= limit {
            core::hint::spin_loop();
        }
    } else if engine.take_warn() {
        let limit = engine.budget().warn_cycles;
        while clock().wrapping_sub(start) <= limit {
            core::hint::spin_loop();
        }
    }
    engine.work_fast();
    let elapsed = clock().wrapping_sub(start);
    engine.account(elapsed)
}

pub fn fault_cycle(cycles: u64) -> u64 {
    DEMO_FAULT_CYCLE.min(cycles.saturating_sub(1))
}

pub fn expect_fault_outcome(
    profile: ProfileId,
    fault: Option<FaultKind>,
    misses: u64,
    state: karate_core::RunState,
) -> bool {
    match fault {
        None => misses == 0 && state == karate_core::RunState::Normal,
        Some(FaultKind::Stall) => misses >= 1 && state == karate_core::RunState::Failsafe,
        Some(FaultKind::Sensor) => state == karate_core::RunState::Failsafe,
        Some(FaultKind::Occlusion) if profile == ProfileId::Infusion => {
            state == karate_core::RunState::Failsafe
        }
        Some(FaultKind::Occlusion) => misses == 0 && state == karate_core::RunState::Normal,
        Some(FaultKind::Arrhythmia) if profile == ProfileId::Pacemaker => {
            state == karate_core::RunState::Failsafe
        }
        Some(FaultKind::Arrhythmia) => misses == 0 && state == karate_core::RunState::Normal,
        Some(FaultKind::Overpressure) if profile == ProfileId::Ventilator => {
            state == karate_core::RunState::Failsafe
        }
        Some(FaultKind::Overpressure) => misses == 0 && state == karate_core::RunState::Normal,
        Some(FaultKind::Force) if profile == ProfileId::Surgical => {
            state == karate_core::RunState::Failsafe
        }
        Some(FaultKind::Force) => misses == 0 && state == karate_core::RunState::Normal,
        Some(FaultKind::Motion) if profile == ProfileId::Surgical => {
            state == karate_core::RunState::Failsafe
        }
        Some(FaultKind::Motion) => misses == 0 && state == karate_core::RunState::Normal,
        Some(FaultKind::None) => misses == 0 && state == karate_core::RunState::Normal,
    }
}

pub fn exit_code(ok: bool) -> ExitCode {
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
