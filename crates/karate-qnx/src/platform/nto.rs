use std::ffi::c_char;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use karate_core::{
    Command, DeviceProfile, Engine, FaultKind, InfusionProfile, MetricsBlob, PacemakerProfile,
    PortableProfile, ProfileId, RunState, SharedSnap, SurgicalProfile, VentilatorProfile,
    VitalsProfile, DCMD_GET_INSIGHT, DCMD_GET_METRICS, DCMD_INJECT_FAULT, DCMD_RESET,
    DCMD_SET_SETPOINT, FAST_PERIOD_NS, INSIGHT_CAP, SLOW_PERIOD_NS,
};

use crate::insignia::{Insignia, SuggestionSlot};

use super::{run_cycle, DEMO_FAULT_CYCLE};
use crate::app::{Opts, CTL_USAGE};

const PRIO_ALERT: i32 = 50;
const PRIO_RT: i32 = 40;
const PRIO_INSIGHT: i32 = 20;
const PRIO_RESMGR: i32 = 15;
const PRIO_LOAD: i32 = 10;
const PULSE_FAST: i32 = 1;
const PULSE_SLOW: i32 = 2;
const PULSE_ALERT: i32 = 3;
const PULSE_INSIGHT: i32 = 4;
const CMD_SETPOINT: i32 = 1;
const CMD_FAULT: i32 = 2;
const CMD_RESET: i32 = 3;

extern "C" {
    fn MsgSendPulse(coid: i32, priority: i32, code: i32, value: i32) -> i32;
    fn karate_runtime_init() -> i32;
    fn karate_channel_create() -> i32;
    fn karate_connect(chid: i32) -> i32;
    fn karate_arm_periodic(coid: i32, priority: i32, code: i32, period_ns: i64) -> i32;
    fn karate_recv(chid: i32, code: *mut i32, value: *mut i32) -> i32;
    fn karate_set_priority(priority: i32) -> i32;
    fn karate_cycles_per_sec() -> u64;
    fn karate_clock_cycles() -> u64;
    fn karate_snap_store(bytes: *const u8, n: usize);
    fn karate_snap_load(bytes: *mut u8, n: usize);
    fn karate_take_command(kind: *mut i32, value: *mut i32) -> i32;
    fn karate_insight_store(bytes: *const u8, n: usize);
    fn karate_resmgr_ready() -> i32;
    fn karate_resmgr_run(path: *const c_char, priority: i32) -> i32;
    fn karate_client_open(path: *const c_char) -> i32;
    fn karate_client_close(fd: i32) -> i32;
    fn karate_client_read(fd: i32, buf: *mut u8, n: usize) -> i32;
    fn karate_client_call(fd: i32, dcmd: u32, buf: *mut u8, n: usize) -> i32;
    fn karate_last_errno() -> i32;
}

fn device_path() -> *const c_char {
    b"/dev/karate\0".as_ptr().cast()
}

/// `ClockCycles()` from Neutrino. The C wrapper is the linkable form of the
/// header call; the deadline math in this thread uses that counter directly.
fn clock_cycles() -> u64 {
    unsafe { karate_clock_cycles() }
}

fn errno() -> i32 {
    unsafe { karate_last_errno() }
}

fn must(what: &str, rc: i32) -> Result<(), ExitCode> {
    if rc < 0 {
        eprintln!("{what} failed: {}", errno());
        Err(ExitCode::from(1))
    } else {
        Ok(())
    }
}

fn store_snap(snap: &SharedSnap) {
    unsafe {
        karate_snap_store(
            (snap as *const SharedSnap).cast(),
            std::mem::size_of::<SharedSnap>(),
        );
    }
}

fn load_snap() -> SharedSnap {
    let mut snap = SharedSnap::zero();
    unsafe {
        karate_snap_load(
            (&mut snap as *mut SharedSnap).cast(),
            std::mem::size_of::<SharedSnap>(),
        );
    }
    snap
}

fn take_command() -> Option<Command> {
    let mut kind = 0;
    let mut value = 0;
    let pending = unsafe { karate_take_command(&mut kind, &mut value) };
    if pending == 0 {
        return None;
    }
    match kind {
        CMD_SETPOINT => Some(Command::Setpoint(value)),
        CMD_FAULT => FaultKind::from_i32(value).map(Command::Fault),
        CMD_RESET => Some(Command::Reset),
        _ => None,
    }
}

fn recv(chid: i32) -> Result<(i32, i32), ExitCode> {
    let mut code = 0;
    let mut value = 0;
    must("MsgReceivePulse", unsafe {
        karate_recv(chid, &mut code, &mut value)
    })?;
    Ok((code, value))
}

pub fn serve(opts: Opts) -> ExitCode {
    if opts.ui || opts.console {
        let flag = if opts.ui { "--ui" } else { "--console" };
        eprintln!("{flag} is a host session. On QNX, use karate-ctl against /dev/karate.");
        return ExitCode::from(2);
    }
    let cycles_per_sec = unsafe { karate_cycles_per_sec() };
    if cycles_per_sec < 1_000 {
        eprintln!("cycles_per_sec={cycles_per_sec} is unusable");
        return ExitCode::from(1);
    }
    match opts.profile {
        ProfileId::Vitals => serve_engine(
            Engine::new(VitalsProfile::new(), cycles_per_sec),
            &opts,
            None,
        ),
        ProfileId::Infusion => serve_engine(
            Engine::new(InfusionProfile::new(), cycles_per_sec),
            &opts,
            None,
        ),
        ProfileId::Pacemaker => {
            let engine = Engine::new(PacemakerProfile::new(), cycles_per_sec);
            let pace = spawn_insight();
            serve_engine(engine, &opts, pace)
        }
        ProfileId::Ventilator => serve_engine(
            Engine::new(VentilatorProfile::new(), cycles_per_sec),
            &opts,
            None,
        ),
        ProfileId::Surgical => serve_engine(
            Engine::new(SurgicalProfile::new(), cycles_per_sec),
            &opts,
            None,
        ),
        ProfileId::Portable => serve_engine(
            Engine::new(PortableProfile::new(), cycles_per_sec),
            &opts,
            None,
        ),
    }
}

struct PaceQnx {
    coid: i32,
    slot: Arc<SuggestionSlot>,
}

fn spawn_insight() -> Option<PaceQnx> {
    let slot = Arc::new(SuggestionSlot::new());
    let insignia = Insignia::open("pacemaker-graph");
    let chid = unsafe { karate_channel_create() };
    if chid < 0 {
        eprintln!("insight channel failed: {}", errno());
        return None;
    }
    let coid = unsafe { karate_connect(chid) };
    if coid < 0 {
        eprintln!("insight connect failed: {}", errno());
        return None;
    }
    let slot_for_thread = Arc::clone(&slot);
    thread::spawn(move || insight_loop(chid, insignia, slot_for_thread));
    Some(PaceQnx { coid, slot })
}

fn insight_loop(chid: i32, mut insignia: Insignia, slot: Arc<SuggestionSlot>) {
    if unsafe { karate_set_priority(PRIO_INSIGHT) } < 0 {
        eprintln!("insight SchedSet failed: {}", errno());
        return;
    }
    loop {
        let (code, tick) = match recv(chid) {
            Ok(pulse) => pulse,
            Err(_) => return,
        };
        if code != PULSE_INSIGHT {
            continue;
        }
        let snap = load_snap();
        let tick = u64::from(u32::try_from(tick).unwrap_or(0));
        let advice = insignia.observe(&snap, tick);
        if let Some(bpm) = advice.suggestion {
            slot.post(bpm, tick);
        }
        let bytes = advice.line.as_bytes();
        unsafe { karate_insight_store(bytes.as_ptr(), bytes.len()) };
    }
}

fn apply_insight<P: DeviceProfile>(engine: &mut Engine<P>, pace: &PaceQnx, tick: u64) {
    let Some(bpm) = pace.slot.take_if_fresh(tick) else {
        return;
    };
    if engine.state() == RunState::Failsafe {
        return;
    }
    engine.post(Command::Setpoint(bpm.saturating_mul(100)));
}

fn pulse_insight(pace: &PaceQnx, tick: u64) {
    let value = i32::try_from(tick).unwrap_or(i32::MAX);
    if unsafe { MsgSendPulse(pace.coid, PRIO_INSIGHT, PULSE_INSIGHT, value) } < 0 {
        eprintln!("insight pulse failed: {}", errno());
    }
}

fn serve_engine<P: DeviceProfile>(
    mut engine: Engine<P>,
    opts: &Opts,
    pace: Option<PaceQnx>,
) -> ExitCode {
    if must("priority-inheriting mutex", unsafe {
        karate_runtime_init()
    })
    .is_err()
    {
        return ExitCode::from(1);
    }
    let rt_chid = unsafe { karate_channel_create() };
    if must("ChannelCreate", rt_chid).is_err() {
        return ExitCode::from(1);
    }
    let rt_coid = unsafe { karate_connect(rt_chid) };
    if must("ConnectAttach", rt_coid).is_err() {
        return ExitCode::from(1);
    }
    let alert_chid = unsafe { karate_channel_create() };
    if must("alert ChannelCreate", alert_chid).is_err() {
        return ExitCode::from(1);
    }
    let alert_coid = unsafe { karate_connect(alert_chid) };
    if must("alert ConnectAttach", alert_coid).is_err() {
        return ExitCode::from(1);
    }

    let budget = engine.budget();
    let insight_prio = if pace.is_some() { PRIO_INSIGHT } else { 0 };
    eprintln!(
        "karated profile={} cycles_per_sec={cycles_per_sec} warn_cycles={} miss_cycles={} prio rt={PRIO_RT} alert={PRIO_ALERT} insight={insight_prio} resmgr={PRIO_RESMGR}",
        opts.profile.as_str(),
        budget.warn_cycles,
        budget.miss_cycles
    );
    store_snap(&engine.on_slow());
    if let Some(pace) = &pace {
        pulse_insight(pace, 0);
    }

    thread::spawn(move || alert_loop(alert_chid));
    thread::spawn(|| {
        let rc = unsafe { karate_resmgr_run(device_path(), PRIO_RESMGR) };
        if rc != 0 {
            eprintln!("resource manager stopped: {}", errno());
        }
    });

    let started = Instant::now();
    loop {
        match unsafe { karate_resmgr_ready() } {
            1 => break,
            ready if ready < 0 => {
                eprintln!("failed to attach /dev/karate (root is required)");
                return ExitCode::from(1);
            }
            _ if started.elapsed() > Duration::from_secs(2) => {
                eprintln!("timed out attaching /dev/karate");
                return ExitCode::from(1);
            }
            _ => thread::sleep(Duration::from_millis(10)),
        }
    }

    if must("SchedSet rt", unsafe { karate_set_priority(PRIO_RT) }).is_err() {
        return ExitCode::from(1);
    }
    if must("fast timer", unsafe {
        karate_arm_periodic(rt_coid, PRIO_RT, PULSE_FAST, FAST_PERIOD_NS as i64)
    })
    .is_err()
    {
        return ExitCode::from(1);
    }
    if must("slow timer", unsafe {
        karate_arm_periodic(rt_coid, PRIO_RT, PULSE_SLOW, SLOW_PERIOD_NS as i64)
    })
    .is_err()
    {
        return ExitCode::from(1);
    }

    let mut index = 0u64;
    let mut insight_tick = 0u64;
    let mut cycles = clock_cycles;
    loop {
        let (code, _) = match recv(rt_chid) {
            Ok(pulse) => pulse,
            Err(code) => return code,
        };
        if code == PULSE_FAST {
            if let Some(fault) = opts.demo_fault {
                if index == DEMO_FAULT_CYCLE {
                    engine.arm_fault(fault);
                    eprintln!("injecting demo fault at cycle {index}");
                }
            }
            if let Some(pace) = &pace {
                apply_insight(&mut engine, pace, insight_tick);
            }
            if let Some(command) = take_command() {
                engine.post(command);
            }
            let before = engine.state();
            let snap = run_cycle(&mut engine, &mut cycles);
            store_snap(&snap);
            let after = engine.state();
            if before != after
                && unsafe { MsgSendPulse(alert_coid, PRIO_ALERT, PULSE_ALERT, after as i32) } < 0
            {
                eprintln!("alert pulse failed: {}", errno());
            }
            index = index.saturating_add(1);
        } else if code == PULSE_SLOW {
            store_snap(&engine.on_slow());
            insight_tick = insight_tick.saturating_add(1);
            if let Some(pace) = &pace {
                pulse_insight(pace, insight_tick);
            }
        }
    }
}

fn alert_loop(chid: i32) {
    if unsafe { karate_set_priority(PRIO_ALERT) } < 0 {
        eprintln!("alert SchedSet failed: {}", errno());
        return;
    }
    let mut last = -1;
    loop {
        let (code, value) = match recv(chid) {
            Ok(pulse) => pulse,
            Err(_) => return,
        };
        if code == PULSE_ALERT && value != last {
            last = value;
            let snap = load_snap();
            let name = RunState::from_u32(value as u32)
                .map(RunState::as_str)
                .unwrap_or("unknown");
            eprintln!("karate alert -> {name}: {}", snap.line_str().trim_end());
        }
    }
}

struct DeviceFd(i32);

impl DeviceFd {
    fn open() -> Result<Self, ExitCode> {
        let fd = unsafe { karate_client_open(device_path()) };
        if fd < 0 {
            eprintln!("open /dev/karate failed: {}", errno());
            Err(ExitCode::from(1))
        } else {
            Ok(Self(fd))
        }
    }
}

impl Drop for DeviceFd {
    fn drop(&mut self) {
        unsafe {
            karate_client_close(self.0);
        }
    }
}

pub fn ctl() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("-h") | Some("--help") => {
            print!("{CTL_USAGE}");
            ExitCode::SUCCESS
        }
        Some("status") => cmd_status(),
        Some("insight") => cmd_insight(),
        Some("fault") => cmd_fault(args.next()),
        Some("reset") => cmd_reset(),
        Some("setpoint") => cmd_setpoint(args.next()),
        Some("load") => cmd_load(args.next()),
        Some(other) => {
            eprintln!("unknown command {other}");
            eprint!("{CTL_USAGE}");
            ExitCode::from(2)
        }
        None => {
            eprint!("{CTL_USAGE}");
            ExitCode::from(2)
        }
    }
}

fn cmd_status() -> ExitCode {
    let dev = match DeviceFd::open() {
        Ok(dev) => dev,
        Err(code) => return code,
    };
    let mut buf = [0u8; 512];
    let n = unsafe { karate_client_read(dev.0, buf.as_mut_ptr(), buf.len()) };
    if n < 0 {
        eprintln!("read /dev/karate failed: {}", errno());
        return ExitCode::from(1);
    }
    print!("{}", String::from_utf8_lossy(&buf[..n as usize]));
    let mut metrics = unsafe { std::mem::zeroed::<MetricsBlob>() };
    let rc = unsafe {
        karate_client_call(
            dev.0,
            DCMD_GET_METRICS,
            (&mut metrics as *mut MetricsBlob).cast(),
            std::mem::size_of::<MetricsBlob>(),
        )
    };
    if rc != 0 {
        eprintln!("GET_METRICS failed: {rc}");
        return ExitCode::from(1);
    }
    println!(
        "metrics misses={} cycles={} lat_cycles={}/{}/{}",
        metrics.misses,
        metrics.cycles,
        metrics.lat_min_cycles,
        metrics.lat_avg_cycles,
        metrics.lat_max_cycles
    );
    ExitCode::SUCCESS
}

fn cmd_insight() -> ExitCode {
    let dev = match DeviceFd::open() {
        Ok(dev) => dev,
        Err(code) => return code,
    };
    let mut buf = [0u8; INSIGHT_CAP];
    let rc = unsafe { karate_client_call(dev.0, DCMD_GET_INSIGHT, buf.as_mut_ptr(), buf.len()) };
    if rc != 0 {
        eprintln!("GET_INSIGHT failed: {rc}");
        return ExitCode::from(1);
    }
    let end = buf.iter().position(|byte| *byte == 0).unwrap_or(buf.len());
    print!("{}", String::from_utf8_lossy(&buf[..end]));
    if end == 0 || buf[end - 1] != b'\n' {
        println!();
    }
    ExitCode::SUCCESS
}

fn cmd_fault(name: Option<String>) -> ExitCode {
    let Some(name) = name else {
        eprintln!(
            "fault needs stall, sensor, occlusion, arrhythmia, overpressure, force, or motion"
        );
        return ExitCode::from(2);
    };
    let Some(kind) = FaultKind::parse(&name) else {
        eprintln!("unknown fault {name}");
        return ExitCode::from(2);
    };
    let dev = match DeviceFd::open() {
        Ok(dev) => dev,
        Err(code) => return code,
    };
    let mut value = kind as i32;
    devctl(
        dev.0,
        DCMD_INJECT_FAULT,
        (&mut value as *mut i32).cast(),
        std::mem::size_of::<i32>(),
    )
}

fn cmd_setpoint(text: Option<String>) -> ExitCode {
    let Some(text) = text else {
        eprintln!("setpoint needs a value such as 25 or 72");
        return ExitCode::from(2);
    };
    let Some(value) = karate_core::parse_x100(&text) else {
        eprintln!("could not parse setpoint {text}");
        return ExitCode::from(2);
    };
    let dev = match DeviceFd::open() {
        Ok(dev) => dev,
        Err(code) => return code,
    };
    let mut value = value;
    devctl(
        dev.0,
        DCMD_SET_SETPOINT,
        (&mut value as *mut i32).cast(),
        std::mem::size_of::<i32>(),
    )
}

fn cmd_reset() -> ExitCode {
    let dev = match DeviceFd::open() {
        Ok(dev) => dev,
        Err(code) => return code,
    };
    let mut ignored = 0i32;
    devctl(dev.0, DCMD_RESET, (&mut ignored as *mut i32).cast(), 0)
}

fn devctl(fd: i32, dcmd: u32, buf: *mut u8, n: usize) -> ExitCode {
    let rc = unsafe { karate_client_call(fd, dcmd, buf, n) };
    if rc != 0 {
        eprintln!("devctl 0x{dcmd:08x} failed: {rc}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn cmd_load(text: Option<String>) -> ExitCode {
    let Some(text) = text else {
        eprintln!("load needs a whole number of seconds");
        return ExitCode::from(2);
    };
    let Ok(seconds) = text.parse::<u64>() else {
        eprintln!("load needs a whole number of seconds");
        return ExitCode::from(2);
    };
    if seconds == 0 {
        eprintln!("load needs a whole number of seconds");
        return ExitCode::from(2);
    }
    if unsafe { karate_set_priority(PRIO_LOAD) } < 0 {
        eprintln!("load SchedSet failed: {}", errno());
        return ExitCode::from(1);
    }
    let cps = unsafe { karate_cycles_per_sec() };
    if cps == 0 {
        eprintln!("cycles_per_sec is 0");
        return ExitCode::from(1);
    }
    eprintln!("load priority {PRIO_LOAD} for {seconds}s");
    let start = clock_cycles();
    let need = cps.saturating_mul(seconds);
    while clock_cycles().wrapping_sub(start) < need {
        core::hint::spin_loop();
    }
    ExitCode::SUCCESS
}
