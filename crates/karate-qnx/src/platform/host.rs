use std::io::{self, Write};
use std::process::ExitCode;

use karate_core::{DeviceProfile, Engine, FaultKind, InfusionProfile, ProfileId, VitalsProfile};

use super::{exit_code, expect_fault_outcome, fault_cycle, run_cycle, HOST_CPS, HOST_STEP_CYCLES};
use crate::app::{Opts, CTL_USAGE};

pub fn simulate(opts: Opts) -> ExitCode {
    match opts.profile {
        ProfileId::Vitals => run(Engine::new(VitalsProfile::new(), HOST_CPS), &opts),
        ProfileId::Infusion => run(Engine::new(InfusionProfile::new(), HOST_CPS), &opts),
    }
}

fn run<P: DeviceProfile>(mut engine: Engine<P>, opts: &Opts) -> ExitCode {
    eprintln!(
        "karated host simulator (not QNX). profile={} cycles={}",
        opts.profile.as_str(),
        opts.cycles
    );
    eprintln!(
        "fast period 10 ms, budgets warn=1 ms miss=2 ms, fake work={} cycles",
        HOST_STEP_CYCLES
    );
    let _ = engine.on_slow();
    let mut now = 0u64;
    let mut clock = || {
        let sample = now;
        now = now.saturating_add(HOST_STEP_CYCLES);
        sample
    };
    let fault_at = fault_cycle(opts.cycles);
    for index in 0..opts.cycles {
        if index % 100 == 0 {
            engine.on_slow();
        }
        if opts.demo_fault.is_some() && index == fault_at {
            engine.arm_fault(opts.demo_fault.unwrap_or(FaultKind::None));
            eprintln!("injecting {} at cycle {index}", fault_name(opts.demo_fault));
        }
        let snap = run_cycle(&mut engine, &mut clock);
        if index % 100 == 99 || index + 1 == opts.cycles {
            let mut stdout = io::stdout().lock();
            let _ = stdout.write_all(snap.line_str().as_bytes());
        }
    }
    let ok = expect_fault_outcome(
        opts.profile,
        opts.demo_fault,
        engine.misses(),
        engine.state(),
    );
    if !ok {
        eprintln!(
            "host run ended state={} misses={}",
            engine.state().as_str(),
            engine.misses()
        );
    }
    exit_code(ok)
}

fn fault_name(fault: Option<FaultKind>) -> &'static str {
    match fault {
        Some(FaultKind::Stall) => "stall",
        Some(FaultKind::Sensor) => "sensor",
        Some(FaultKind::Occlusion) => "occlusion",
        Some(FaultKind::None) | None => "none",
    }
}

pub fn ctl_unavailable() -> ExitCode {
    eprintln!("karate-ctl talks to /dev/karate on QNX.");
    eprintln!("On this host, run: cargo run -p karate-qnx --bin karated -- --profile vitals");
    eprintln!("{CTL_USAGE}");
    ExitCode::from(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use karate_core::{Command, RunState};

    fn clock(step: u64) -> impl FnMut() -> u64 {
        let mut now = 0u64;
        move || {
            let sample = now;
            now = now.saturating_add(step);
            sample
        }
    }

    #[test]
    fn clean_cycles_do_not_miss() {
        let mut engine = Engine::new(VitalsProfile::new(), HOST_CPS);
        let mut clock = clock(HOST_STEP_CYCLES);
        for _ in 0..50 {
            let snap = run_cycle(&mut engine, &mut clock);
            assert_eq!(snap.status.state, RunState::Normal as u32);
            assert_eq!(snap.status.misses, 0);
        }
        assert_eq!(engine.state(), RunState::Normal);
    }

    #[test]
    fn injected_stall_latches_failsafe_until_reset() {
        let mut engine = Engine::new(VitalsProfile::new(), HOST_CPS);
        let mut clock = clock(HOST_STEP_CYCLES);
        for _ in 0..5 {
            run_cycle(&mut engine, &mut clock);
        }
        assert_eq!(engine.misses(), 0);
        engine.arm_fault(FaultKind::Stall);
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.status.misses, 1);
        assert!(snap.line_str().contains("state=Failsafe"));
        for _ in 0..5 {
            let snap = run_cycle(&mut engine, &mut clock);
            assert_eq!(snap.status.state, RunState::Failsafe as u32);
            assert_eq!(snap.status.misses, 1);
        }
        engine.post(Command::Reset);
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(snap.status.state, RunState::Normal as u32);
        assert_eq!(snap.status.alarm, 0);
    }

    #[test]
    fn sensor_fault_through_the_loop_keeps_last_good() {
        let mut engine = Engine::new(VitalsProfile::new(), HOST_CPS);
        let mut clock = clock(HOST_STEP_CYCLES);
        engine.on_slow();
        run_cycle(&mut engine, &mut clock);
        engine.post(Command::Fault(FaultKind::Sensor));
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        assert_eq!(snap.status.sample_valid, 0);
        assert!(snap.line_str().contains("last_hr=72"));
    }

    #[test]
    fn infusion_occlusion_through_the_loop_stops_flow() {
        let mut engine = Engine::new(InfusionProfile::new(), HOST_CPS);
        let mut clock = clock(HOST_STEP_CYCLES);
        run_cycle(&mut engine, &mut clock);
        engine.post(Command::Fault(FaultKind::Occlusion));
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(engine.state(), RunState::Failsafe);
        assert_eq!(snap.sample.command_ml_h_x100, 0);
        assert_eq!(snap.sample.occlusion, 1);
    }

    #[test]
    fn warn_budget_is_visible_to_the_loop() {
        let mut engine = Engine::new(VitalsProfile::new(), HOST_CPS);
        let step = engine.budget().warn_cycles + 1;
        let mut clock = clock(step);
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(snap.status.state, RunState::Warning as u32);
        assert_eq!(snap.status.misses, 0);
    }
}
