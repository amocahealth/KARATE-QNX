# Architecture

KARATE-QNX keeps one control policy and swaps the clock underneath it. `karate-core` decides whether a cycle is on time, late, or failed. `karate-qnx` measures the cycle and publishes the result.

```text
timer pulses (10 ms, 1 s)
        |
        v
priority 40 thread ---- ClockCycles() around the profile step
        |                         |
        |                         v
        |                    Normal -> Warning -> Failsafe
        |                         |
        +---- MsgSendPulse ------> priority 50 alert thread
        |
        +---- one struct copy --> PI mutex --> /dev/karate
                                              priority 15
                                              read + devctl
```

## Threads

| Thread | Priority | Waits on | Must not do |
| --- | --- | --- | --- |
| Control | 40, `SCHED_FIFO`, fixed-priority channel | Fast and slow timer pulses | Reply to clients |
| Alert | 50, own channel | One pulse when the state changes | Call into the resource manager |
| Resource manager | 15 | `dispatch_block` | Run the control law |
| Insignia | 20, own channel | One pulse on the slow tick, and once at startup | Run during the measured fast cycle, or hold the snapshot mutex across Cypher |
| Load in the demo | 10 | Busy loop for a few seconds | Share the control channel |

The control channel is created with `_NTO_CHF_FIXED_PRIORITY`, so a client cannot raise the control thread. Timer pulses still wake it. Its priority comes from `SchedSet`.

The alert thread is higher than the control thread and blocks in `MsgReceivePulse`. The control thread notifies it with `MsgSendPulse` and does not wait for that thread to finish. On each change the alert thread copies the snapshot, which takes the same mutex for one struct copy, then prints the new state.

Clients only talk to the resource manager. The snapshot mutex is created with `PTHREAD_PRIO_INHERIT`. If the priority-15 thread holds it while the control thread needs it, QNX raises the resource-manager thread until it drops the lock. The critical section is that copy, plus the one-slot command mailbox (`setpoint`, `fault`, `reset`). The control thread applies the mailbox on the next fast pulse, which is at most one 10 ms period later.

The pacemaker profile adds an Insignia thread at priority 20. It wakes on its own channel. The control thread sends that pulse after the slow snapshot is stored, and once at startup. Insignia copies the snapshot, drops the mutex, then runs Cypher against an embedded Relate database. A suggestion is one atomic paced rate. The control thread reads it before `ClockCycles()` starts, and only if the latch is not Failsafe. A suggestion older than two slow ticks is dropped. Hard limits (50..120 bpm, backup 60) live in the profile from startup. The graph records the same limits; the fast cycle does not query them.

`GET_INSIGHT` copies a 256-byte line from a buffer beside the snapshot. The resource manager does not open Relate.

## Deadlines

At startup the process reads `SYSPAGE_ENTRY(qtime)->cycles_per_sec`.

- Warn when a fast cycle is strictly over 1 ms (`cycles_per_sec / 1000`)
- Miss when it is strictly over 2 ms (`cycles_per_sec / 500`)
- A cycle that lands on the budget stays in the lower class

The measured window is `ClockCycles()` around an optional stall spin and the profile step. The host simulator feeds a fake counter into the same function so the stall path is tested without QNX. A host run is not a real-time measurement.

A lower-priority spinner (the demo's `karate-ctl load`) is the moderate load. It must not create misses, because it cannot preempt priority 40. A miss in that window means the budget or the locking is wrong. The stall fault is a deliberate overrun on the control thread itself: the miss count goes to 1 and the state latches Failsafe.

## State machine

Failsafe is latched. Warning returns to Normal after 10 consecutive on-time cycles with no profile anomaly. Another warn in that window clears the streak.

From Normal or Warning, a deadline miss, an invalid sensor, or a critical profile anomaly enters Failsafe. While Failsafe is active the profile's `enter_failsafe` runs every fast cycle, so a later healthy sample cannot clear the safe outputs. Only `RESET` leaves Failsafe. The next cycle is evaluated again, so a still-present occlusion or a still-invalid sensor trips it immediately.

Deadline miss outranks a profile anomaly. A critical anomaly outranks a mere warn, so the state becomes Failsafe without incrementing the miss count.

## Profiles

`DeviceProfile` is the product boundary. The engine owns escalation. The profile owns the sample, the command, and what Failsafe forces.

- Vitals: HR, SpO2, NIBP on the fast cycle, temperature on the slow cycle. Sensor failure or HR outside 40..150 latches Failsafe, marks the sample invalid, and keeps the last in-range HR and SpO2 in the text line.
- Infusion: 25.00 ml/h by default. Delivered volume accumulates in 0.01 ml steps. Occlusion forces pressure to 300 mmHg, the command to 0 ml/h, and Failsafe. Reset clears the occlusion and keeps the volume already delivered.
- Pacemaker: sensed rate near 70 bpm, paced in AAI. Failsafe forces VVI at 60 bpm. The Relate advisor is outside this loop.
- Ventilator: a 1 s breath. Overpressure latches Failsafe, opens the expiratory path, and holds the blower at 0.
- Surgical supervisor: position tracks the setpoint and force stays at 2.00 N. A force limit or a frozen move latches Failsafe and publishes stop.
- Portable monitor: the vitals rules, plus a battery reading on the slow cycle. A low battery does not latch.

`docs/profiles.md` is the contract for adding another device class.

## `/dev/karate`

`read` returns one text line. The prefix is the same for every profile. The suffix is whatever that profile's `live_suffix` writes.

```text
state=Normal profile=vitals cycles=100 misses=0 lat_us=12/40/80 alarm=0 valid=1 hr=72 spo2=98 nibp=120/80 temp_c=36.6 last_hr=72 last_spo2=98 slow=1
```

`devctl` commands are the constants in `include/karate_devctl.h`. Payloads are the `repr(C)` blobs in `crates/karate-core/src/model.rs`. Both sides assert `status` 56 bytes, `metrics` 72, `sample` 84, and the shared snapshot 600 with `line_len` at offset 212.

| Command | Direction | Effect |
| --- | --- | --- |
| `GET_STATUS` | device to client | State, misses, latency in ns, alarm, valid |
| `GET_METRICS` | device to client | Same latency plus the raw cycle counts |
| `GET_SAMPLE` | device to client | The 84-byte sample. Unused channels are zero |
| `SET_SETPOINT` | client to device | `value_x100` in hundredths. The profile decides the unit and the accepted range |
| `INJECT_FAULT` | client to device | Fault code below. The control thread applies it on the next fast pulse |
| `RESET` | client to device | Operator acknowledge. Leaves Failsafe |
| `GET_INSIGHT` | device to client | 256-byte Relate summary. Copied from a buffer beside the snapshot. Empty unless the profile is pacemaker |

`SET_SETPOINT` units:

| Profile | Unit of `value_x100` | Accepted |
| --- | --- | --- |
| vitals, portable, pacemaker | bpm × 100 (`72` is `7200`) | Pacemaker keeps 50..120 and refuses the rest. Vitals and portable store HR as `value / 100` |
| infusion | ml/h × 100 | 0..1000 ml/h |
| ventilator | cmH2O × 100 | 5.00..40.00 |
| surgical | mm × 100 | 0..500.00 mm |

`INJECT_FAULT` codes:

| Code | Name | Who acts on it |
| --- | --- | --- |
| 1 | `stall` | Control thread spins past the 2 ms budget. Miss count increments |
| 2 | `sensor` | The profile returns `SensorInvalid` |
| 3 | `occlusion` | Infusion only. Other profiles leave it unused |
| 4 | `arrhythmia` | Pacemaker only |
| 5 | `overpressure` | Ventilator only |
| 6 | `force` | Surgical only |
| 7 | `motion` | Surgical only |

A fault the profile does not handle does not change the run state.

`GET_SAMPLE` channels, and which profile writes them:

| Field | Written by |
| --- | --- |
| `hr_bpm`, `spo2_pct`, `nibp_sys`, `nibp_dia`, `temp_c_x10` | Vitals and portable. Pacemaker writes sensed HR in `hr_bpm` |
| `setpoint_ml_h_x100`, `command_ml_h_x100`, `pressure_mmhg_x100`, `volume_ml_x100`, `occlusion` | Infusion. Ventilator and surgical also store their setpoint in `setpoint_ml_h_x100` |
| `paced_bpm` | Pacemaker |
| `paw_cmh2o_x100`, `tidal_ml_x100`, `blower_pct`, `expiratory_open` | Ventilator |
| `position_mm_x100`, `force_n_x100`, `stop` | Surgical |
| `battery_pct`, `power_state` | Portable. `power_state` is 1 for battery and 2 at 20% or below |

`karate-ctl status` uses `read` and `GET_METRICS`. `karate-ctl insight` uses `GET_INSIGHT`. The other subcommands are the matching `devctl`.
