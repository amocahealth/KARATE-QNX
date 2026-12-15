use crate::machine::RunState;

/// Fast control period: 100 Hz.
pub const FAST_PERIOD_NS: u64 = 10_000_000;
/// Slow acquisition period: 1 Hz.
pub const SLOW_PERIOD_NS: u64 = 1_000_000_000;

pub const DCMD_GET_STATUS: u32 = 0x4B41_5201;
pub const DCMD_GET_METRICS: u32 = 0x4B41_5202;
pub const DCMD_GET_SAMPLE: u32 = 0x4B41_5203;
pub const DCMD_SET_SETPOINT: u32 = 0x4B41_5204;
pub const DCMD_INJECT_FAULT: u32 = 0x4B41_5205;
pub const DCMD_RESET: u32 = 0x4B41_5206;
pub const DCMD_GET_INSIGHT: u32 = 0x4B41_5207;

/// Graph insight line copied beside the snapshot. Not part of `SharedSnap`.
pub const INSIGHT_CAP: usize = 256;

pub const SHARED_SNAP_BYTES: usize = 600;
const LINE_CAP: usize = 384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ProfileId {
    Vitals = 1,
    Infusion = 2,
    Pacemaker = 3,
    Ventilator = 4,
    Surgical = 5,
    Portable = 6,
}

impl ProfileId {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "vitals" => Some(Self::Vitals),
            "infusion" => Some(Self::Infusion),
            "pacemaker" => Some(Self::Pacemaker),
            "ventilator" => Some(Self::Ventilator),
            "surgical" => Some(Self::Surgical),
            "portable" => Some(Self::Portable),
            _ => None,
        }
    }

    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::Vitals),
            2 => Some(Self::Infusion),
            3 => Some(Self::Pacemaker),
            4 => Some(Self::Ventilator),
            5 => Some(Self::Surgical),
            6 => Some(Self::Portable),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vitals => "vitals",
            Self::Infusion => "infusion",
            Self::Pacemaker => "pacemaker",
            Self::Ventilator => "ventilator",
            Self::Surgical => "surgical",
            Self::Portable => "portable",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FaultKind {
    None = 0,
    Stall = 1,
    Sensor = 2,
    Occlusion = 3,
    Arrhythmia = 4,
    Overpressure = 5,
    Force = 6,
    Motion = 7,
}

impl FaultKind {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1 => Some(Self::Stall),
            2 => Some(Self::Sensor),
            3 => Some(Self::Occlusion),
            4 => Some(Self::Arrhythmia),
            5 => Some(Self::Overpressure),
            6 => Some(Self::Force),
            7 => Some(Self::Motion),
            _ => None,
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "none" => Some(Self::None),
            "stall" => Some(Self::Stall),
            "sensor" => Some(Self::Sensor),
            "occlusion" => Some(Self::Occlusion),
            "arrhythmia" => Some(Self::Arrhythmia),
            "overpressure" => Some(Self::Overpressure),
            "force" => Some(Self::Force),
            "motion" => Some(Self::Motion),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anomaly {
    None,
    SensorInvalid,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Setpoint(i32),
    Fault(FaultKind),
    /// One fast cycle past the warn budget and short of the miss budget.
    LatencyWarn,
    Reset,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusBlob {
    pub state: u32,
    pub profile: u32,
    pub misses: u64,
    pub cycles: u64,
    pub lat_min_ns: u64,
    pub lat_avg_ns: u64,
    pub lat_max_ns: u64,
    pub alarm: u32,
    pub sample_valid: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetricsBlob {
    pub misses: u64,
    pub cycles: u64,
    pub lat_min_cycles: u64,
    pub lat_avg_cycles: u64,
    pub lat_max_cycles: u64,
    pub lat_min_ns: u64,
    pub lat_avg_ns: u64,
    pub lat_max_ns: u64,
    pub state: u32,
    pub profile: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleBlob {
    pub kind: u32,
    pub hr_bpm: i32,
    pub spo2_pct: i32,
    pub nibp_sys: i32,
    pub nibp_dia: i32,
    pub temp_c_x10: i32,
    pub setpoint_ml_h_x100: i32,
    pub command_ml_h_x100: i32,
    pub pressure_mmhg_x100: i32,
    pub volume_ml_x100: i32,
    pub occlusion: u32,
    pub paced_bpm: i32,
    pub paw_cmh2o_x100: i32,
    pub tidal_ml_x100: i32,
    pub blower_pct: i32,
    pub expiratory_open: u32,
    pub position_mm_x100: i32,
    pub force_n_x100: i32,
    pub stop: u32,
    pub battery_pct: i32,
    pub power_state: u32,
}

impl SampleBlob {
    pub const fn zero() -> Self {
        Self {
            kind: 0,
            hr_bpm: 0,
            spo2_pct: 0,
            nibp_sys: 0,
            nibp_dia: 0,
            temp_c_x10: 0,
            setpoint_ml_h_x100: 0,
            command_ml_h_x100: 0,
            pressure_mmhg_x100: 0,
            volume_ml_x100: 0,
            occlusion: 0,
            paced_bpm: 0,
            paw_cmh2o_x100: 0,
            tidal_ml_x100: 0,
            blower_pct: 0,
            expiratory_open: 0,
            position_mm_x100: 0,
            force_n_x100: 0,
            stop: 0,
            battery_pct: 0,
            power_state: 0,
        }
    }
}

/// Snapshot copied under the priority-inheriting mutex.
/// Layout is asserted against `include/karate_devctl.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedSnap {
    pub status: StatusBlob,
    pub metrics: MetricsBlob,
    pub sample: SampleBlob,
    pub line_len: u32,
    pub line: [u8; LINE_CAP],
}

impl SharedSnap {
    pub const fn zero() -> Self {
        Self {
            status: StatusBlob {
                state: 0,
                profile: 0,
                misses: 0,
                cycles: 0,
                lat_min_ns: 0,
                lat_avg_ns: 0,
                lat_max_ns: 0,
                alarm: 0,
                sample_valid: 0,
            },
            metrics: MetricsBlob {
                misses: 0,
                cycles: 0,
                lat_min_cycles: 0,
                lat_avg_cycles: 0,
                lat_max_cycles: 0,
                lat_min_ns: 0,
                lat_avg_ns: 0,
                lat_max_ns: 0,
                state: 0,
                profile: 0,
            },
            sample: SampleBlob::zero(),
            line_len: 0,
            line: [0; LINE_CAP],
        }
    }

    pub fn line_str(&self) -> &str {
        let n = (self.line_len as usize).min(self.line.len());
        std::str::from_utf8(&self.line[..n]).unwrap_or("")
    }
}

const _: () = assert!(core::mem::size_of::<StatusBlob>() == 56);
const _: () = assert!(core::mem::size_of::<MetricsBlob>() == 72);
const _: () = assert!(core::mem::size_of::<SampleBlob>() == 84);
const _: () = assert!(core::mem::offset_of!(SharedSnap, metrics) == 56);
const _: () = assert!(core::mem::offset_of!(SharedSnap, sample) == 128);
const _: () = assert!(core::mem::offset_of!(SharedSnap, line_len) == 212);
const _: () = assert!(core::mem::size_of::<SharedSnap>() == SHARED_SNAP_BYTES);

pub fn format_line(status: &StatusBlob, suffix: &str) -> String {
    let state = RunState::from_u32(status.state)
        .map(RunState::as_str)
        .unwrap_or("unknown");
    let profile = ProfileId::from_u32(status.profile)
        .map(ProfileId::as_str)
        .unwrap_or("unknown");
    format!(
        "state={state} profile={profile} cycles={} misses={} lat_us={}/{}/{} alarm={} valid={} {suffix}",
        status.cycles,
        status.misses,
        status.lat_min_ns / 1_000,
        status.lat_avg_ns / 1_000,
        status.lat_max_ns / 1_000,
        status.alarm,
        status.sample_valid,
    )
}

pub fn write_line(dest: &mut [u8; LINE_CAP], text: &str) -> u32 {
    let bytes = text.as_bytes();
    let n = bytes.len().min(LINE_CAP - 1);
    dest[..n].copy_from_slice(&bytes[..n]);
    dest[n] = b'\n';
    if n + 1 < LINE_CAP {
        dest[n + 1] = 0;
    }
    (n + 1) as u32
}

pub fn fmt_x100(value: i32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let value = value.unsigned_abs();
    format!("{sign}{}.{:02}", value / 100, value % 100)
}

/// `25` and `25.5` become hundredths (`2500`, `2550`).
pub fn parse_x100(text: &str) -> Option<i32> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('-') {
        return None;
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => {
            if frac.is_empty() || frac.len() > 2 || !frac.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let mut padded = frac.to_string();
            while padded.len() < 2 {
                padded.push('0');
            }
            (whole, padded)
        }
        None => (text, "00".to_string()),
    };
    if whole.is_empty() || !whole.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: i32 = whole.parse().ok()?;
    let frac: i32 = frac.parse().ok()?;
    whole.checked_mul(100)?.checked_add(frac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_constants_match_the_c_view() {
        let header = include_str!("../../../include/karate_devctl.h");
        for token in [
            "0x4B415201",
            "0x4B415202",
            "0x4B415203",
            "0x4B415204",
            "0x4B415205",
            "0x4B415206",
            "0x4B415207",
            "KARATE_INSIGHT_CAP 256",
            "KARATE_STATUS_BYTES 56",
            "KARATE_METRICS_BYTES 72",
            "KARATE_SAMPLE_BYTES 84",
            "KARATE_SHARED_BYTES 600",
            "KARATE_LINE_CAP 384",
            "KARATE_CMD_SETPOINT 1",
            "KARATE_CMD_FAULT 2",
            "KARATE_CMD_RESET 3",
            "KARATE_PULSE_FAST 1",
            "KARATE_PULSE_SLOW 2",
            "KARATE_PULSE_ALERT 3",
        ] {
            assert!(header.contains(token), "header missing {token}");
        }
    }

    #[test]
    fn parses_setpoints_as_hundredths() {
        assert_eq!(parse_x100("25"), Some(2500));
        assert_eq!(parse_x100("25.5"), Some(2550));
        assert_eq!(parse_x100("25.50"), Some(2550));
        assert_eq!(parse_x100("-1"), None);
        assert_eq!(parse_x100("1.234"), None);
    }
}
