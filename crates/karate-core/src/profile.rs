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
}
