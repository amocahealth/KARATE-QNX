#ifndef KARATE_DEVCTL_H
#define KARATE_DEVCTL_H

/*
 * C view of the KARATE-QNX /dev/karate devctl payloads.
 * Field order and widths match crates/karate-core/src/model.rs.
 * Both sides assert the sizes below.
 */

#include <stdint.h>

#define KARATE_DCMD_GET_STATUS 0x4B415201u
#define KARATE_DCMD_GET_METRICS 0x4B415202u
#define KARATE_DCMD_GET_SAMPLE 0x4B415203u
#define KARATE_DCMD_SET_SETPOINT 0x4B415204u
#define KARATE_DCMD_INJECT_FAULT 0x4B415205u
#define KARATE_DCMD_RESET 0x4B415206u
#define KARATE_DCMD_GET_INSIGHT 0x4B415207u

#define KARATE_STATE_NORMAL 0u
#define KARATE_STATE_WARNING 1u
#define KARATE_STATE_FAILSAFE 2u

#define KARATE_PROFILE_VITALS 1u
#define KARATE_PROFILE_INFUSION 2u
#define KARATE_PROFILE_PACEMAKER 3u
#define KARATE_PROFILE_VENTILATOR 4u
#define KARATE_PROFILE_SURGICAL 5u
#define KARATE_PROFILE_PORTABLE 6u

#define KARATE_FAULT_NONE 0
#define KARATE_FAULT_STALL 1
#define KARATE_FAULT_SENSOR 2
#define KARATE_FAULT_OCCLUSION 3
#define KARATE_FAULT_ARRHYTHMIA 4
#define KARATE_FAULT_OVERPRESSURE 5
#define KARATE_FAULT_FORCE 6
#define KARATE_FAULT_MOTION 7

#define KARATE_CMD_SETPOINT 1
#define KARATE_CMD_FAULT 2
#define KARATE_CMD_RESET 3

#define KARATE_PULSE_FAST 1
#define KARATE_PULSE_SLOW 2
#define KARATE_PULSE_ALERT 3
#define KARATE_PULSE_INSIGHT 4

#define KARATE_STATUS_BYTES 56
#define KARATE_METRICS_BYTES 72
#define KARATE_SAMPLE_BYTES 84
#define KARATE_LINE_CAP 384
#define KARATE_INSIGHT_CAP 256
#define KARATE_SHARED_BYTES 600

struct karate_status {
    uint32_t state;
    uint32_t profile;
    uint64_t misses;
    uint64_t cycles;
    uint64_t lat_min_ns;
    uint64_t lat_avg_ns;
    uint64_t lat_max_ns;
    uint32_t alarm;
    uint32_t sample_valid;
};

struct karate_metrics {
    uint64_t misses;
    uint64_t cycles;
    uint64_t lat_min_cycles;
    uint64_t lat_avg_cycles;
    uint64_t lat_max_cycles;
    uint64_t lat_min_ns;
    uint64_t lat_avg_ns;
    uint64_t lat_max_ns;
    uint32_t state;
    uint32_t profile;
};

struct karate_sample {
    uint32_t kind;
    int32_t hr_bpm;
    int32_t spo2_pct;
    int32_t nibp_sys;
    int32_t nibp_dia;
    int32_t temp_c_x10;
    int32_t setpoint_ml_h_x100;
    int32_t command_ml_h_x100;
    int32_t pressure_mmhg_x100;
    int32_t volume_ml_x100;
    uint32_t occlusion;
    int32_t paced_bpm;
    int32_t paw_cmh2o_x100;
    int32_t tidal_ml_x100;
    int32_t blower_pct;
    uint32_t expiratory_open;
    int32_t position_mm_x100;
    int32_t force_n_x100;
    uint32_t stop;
    int32_t battery_pct;
    uint32_t power_state;
};

struct karate_shared {
    struct karate_status status;
    struct karate_metrics metrics;
    struct karate_sample sample;
    uint32_t line_len;
    uint8_t line[KARATE_LINE_CAP];
};

struct karate_setpoint {
    int32_t value_x100;
};

struct karate_fault {
    int32_t kind;
};

#endif
