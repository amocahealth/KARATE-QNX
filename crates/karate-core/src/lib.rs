//! Timing, failsafe, and device-profile logic with no QNX dependency.
//! The Neutrino runtime in `karate-qnx` drives this crate.

#![forbid(unsafe_code)]

mod deadline;
mod engine;
mod machine;
mod metrics;
mod model;
mod profile;

pub use deadline::{classify, DeadlineBudget, TimingClass};
pub use engine::Engine;
pub use machine::{Machine, RunState, Stimulus, GOOD_CYCLES_TO_CLEAR_WARNING};
pub use metrics::{cycles_to_ns, LatencyStats};
pub use model::{
    fmt_x100, format_line, parse_x100, Anomaly, Command, FaultKind, MetricsBlob, ProfileId,
    SampleBlob, SharedSnap, StatusBlob, DCMD_GET_INSIGHT, DCMD_GET_METRICS, DCMD_GET_SAMPLE,
    DCMD_GET_STATUS, DCMD_INJECT_FAULT, DCMD_RESET, DCMD_SET_SETPOINT, FAST_PERIOD_NS, INSIGHT_CAP,
    SHARED_SNAP_BYTES, SLOW_PERIOD_NS,
};
pub use profile::{
    parse_pace_line, DeviceProfile, InfusionProfile, PaceLine, PacemakerProfile, PortableProfile,
    SurgicalProfile, VentilatorProfile, VitalsProfile, PACE_HARD_MAX_BPM, PACE_HARD_MIN_BPM,
    PACE_MAX_BPM, PACE_MIN_BPM, PACE_SAFE_BPM, POWER_BATTERY, POWER_LOW,
};
