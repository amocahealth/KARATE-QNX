use crate::model::{fmt_x100, Anomaly, FaultKind, ProfileId, SampleBlob};

pub trait DeviceProfile {
    fn id(&self) -> ProfileId;
    fn on_fast(&mut self, fault: FaultKind, dt_ns: u64) -> Anomaly;
    fn on_slow(&mut self);
    fn enter_failsafe(&mut self);
    fn exit_failsafe(&mut self);
    fn set_setpoint(&mut self, value_x100: i32) -> bool;
    fn fill_sample(&self, sample: &mut SampleBlob);
    fn alarm(&self) -> bool;
    fn sample_valid(&self) -> bool;
    fn live_suffix(&self) -> String;
}

const DEFAULT_HR: i32 = 72;
const DEFAULT_SPO2: i32 = 98;
const DEFAULT_SYS: i32 = 120;
const DEFAULT_DIA: i32 = 80;
const DEFAULT_TEMP_X10: i32 = 366;

#[derive(Clone, Debug)]
pub struct VitalsProfile {
    base_hr: i32,
    hr: i32,
    spo2: i32,
    nibp_sys: i32,
    nibp_dia: i32,
    temp_c_x10: i32,
    last_hr: i32,
    last_spo2: i32,
    sensor_failed: bool,
    alarm: bool,
    slow_ticks: u32,
}

impl Default for VitalsProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl VitalsProfile {
    pub fn new() -> Self {
        Self {
            base_hr: DEFAULT_HR,
            hr: DEFAULT_HR,
            spo2: DEFAULT_SPO2,
            nibp_sys: DEFAULT_SYS,
            nibp_dia: DEFAULT_DIA,
            temp_c_x10: 0,
            last_hr: DEFAULT_HR,
            last_spo2: DEFAULT_SPO2,
            sensor_failed: false,
            alarm: false,
            slow_ticks: 0,
        }
    }
}

impl DeviceProfile for VitalsProfile {
    fn id(&self) -> ProfileId {
        ProfileId::Vitals
    }

    fn on_fast(&mut self, fault: FaultKind, _dt_ns: u64) -> Anomaly {
        if fault == FaultKind::Sensor {
            self.sensor_failed = true;
        }
        if self.sensor_failed {
            return Anomaly::SensorInvalid;
        }
        self.hr = self.base_hr;
        self.spo2 = DEFAULT_SPO2;
        self.nibp_sys = DEFAULT_SYS;
        self.nibp_dia = DEFAULT_DIA;
        if self.hr < 40 || self.hr > 150 || self.spo2 < 90 {
            return Anomaly::Critical;
        }
        self.last_hr = self.hr;
        self.last_spo2 = self.spo2;
        Anomaly::None
    }

    fn on_slow(&mut self) {
        self.slow_ticks = self.slow_ticks.saturating_add(1);
        if !self.sensor_failed {
            self.temp_c_x10 = DEFAULT_TEMP_X10;
        }
    }

    fn enter_failsafe(&mut self) {
        self.alarm = true;
    }

    fn exit_failsafe(&mut self) {
        self.alarm = false;
        self.sensor_failed = false;
        self.base_hr = DEFAULT_HR;
        self.hr = DEFAULT_HR;
        self.spo2 = DEFAULT_SPO2;
        self.last_hr = DEFAULT_HR;
        self.last_spo2 = DEFAULT_SPO2;
    }

    fn set_setpoint(&mut self, value_x100: i32) -> bool {
        if value_x100 < 0 {
            return false;
        }
        self.base_hr = value_x100 / 100;
        true
    }

    fn fill_sample(&self, sample: &mut SampleBlob) {
        *sample = SampleBlob::zero();
        sample.kind = ProfileId::Vitals as u32;
        sample.hr_bpm = self.hr;
        sample.spo2_pct = self.spo2;
        sample.nibp_sys = self.nibp_sys;
        sample.nibp_dia = self.nibp_dia;
        sample.temp_c_x10 = self.temp_c_x10;
    }

    fn alarm(&self) -> bool {
        self.alarm
    }

    fn sample_valid(&self) -> bool {
        !self.alarm && !self.sensor_failed
    }

    fn live_suffix(&self) -> String {
        format!(
            "hr={} spo2={} nibp={}/{} temp_c={}.{} last_hr={} last_spo2={} slow={}",
            self.hr,
            self.spo2,
            self.nibp_sys,
            self.nibp_dia,
            self.temp_c_x10 / 10,
            self.temp_c_x10.unsigned_abs() % 10,
            self.last_hr,
            self.last_spo2,
            self.slow_ticks
        )
    }
}

const DEFAULT_SETPOINT_X100: i32 = 2_500;
const MAX_SETPOINT_X100: i32 = 100_000;
const NOMINAL_PRESSURE_X100: i32 = 2_000;
const OCCLUSION_PRESSURE_X100: i32 = 30_000;
/// `command_x100 * nanoseconds` that equal 0.01 ml.
const VOLUME_STEP_NS: i128 = 3_600_000_000_000;

#[derive(Clone, Debug)]
pub struct InfusionProfile {
    setpoint_x100: i32,
    command_x100: i32,
    pressure_x100: i32,
    volume_ml_x100: i32,
    volume_acc: i128,
    occlusion: bool,
    sensor_failed: bool,
    alarm: bool,
    slow_ticks: u32,
}

impl Default for InfusionProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl InfusionProfile {
    pub fn new() -> Self {
        Self {
            setpoint_x100: DEFAULT_SETPOINT_X100,
            command_x100: DEFAULT_SETPOINT_X100,
            pressure_x100: NOMINAL_PRESSURE_X100,
            volume_ml_x100: 0,
            volume_acc: 0,
            occlusion: false,
            sensor_failed: false,
            alarm: false,
            slow_ticks: 0,
        }
    }

    fn integrate(&mut self, dt_ns: u64) {
        if self.command_x100 <= 0 || dt_ns == 0 {
            return;
        }
        self.volume_acc += i128::from(self.command_x100) * i128::from(dt_ns);
        while self.volume_acc >= VOLUME_STEP_NS {
            self.volume_ml_x100 = self.volume_ml_x100.saturating_add(1);
            self.volume_acc -= VOLUME_STEP_NS;
        }
    }
}

impl DeviceProfile for InfusionProfile {
    fn id(&self) -> ProfileId {
        ProfileId::Infusion
    }

    fn on_fast(&mut self, fault: FaultKind, dt_ns: u64) -> Anomaly {
        if fault == FaultKind::Occlusion {
            self.occlusion = true;
        }
        if fault == FaultKind::Sensor {
            self.sensor_failed = true;
        }
        if self.sensor_failed {
            return Anomaly::SensorInvalid;
        }
        if self.occlusion {
            self.pressure_x100 = OCCLUSION_PRESSURE_X100;
            return Anomaly::Critical;
        }
        self.command_x100 = self.setpoint_x100;
        self.pressure_x100 = NOMINAL_PRESSURE_X100;
        self.integrate(dt_ns);
        Anomaly::None
    }

    fn on_slow(&mut self) {
        self.slow_ticks = self.slow_ticks.saturating_add(1);
    }

    fn enter_failsafe(&mut self) {
        self.alarm = true;
        self.command_x100 = 0;
    }

    fn exit_failsafe(&mut self) {
        self.alarm = false;
        self.sensor_failed = false;
        self.occlusion = false;
        self.pressure_x100 = NOMINAL_PRESSURE_X100;
        self.command_x100 = self.setpoint_x100;
    }

    fn set_setpoint(&mut self, value_x100: i32) -> bool {
        if !(0..=MAX_SETPOINT_X100).contains(&value_x100) {
            return false;
        }
        self.setpoint_x100 = value_x100;
        if !self.alarm && !self.occlusion {
            self.command_x100 = value_x100;
        }
        true
    }

    fn fill_sample(&self, sample: &mut SampleBlob) {
        *sample = SampleBlob::zero();
        sample.kind = ProfileId::Infusion as u32;
        sample.setpoint_ml_h_x100 = self.setpoint_x100;
        sample.command_ml_h_x100 = self.command_x100;
        sample.pressure_mmhg_x100 = self.pressure_x100;
        sample.volume_ml_x100 = self.volume_ml_x100;
        sample.occlusion = u32::from(self.occlusion);
    }

    fn alarm(&self) -> bool {
        self.alarm
    }

    fn sample_valid(&self) -> bool {
        !self.alarm && !self.sensor_failed
    }

    fn live_suffix(&self) -> String {
        format!(
            "set_ml_h={} cmd_ml_h={} pressure_mmhg={} volume_ml={} occlusion={} slow={}",
            fmt_x100(self.setpoint_x100),
            fmt_x100(self.command_x100),
            fmt_x100(self.pressure_x100),
            fmt_x100(self.volume_ml_x100),
            u32::from(self.occlusion),
            self.slow_ticks
        )
    }
}

pub const PACE_MIN_BPM: i32 = 50;
pub const PACE_MAX_BPM: i32 = 120;
pub const PACE_SAFE_BPM: i32 = 60;
pub const PACE_HARD_MIN_BPM: i32 = 40;
pub const PACE_HARD_MAX_BPM: i32 = 150;

/// Resting interval, about 70 bpm.
const REST_RR_NS: u64 = 857_000_000;
/// Short-run interval, 200 bpm. Above the hard ceiling, but not yet a pause.
const TACHY_RR_NS: u64 = 300_000_000;
const TACHY_BEATS: u32 = 2;
/// Quiet gap after the short run. Long enough to latch, short enough for a 300-cycle demo.
const PAUSE_NS: u64 = 300_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RhythmRun {
    Rest,
    Tachy { left: u32 },
    Pause,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaceLine {
    pub paced: i32,
    pub mode: String,
    pub rhythm: String,
    pub score: i32,
    pub rr_ms: i32,
}

/// Pulls pacemaker fields out of a `/dev/karate` status line.
pub fn parse_pace_line(line: &str) -> Option<PaceLine> {
    let mut paced = None;
    let mut mode = None;
    let mut rhythm = None;
    let mut score = None;
    let mut rr_ms = None;
    for token in line.split_whitespace() {
        let Some((key, value)) = token.split_once('=') else {
            continue;
        };
        match key {
            "paced" => paced = value.parse().ok(),
            "mode" => mode = Some(value.to_string()),
            "rhythm" => rhythm = Some(value.to_string()),
            "score" => score = value.parse().ok(),
            "rr_ms" => rr_ms = value.parse().ok(),
            _ => {}
        }
    }
    Some(PaceLine {
        paced: paced?,
        mode: mode?,
        rhythm: rhythm?,
        score: score?,
        rr_ms: rr_ms?,
    })
}

#[derive(Clone, Debug)]
pub struct PacemakerProfile {
    hr: i32,
    rr_ns: u64,
    acc_ns: u64,
    paced_bpm: i32,
    mode: &'static str,
    rhythm: &'static str,
    score: i32,
    run: RhythmRun,
    sensor_failed: bool,
    failsafe: bool,
    alarm: bool,
    slow_ticks: u32,
}

impl Default for PacemakerProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl PacemakerProfile {
    pub fn new() -> Self {
        Self {
            hr: bpm_from_rr(REST_RR_NS),
            rr_ns: REST_RR_NS,
            acc_ns: 0,
            paced_bpm: bpm_from_rr(REST_RR_NS),
            mode: "AAI",
            rhythm: "sinus",
            score: 0,
            run: RhythmRun::Rest,
            sensor_failed: false,
            failsafe: false,
            alarm: false,
            slow_ticks: 0,
        }
    }

    fn start_arrhythmia(&mut self) {
        if self.failsafe || self.sensor_failed || self.run != RhythmRun::Rest {
            return;
        }
        self.run = RhythmRun::Tachy { left: TACHY_BEATS };
        self.rr_ns = TACHY_RR_NS;
        self.acc_ns = 0;
        self.rhythm = "tachy";
        self.score = 70;
    }

    fn on_beat(&mut self) {
        self.hr = bpm_from_rr(self.rr_ns);
        match self.run {
            RhythmRun::Tachy { left } => {
                self.rhythm = "tachy";
                self.score = 70;
                if left <= 1 {
                    self.run = RhythmRun::Pause;
                    self.acc_ns = 0;
                    self.rhythm = "pause";
                    self.score = 90;
                } else {
                    self.run = RhythmRun::Tachy { left: left - 1 };
                }
            }
            RhythmRun::Rest => {
                self.rhythm = if self.hr > 100 {
                    "tachy"
                } else if self.hr < PACE_MIN_BPM {
                    "brady"
                } else {
                    "sinus"
                };
                self.score = if self.rhythm == "sinus" { 0 } else { 40 };
            }
            RhythmRun::Pause => {}
        }
    }
}

fn bpm_from_rr(rr_ns: u64) -> i32 {
    if rr_ns == 0 {
        return 0;
    }
    (60_000_000_000 / rr_ns) as i32
}

impl DeviceProfile for PacemakerProfile {
    fn id(&self) -> ProfileId {
        ProfileId::Pacemaker
    }

    fn on_fast(&mut self, fault: FaultKind, dt_ns: u64) -> Anomaly {
        if fault == FaultKind::Sensor {
            self.sensor_failed = true;
        }
        if fault == FaultKind::Arrhythmia {
            self.start_arrhythmia();
        }
        if self.sensor_failed {
            return Anomaly::SensorInvalid;
        }
        self.acc_ns = self.acc_ns.saturating_add(dt_ns);
        if self.run == RhythmRun::Pause {
            self.rhythm = "pause";
            self.score = 90;
            if self.acc_ns >= PAUSE_NS {
                self.hr = 0;
                self.score = 100;
                return Anomaly::Critical;
            }
            return Anomaly::None;
        }
        if self.acc_ns >= self.rr_ns {
            self.acc_ns -= self.rr_ns;
            self.on_beat();
        }
        if self.run == RhythmRun::Rest
            && !(PACE_HARD_MIN_BPM..=PACE_HARD_MAX_BPM).contains(&self.hr)
        {
            return Anomaly::Critical;
        }
        Anomaly::None
    }

    fn on_slow(&mut self) {
        self.slow_ticks = self.slow_ticks.saturating_add(1);
    }

    fn enter_failsafe(&mut self) {
        self.alarm = true;
        self.failsafe = true;
        self.paced_bpm = PACE_SAFE_BPM;
        self.mode = "VVI";
    }

    fn exit_failsafe(&mut self) {
        self.alarm = false;
        self.failsafe = false;
        self.sensor_failed = false;
        self.run = RhythmRun::Rest;
        self.rr_ns = REST_RR_NS;
        self.acc_ns = 0;
        self.hr = bpm_from_rr(REST_RR_NS);
        self.paced_bpm = self.hr;
        self.mode = "AAI";
        self.rhythm = "sinus";
        self.score = 0;
    }

    fn set_setpoint(&mut self, value_x100: i32) -> bool {
        if self.failsafe || value_x100 < 0 {
            return false;
        }
        let bpm = value_x100 / 100;
        if !(PACE_MIN_BPM..=PACE_MAX_BPM).contains(&bpm) {
            return false;
        }
        self.paced_bpm = bpm;
        true
    }

    fn fill_sample(&self, sample: &mut SampleBlob) {
        *sample = SampleBlob::zero();
        sample.kind = ProfileId::Pacemaker as u32;
        sample.hr_bpm = self.hr;
        sample.paced_bpm = self.paced_bpm;
    }

    fn alarm(&self) -> bool {
        self.alarm
    }

    fn sample_valid(&self) -> bool {
        !self.alarm && !self.sensor_failed
    }

    fn live_suffix(&self) -> String {
        format!(
            "paced={} mode={} rhythm={} score={} rr_ms={}",
            self.paced_bpm,
            self.mode,
            self.rhythm,
            self.score,
            self.rr_ns / 1_000_000
        )
    }
}

const VENT_DEFAULT_X100: i32 = 1_500;
const VENT_MIN_X100: i32 = 500;
const VENT_MAX_X100: i32 = 4_000;
const VENT_PEEP_X100: i32 = 500;
const VENT_OVER_X100: i32 = 6_000;
const BREATH_CYCLES: u32 = 100;
const INSP_CYCLES: u32 = 33;
const BLOWER_INSP: i32 = 40;

#[derive(Clone, Debug)]
pub struct VentilatorProfile {
    setpoint_x100: i32,
    paw_x100: i32,
    tidal_x100: i32,
    blower_pct: i32,
    expiratory_open: bool,
    phase: &'static str,
    breath_tick: u32,
    overpressure: bool,
    failsafe: bool,
    alarm: bool,
    slow_ticks: u32,
}

impl Default for VentilatorProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl VentilatorProfile {
    pub fn new() -> Self {
        Self {
            setpoint_x100: VENT_DEFAULT_X100,
            paw_x100: VENT_PEEP_X100,
            tidal_x100: 0,
            blower_pct: 0,
            expiratory_open: true,
            phase: "exp",
            breath_tick: INSP_CYCLES,
            overpressure: false,
            failsafe: false,
            alarm: false,
            slow_ticks: 0,
        }
    }

    fn inspire(&mut self) {
        self.phase = "insp";
        self.blower_pct = BLOWER_INSP;
        self.expiratory_open = false;
        if self.breath_tick == 0 {
            self.tidal_x100 = 0;
        }
        let gap = self.setpoint_x100.saturating_sub(self.paw_x100);
        self.paw_x100 = self.paw_x100.saturating_add((gap / 4).max(1).min(gap));
        self.tidal_x100 = self.tidal_x100.saturating_add(50);
    }

    fn expire(&mut self) {
        self.phase = "exp";
        self.blower_pct = 0;
        self.expiratory_open = true;
        if self.paw_x100 > VENT_PEEP_X100 {
            let gap = self.paw_x100 - VENT_PEEP_X100;
            self.paw_x100 -= (gap / 4).max(1).min(gap);
        }
    }
}

impl DeviceProfile for VentilatorProfile {
    fn id(&self) -> ProfileId {
        ProfileId::Ventilator
    }

    fn on_fast(&mut self, fault: FaultKind, _dt_ns: u64) -> Anomaly {
        if fault == FaultKind::Overpressure {
            self.overpressure = true;
        }
        if self.overpressure {
            self.paw_x100 = VENT_OVER_X100;
            self.phase = "over";
            return Anomaly::Critical;
        }
        if self.failsafe {
            self.blower_pct = 0;
            self.expiratory_open = true;
            self.phase = "safe";
            return Anomaly::None;
        }
        self.breath_tick = self.breath_tick.saturating_add(1) % BREATH_CYCLES;
        if self.breath_tick < INSP_CYCLES {
            self.inspire();
        } else {
            self.expire();
        }
        Anomaly::None
    }

    fn on_slow(&mut self) {
        self.slow_ticks = self.slow_ticks.saturating_add(1);
    }

    fn enter_failsafe(&mut self) {
        self.alarm = true;
        self.failsafe = true;
        self.blower_pct = 0;
        self.expiratory_open = true;
        self.phase = "safe";
    }

    fn exit_failsafe(&mut self) {
        self.alarm = false;
        self.failsafe = false;
        self.overpressure = false;
        self.paw_x100 = VENT_PEEP_X100;
        self.breath_tick = INSP_CYCLES;
        self.expire();
    }

    fn set_setpoint(&mut self, value_x100: i32) -> bool {
        if !(VENT_MIN_X100..=VENT_MAX_X100).contains(&value_x100) {
            return false;
        }
        self.setpoint_x100 = value_x100;
        true
    }

    fn fill_sample(&self, sample: &mut SampleBlob) {
        *sample = SampleBlob::zero();
        sample.kind = ProfileId::Ventilator as u32;
        sample.paw_cmh2o_x100 = self.paw_x100;
        sample.tidal_ml_x100 = self.tidal_x100;
        sample.blower_pct = self.blower_pct;
        sample.expiratory_open = u32::from(self.expiratory_open);
        sample.setpoint_ml_h_x100 = self.setpoint_x100;
    }

    fn alarm(&self) -> bool {
        self.alarm
    }

    fn sample_valid(&self) -> bool {
        !self.alarm && !self.overpressure
    }

    fn live_suffix(&self) -> String {
        format!(
            "paw_cmh2o={} tidal_ml={} blower={} exp={} phase={} mode=PCV slow={}",
            fmt_x100(self.paw_x100),
            fmt_x100(self.tidal_x100),
            self.blower_pct,
            u32::from(self.expiratory_open),
            self.phase,
            self.slow_ticks
        )
    }
}

const FORCE_NOMINAL_X100: i32 = 200;
const FORCE_LIMIT_X100: i32 = 1_000;
const FORCE_FAULT_X100: i32 = 1_500;
const POSITION_STEP_X100: i32 = 10;
const MOTION_DEADLINE: u32 = 50;
const MOTION_JUMP_X100: i32 = 1_000;
const SURGICAL_MAX_X100: i32 = 50_000;

#[derive(Clone, Debug)]
pub struct SurgicalProfile {
    setpoint_x100: i32,
    position_x100: i32,
    force_x100: i32,
    stop: bool,
    frozen: bool,
    force_fault: bool,
    motion_wait: u32,
    alarm: bool,
    slow_ticks: u32,
}

impl Default for SurgicalProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl SurgicalProfile {
    pub fn new() -> Self {
        Self {
            setpoint_x100: 0,
            position_x100: 0,
            force_x100: FORCE_NOMINAL_X100,
            stop: false,
            frozen: false,
            force_fault: false,
            motion_wait: 0,
            alarm: false,
            slow_ticks: 0,
        }
    }

    fn motion_name(&self) -> &'static str {
        if self.frozen && self.motion_wait >= MOTION_DEADLINE {
            "late"
        } else if self.frozen {
            "frozen"
        } else {
            "ok"
        }
    }
}

impl DeviceProfile for SurgicalProfile {
    fn id(&self) -> ProfileId {
        ProfileId::Surgical
    }

    fn on_fast(&mut self, fault: FaultKind, _dt_ns: u64) -> Anomaly {
        if fault == FaultKind::Force {
            self.force_fault = true;
            self.force_x100 = FORCE_FAULT_X100;
        }
        if fault == FaultKind::Motion {
            self.frozen = true;
            self.motion_wait = 0;
            if self.position_x100 == self.setpoint_x100 {
                self.setpoint_x100 = self.position_x100.saturating_add(MOTION_JUMP_X100);
            }
        }
        if self.force_fault || self.force_x100 > FORCE_LIMIT_X100 {
            self.force_x100 = FORCE_FAULT_X100;
            return Anomaly::Critical;
        }
        if self.frozen {
            self.motion_wait = self.motion_wait.saturating_add(1);
            if self.position_x100 != self.setpoint_x100 && self.motion_wait >= MOTION_DEADLINE {
                return Anomaly::Critical;
            }
            return Anomaly::None;
        }
        if self.stop {
            return Anomaly::None;
        }
        if self.position_x100 < self.setpoint_x100 {
            self.position_x100 = self
                .position_x100
                .saturating_add(POSITION_STEP_X100)
                .min(self.setpoint_x100);
        } else if self.position_x100 > self.setpoint_x100 {
            self.position_x100 = self
                .position_x100
                .saturating_sub(POSITION_STEP_X100)
                .max(self.setpoint_x100);
        }
        self.force_x100 = FORCE_NOMINAL_X100;
        Anomaly::None
    }

    fn on_slow(&mut self) {
        self.slow_ticks = self.slow_ticks.saturating_add(1);
    }

    fn enter_failsafe(&mut self) {
        self.alarm = true;
        self.stop = true;
    }

    fn exit_failsafe(&mut self) {
        self.alarm = false;
        self.stop = false;
        self.force_fault = false;
        self.frozen = false;
        self.motion_wait = 0;
        self.force_x100 = FORCE_NOMINAL_X100;
    }

    fn set_setpoint(&mut self, value_x100: i32) -> bool {
        if !(0..=SURGICAL_MAX_X100).contains(&value_x100) {
            return false;
        }
        self.setpoint_x100 = value_x100;
        true
    }

    fn fill_sample(&self, sample: &mut SampleBlob) {
        *sample = SampleBlob::zero();
        sample.kind = ProfileId::Surgical as u32;
        sample.position_mm_x100 = self.position_x100;
        sample.force_n_x100 = self.force_x100;
        sample.stop = u32::from(self.stop);
        sample.setpoint_ml_h_x100 = self.setpoint_x100;
    }

    fn alarm(&self) -> bool {
        self.alarm
    }

    fn sample_valid(&self) -> bool {
        !self.alarm
    }

    fn live_suffix(&self) -> String {
        format!(
            "pos_mm={} force_n={} stop={} motion={} slow={}",
            fmt_x100(self.position_x100),
            fmt_x100(self.force_x100),
            u32::from(self.stop),
            self.motion_name(),
            self.slow_ticks
        )
    }
}

/// Reported on the slow cycle. `1` is battery, `2` is low.
pub const POWER_BATTERY: u32 = 1;
pub const POWER_LOW: u32 = 2;
const BATTERY_START: i32 = 80;
const BATTERY_LOW: i32 = 20;

#[derive(Clone, Debug)]
pub struct PortableProfile {
    vitals: VitalsProfile,
    battery_pct: i32,
    power_state: u32,
}

impl Default for PortableProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl PortableProfile {
    pub fn new() -> Self {
        Self {
            vitals: VitalsProfile::new(),
            battery_pct: BATTERY_START,
            power_state: POWER_BATTERY,
        }
    }

    fn power_name(&self) -> &'static str {
        if self.power_state == POWER_LOW {
            "low"
        } else {
            "battery"
        }
    }
}

impl DeviceProfile for PortableProfile {
    fn id(&self) -> ProfileId {
        ProfileId::Portable
    }

    fn on_fast(&mut self, fault: FaultKind, dt_ns: u64) -> Anomaly {
        self.vitals.on_fast(fault, dt_ns)
    }

    fn on_slow(&mut self) {
        self.vitals.on_slow();
        if self.battery_pct > 0 {
            self.battery_pct -= 1;
        }
        self.power_state = if self.battery_pct > BATTERY_LOW {
            POWER_BATTERY
        } else {
            POWER_LOW
        };
    }

    fn enter_failsafe(&mut self) {
        self.vitals.enter_failsafe();
    }

    fn exit_failsafe(&mut self) {
        self.vitals.exit_failsafe();
    }

    fn set_setpoint(&mut self, value_x100: i32) -> bool {
        self.vitals.set_setpoint(value_x100)
    }

    fn fill_sample(&self, sample: &mut SampleBlob) {
        self.vitals.fill_sample(sample);
        sample.kind = ProfileId::Portable as u32;
        sample.battery_pct = self.battery_pct;
        sample.power_state = self.power_state;
    }

    fn alarm(&self) -> bool {
        self.vitals.alarm()
    }

    fn sample_valid(&self) -> bool {
        self.vitals.sample_valid()
    }

    fn live_suffix(&self) -> String {
        format!(
            "{} battery={} power={}",
            self.vitals.live_suffix(),
            self.battery_pct,
            self.power_name()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FAST_PERIOD_NS;

    #[test]
    fn vitals_sensor_fault_keeps_last_good_and_latches() {
        let mut profile = VitalsProfile::new();
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
        profile.on_slow();
        assert_eq!(
            profile.on_fast(FaultKind::Sensor, FAST_PERIOD_NS),
            Anomaly::SensorInvalid
        );
        profile.enter_failsafe();
        assert!(!profile.sample_valid());
        assert!(profile.alarm());
        assert!(profile.live_suffix().contains("last_hr=72"));
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::SensorInvalid
        );
    }

    #[test]
    fn vitals_out_of_range_heart_rate_is_critical_and_keeps_last_good() {
        let mut profile = VitalsProfile::new();
        profile.on_fast(FaultKind::None, FAST_PERIOD_NS);
        assert!(profile.set_setpoint(3_000));
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        assert!(profile.live_suffix().contains("hr=30"));
        assert!(profile.live_suffix().contains("last_hr=72"));
    }

    #[test]
    fn infusion_delivers_volume_until_occlusion_stops_flow() {
        let mut profile = InfusionProfile::new();
        for _ in 0..144 {
            assert_eq!(
                profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
                Anomaly::None
            );
        }
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.volume_ml_x100, 1);
        assert_eq!(sample.command_ml_h_x100, 2_500);

        assert_eq!(
            profile.on_fast(FaultKind::Occlusion, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.occlusion, 1);
        assert_eq!(sample.command_ml_h_x100, 0);
        assert_eq!(sample.pressure_mmhg_x100, 30_000);
        let volume = sample.volume_ml_x100;
        profile.on_fast(FaultKind::None, FAST_PERIOD_NS);
        profile.enter_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.volume_ml_x100, volume);
        assert_eq!(sample.command_ml_h_x100, 0);
    }

    #[test]
    fn infusion_reset_clears_occlusion_and_keeps_delivered_volume() {
        let mut profile = InfusionProfile::new();
        profile.on_fast(FaultKind::Occlusion, FAST_PERIOD_NS);
        profile.enter_failsafe();
        profile.exit_failsafe();
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.occlusion, 0);
        assert_eq!(sample.command_ml_h_x100, 2_500);
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
    }

    fn until_pause(profile: &mut PacemakerProfile) -> Anomaly {
        let mut anomaly = profile.on_fast(FaultKind::Arrhythmia, FAST_PERIOD_NS);
        for _ in 0..200 {
            if anomaly == Anomaly::Critical {
                return anomaly;
            }
            anomaly = profile.on_fast(FaultKind::None, FAST_PERIOD_NS);
        }
        anomaly
    }

    #[test]
    fn pacemaker_resting_rhythm_stays_in_band() {
        let mut profile = PacemakerProfile::new();
        for _ in 0..100 {
            assert_eq!(
                profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
                Anomaly::None
            );
        }
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.hr_bpm, 70);
        let line = profile.live_suffix();
        assert!(line.contains("paced=70"));
        assert!(line.contains("mode=AAI"));
        assert!(line.contains("rhythm=sinus"));
        let parsed = parse_pace_line(&line).unwrap();
        assert_eq!(parsed.rr_ms, 857);
        assert_eq!(parsed.score, 0);
    }

    #[test]
    fn setpoint_outside_the_band_keeps_the_last_accepted_rate() {
        let mut profile = PacemakerProfile::new();
        assert!(profile.set_setpoint(9_000));
        assert!(profile.live_suffix().contains("paced=90"));
        assert!(!profile.set_setpoint(13_000));
        assert!(!profile.set_setpoint(4_000));
        assert!(profile.live_suffix().contains("paced=90"));
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
        assert!(profile.live_suffix().contains("paced=90"));
    }

    #[test]
    fn arrhythmia_pause_latches_and_failsafe_holds_backup_rate() {
        let mut profile = PacemakerProfile::new();
        assert!(profile.set_setpoint(9_000));
        assert_eq!(until_pause(&mut profile), Anomaly::Critical);
        assert!(profile.live_suffix().contains("rhythm=pause"));
        profile.enter_failsafe();
        assert!(profile.live_suffix().contains("paced=60"));
        assert!(profile.live_suffix().contains("mode=VVI"));
        assert!(!profile.set_setpoint(9_000));
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        assert!(profile.live_suffix().contains("paced=60"));
        assert!(profile.live_suffix().contains("mode=VVI"));
        profile.exit_failsafe();
        assert!(profile.live_suffix().contains("paced=70"));
        assert!(profile.live_suffix().contains("mode=AAI"));
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
    }

    #[test]
    fn overpressure_latches_and_failsafe_holds_the_blower_off() {
        let mut profile = VentilatorProfile::new();
        assert_eq!(
            profile.on_fast(FaultKind::Overpressure, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.blower_pct, 0);
        assert_eq!(sample.expiratory_open, 1);
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.blower_pct, 0);
        assert_eq!(sample.expiratory_open, 1);
        assert!(profile.live_suffix().contains("phase=safe"));
        profile.exit_failsafe();
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
        profile.fill_sample(&mut sample);
        assert_eq!(sample.expiratory_open, 1);
        assert!(sample.paw_cmh2o_x100 < VENT_OVER_X100);
    }

    #[test]
    fn force_limit_latches_and_failsafe_holds_stop() {
        let mut profile = SurgicalProfile::new();
        assert!(profile.set_setpoint(500));
        for _ in 0..10 {
            assert_eq!(
                profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
                Anomaly::None
            );
        }
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        let reached = sample.position_mm_x100;
        assert!(reached > 0);
        assert_eq!(
            profile.on_fast(FaultKind::Force, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.stop, 1);
        assert_eq!(sample.force_n_x100, FORCE_FAULT_X100);
        assert_eq!(sample.position_mm_x100, reached);
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.stop, 1);
        profile.exit_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.stop, 0);
        assert_eq!(sample.position_mm_x100, reached);
        assert_eq!(sample.force_n_x100, FORCE_NOMINAL_X100);
    }

    #[test]
    fn motion_freeze_trips_after_the_deadline_and_keeps_position() {
        let mut profile = SurgicalProfile::new();
        assert_eq!(
            profile.on_fast(FaultKind::Motion, FAST_PERIOD_NS),
            Anomaly::None
        );
        for _ in 0..48 {
            assert_eq!(
                profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
                Anomaly::None
            );
        }
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::Critical
        );
        profile.enter_failsafe();
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.stop, 1);
        assert_eq!(sample.position_mm_x100, 0);
        assert!(profile.live_suffix().contains("motion=late"));
        profile.on_fast(FaultKind::None, FAST_PERIOD_NS);
        profile.enter_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.stop, 1);
        assert_eq!(sample.position_mm_x100, 0);
        profile.exit_failsafe();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.stop, 0);
        assert_eq!(sample.position_mm_x100, 0);
    }

    #[test]
    fn portable_reports_battery_without_latching_and_sensor_still_fails() {
        let mut profile = PortableProfile::new();
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
        let mut sample = SampleBlob::zero();
        profile.fill_sample(&mut sample);
        assert_eq!(sample.hr_bpm, 72);
        assert_eq!(sample.battery_pct, BATTERY_START);
        assert_eq!(sample.power_state, POWER_BATTERY);
        for _ in 0..60 {
            profile.on_slow();
        }
        profile.fill_sample(&mut sample);
        assert_eq!(sample.battery_pct, BATTERY_LOW);
        assert_eq!(sample.power_state, POWER_LOW);
        assert!(profile.live_suffix().contains("power=low"));
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::None
        );
        assert_eq!(
            profile.on_fast(FaultKind::Sensor, FAST_PERIOD_NS),
            Anomaly::SensorInvalid
        );
        profile.enter_failsafe();
        assert!(profile.alarm());
        assert!(!profile.sample_valid());
        assert_eq!(
            profile.on_fast(FaultKind::None, FAST_PERIOD_NS),
            Anomaly::SensorInvalid
        );
        profile.enter_failsafe();
        assert!(profile.live_suffix().contains("last_hr=72"));
        profile.fill_sample(&mut sample);
        assert_eq!(sample.battery_pct, BATTERY_LOW);
    }
}
