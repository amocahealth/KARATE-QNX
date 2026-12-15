use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::sync::mpsc::{self, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use karate_core::{
    DeviceProfile, Engine, FaultKind, InfusionProfile, PacemakerProfile, PortableProfile,
    ProfileId, RunState, SharedSnap, SurgicalProfile, VentilatorProfile, VitalsProfile,
};

use crate::insignia::PaceLink;

use super::ui::{self, PanelView, PANEL_ADDR};
use super::{exit_code, expect_fault_outcome, fault_cycle, run_cycle, HOST_CPS, HOST_STEP_CYCLES};
use crate::app::{parse_console_line, ConsoleAction, Opts, CTL_USAGE};

const CONSOLE_PACE: Duration = Duration::from_millis(10);
/// Ten on-time cycles clear Warning. At the console pace that is 100 ms,
/// which the panel poll cannot show. Stretch those cycles so the count is readable.
const UI_WARN_PACE: Duration = Duration::from_millis(200);

pub fn simulate(opts: Opts) -> ExitCode {
    match opts.profile {
        ProfileId::Vitals => dispatch(Engine::new(VitalsProfile::new(), HOST_CPS), &opts, None),
        ProfileId::Infusion => dispatch(Engine::new(InfusionProfile::new(), HOST_CPS), &opts, None),
        ProfileId::Pacemaker => dispatch(
            Engine::new(PacemakerProfile::new(), HOST_CPS),
            &opts,
            Some(PaceLink::open(":memory:")),
        ),
        ProfileId::Ventilator => {
            dispatch(Engine::new(VentilatorProfile::new(), HOST_CPS), &opts, None)
        }
        ProfileId::Surgical => dispatch(Engine::new(SurgicalProfile::new(), HOST_CPS), &opts, None),
        ProfileId::Portable => dispatch(Engine::new(PortableProfile::new(), HOST_CPS), &opts, None),
    }
}

fn dispatch<P: DeviceProfile>(engine: Engine<P>, opts: &Opts, pace: Option<PaceLink>) -> ExitCode {
    if opts.console || opts.ui {
        run_session(engine, opts, pace)
    } else {
        run(engine, opts, pace)
    }
}

fn run<P: DeviceProfile>(
    mut engine: Engine<P>,
    opts: &Opts,
    mut pace: Option<PaceLink>,
) -> ExitCode {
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
            if let Some(pace) = pace.as_mut() {
                pace.observe_snap(&engine.snapshot());
            }
        }
        if opts.demo_fault.is_some() && index == fault_at {
            engine.arm_fault(opts.demo_fault.unwrap_or(FaultKind::None));
            eprintln!("injecting {} at cycle {index}", fault_name(opts.demo_fault));
        }
        if let Some(pace) = pace.as_ref() {
            pace.apply(&mut engine);
        }
        let snap = run_cycle(&mut engine, &mut clock);
        if index % 100 == 99 || index + 1 == opts.cycles {
            let mut stdout = io::stdout().lock();
            let _ = stdout.write_all(snap.line_str().as_bytes());
            if index + 1 != opts.cycles {
                if let Some(pace) = pace.as_ref() {
                    let _ = stdout.write_all(pace.insight.as_bytes());
                }
            }
        }
    }
    if let Some(pace) = pace.as_mut() {
        pace.observe_snap(&engine.snapshot());
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(pace.insight.as_bytes());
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

fn run_session<P: DeviceProfile>(
    mut engine: Engine<P>,
    opts: &Opts,
    mut pace: Option<PaceLink>,
) -> ExitCode {
    if opts.ui {
        eprintln!(
            "karated host panel (not QNX). profile={}",
            opts.profile.as_str()
        );
        eprintln!("open http://{PANEL_ADDR}");
    } else {
        eprintln!(
            "karated host console (not QNX). profile={}",
            opts.profile.as_str()
        );
        eprintln!(
            "commands: status, insight, fault warn|stall|sensor|occlusion|arrhythmia|overpressure|force|motion, setpoint <value>, reset, quit"
        );
    }
    let (tx, rx) = mpsc::channel();
    let live = Arc::new(Mutex::new(PanelView {
        snap: SharedSnap::zero(),
        good_streak: 0,
        insight: String::new(),
    }));
    if opts.ui {
        if let Err(err) = ui::start_panel(tx, Arc::clone(&live)) {
            eprintln!("{err}");
            return ExitCode::from(1);
        }
    } else {
        spawn_stdin(tx);
    }
    let mut snap = engine.on_slow();
    if let Some(pace) = pace.as_mut() {
        pace.observe_snap(&snap);
    }
    publish(&live, &engine, snap, &insight_text(&pace));
    if opts.console {
        write_snap(&snap);
    }
    let mut now = 0u64;
    let mut clock = || {
        let sample = now;
        now = now.saturating_add(HOST_STEP_CYCLES);
        sample
    };
    let mut index = 0u64;
    let mut last_state = engine.state();
    loop {
        let insight = pace
            .as_ref()
            .map(|pace| pace.insight.clone())
            .unwrap_or_default();
        if take_commands(&rx, &mut engine, &snap, &insight) {
            return ExitCode::SUCCESS;
        }
        if index > 0 && index % 100 == 0 {
            snap = engine.on_slow();
            if let Some(pace) = pace.as_mut() {
                pace.observe_snap(&snap);
            }
            publish(&live, &engine, snap, &insight_text(&pace));
        }
        if let Some(pace) = pace.as_ref() {
            pace.apply(&mut engine);
        }
        snap = run_cycle(&mut engine, &mut clock);
        publish(&live, &engine, snap, &insight_text(&pace));
        index += 1;
        let state = engine.state();
        let changed = state != last_state;
        if opts.console && (changed || index % 100 == 0) {
            write_snap(&snap);
        }
        if changed {
            last_state = state;
        }
        let pace = if opts.ui && state == RunState::Warning {
            UI_WARN_PACE
        } else {
            CONSOLE_PACE
        };
        thread::sleep(pace);
    }
}

fn spawn_stdin(tx: mpsc::Sender<ConsoleAction>) {
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else {
                break;
            };
            match parse_console_line(&line) {
                Ok(None) => {}
                Ok(Some(action)) => {
                    let quit = matches!(action, ConsoleAction::Quit);
                    if tx.send(action).is_err() || quit {
                        return;
                    }
                }
                Err(err) => eprintln!("{err}"),
            }
        }
        let _ = tx.send(ConsoleAction::Quit);
    });
}

fn insight_text(pace: &Option<PaceLink>) -> String {
    pace.as_ref()
        .map(|pace| pace.insight.clone())
        .unwrap_or_default()
}

fn publish<P: DeviceProfile>(
    live: &Mutex<PanelView>,
    engine: &Engine<P>,
    snap: SharedSnap,
    insight: &str,
) {
    let mut slot = live.lock().unwrap_or_else(|err| err.into_inner());
    slot.good_streak = engine.good_streak();
    slot.snap = snap;
    slot.insight = insight.to_string();
}

/// Applies every command waiting on the channel. `true` means the operator quit.
fn take_commands<P: DeviceProfile>(
    commands: &mpsc::Receiver<ConsoleAction>,
    engine: &mut Engine<P>,
    snap: &SharedSnap,
    insight: &str,
) -> bool {
    loop {
        match commands.try_recv() {
            Ok(ConsoleAction::Quit) => return true,
            Ok(ConsoleAction::Status) => write_snap(snap),
            Ok(ConsoleAction::Insight) => {
                let mut stdout = io::stdout().lock();
                if insight.is_empty() {
                    let _ = stdout.write_all(b"insight unavailable\n");
                } else {
                    let _ = stdout.write_all(insight.as_bytes());
                }
                let _ = stdout.flush();
            }
            Ok(ConsoleAction::Post(command)) => engine.post(command),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    }
}

fn write_snap(snap: &SharedSnap) {
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(snap.line_str().as_bytes());
    let _ = stdout.flush();
}

fn fault_name(fault: Option<FaultKind>) -> &'static str {
    match fault {
        Some(FaultKind::Stall) => "stall",
        Some(FaultKind::Sensor) => "sensor",
        Some(FaultKind::Occlusion) => "occlusion",
        Some(FaultKind::Arrhythmia) => "arrhythmia",
        Some(FaultKind::Overpressure) => "overpressure",
        Some(FaultKind::Force) => "force",
        Some(FaultKind::Motion) => "motion",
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

    use crate::app::ConsoleAction;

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
    fn console_commands_post_on_the_next_cycle_and_quit() {
        let mut engine = Engine::new(InfusionProfile::new(), HOST_CPS);
        let (tx, rx) = mpsc::channel();
        tx.send(ConsoleAction::Post(Command::Fault(FaultKind::Occlusion)))
            .unwrap();
        let snap = engine.snapshot();
        assert!(!take_commands(&rx, &mut engine, &snap, ""));
        let mut clock = clock(HOST_STEP_CYCLES);
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(engine.state(), RunState::Failsafe);
        assert_eq!(snap.sample.command_ml_h_x100, 0);
        tx.send(ConsoleAction::Quit).unwrap();
        assert!(take_commands(&rx, &mut engine, &snap, ""));
    }

    #[test]
    fn late_cycle_warns_then_ten_good_cycles_clear() {
        let mut engine = Engine::new(VitalsProfile::new(), HOST_CPS);
        let mut clock = clock(HOST_STEP_CYCLES);
        engine.post(Command::LatencyWarn);
        let snap = run_cycle(&mut engine, &mut clock);
        assert_eq!(snap.status.state, RunState::Warning as u32);
        assert_eq!(engine.misses(), 0);
        assert_eq!(engine.good_streak(), 0);
        for i in 1..=10 {
            run_cycle(&mut engine, &mut clock);
            if i < 10 {
                assert_eq!(engine.state(), RunState::Warning);
                assert_eq!(engine.good_streak(), i);
            }
        }
        assert_eq!(engine.state(), RunState::Normal);
        assert_eq!(engine.good_streak(), 0);
        assert_eq!(engine.misses(), 0);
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
