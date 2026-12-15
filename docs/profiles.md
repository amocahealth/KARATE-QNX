# Adding a device class

A new healthcare device is another `DeviceProfile` plus a `ProfileId` arm. The deadline check, the Normal / Warning / Failsafe latch, the pulse thread, the alert pulse, and `/dev/karate` stay as they are.

Implement the trait in `crates/karate-core/src/profile.rs`:

- `on_fast` runs every 10 ms. Return `Anomaly::None`, `SensorInvalid`, or `Critical`. Do not change the run state here.
- `on_slow` runs every 1 s. Use it for a trend, a temperature, or a battery sample. It does not have its own deadline.
- `enter_failsafe` forces the safe outputs. The engine calls it on every fast cycle while the latch is held, so a later `on_fast` cannot undo it.
- `exit_failsafe` runs only after `RESET`.
- `set_setpoint` takes the hundredths value from `SET_SETPOINT` (`25.5` arrives as `2550`).
- `fill_sample` and `live_suffix` are what `GET_SAMPLE` and `read` show.

Then add the variant to `ProfileId`, the `Engine` construction in `crates/karate-qnx/src/platform/host.rs` and `nto.rs`, and a unit test that a critical return latches Failsafe and that `enter_failsafe` holds the safe command across a later healthy `on_fast`.

The blobs in `include/karate_devctl.h` are shared. Prefer putting new numbers in the existing sample fields only when they already mean that quantity. A profile that needs extra channels should extend `SampleBlob` and the C struct in one change, then update the size asserts (`KARATE_SAMPLE_BYTES`, `KARATE_SHARED_BYTES`, and the `offset_of` checks). Do not append a field without updating both layouts. Mode names and other short text belong in `live_suffix`, not in the sample blob.

## Vitals

`VitalsProfile` reports HR, SpO2, and NIBP on the fast cycle and temperature on the slow cycle. The defaults are HR 72, SpO2 98, NIBP 120/80, and 36.6 °C. `fault sensor`, or an HR outside 40..150, latches Failsafe, marks the sample invalid, and keeps the last in-range HR and SpO2 in the text line. `set_setpoint` stores heart rate as hundredths divided by 100.

## Infusion

`InfusionProfile` delivers 25.00 ml/h by default. Volume accumulates in 0.01 ml steps. `fault occlusion` forces pressure to 300 mmHg, the command to 0 ml/h, and Failsafe. Reset clears the occlusion and keeps the volume already delivered. `set_setpoint` accepts 0..1000 ml/h in hundredths.

## Pacemaker

`PacemakerProfile` simulates an ECG from a fixed resting interval (about 70 bpm) and paces in AAI. `hr_bpm` in the sample is the sensed rate. `paced_bpm` is the paced rate. Mode, rhythm, score, and RR stay in the status line.

Suggestions outside 50..120 bpm are refused and the last accepted rate stands. `fault arrhythmia` runs two 300 ms intervals and then a 300 ms pause. The pause returns `Anomaly::Critical` on the control thread. Failsafe forces VVI at 60 bpm. A later `on_fast` or setpoint cannot raise that rate. Reset clears the run and restores AAI at 70 bpm.

Insignia, in `crates/karate-qnx/src/insignia.rs`, is not part of the profile. It classifies the latest sample against the last eight Relate events and posts one rate:

- sinus at rest: `max(sensed, 60)`
- sinus with the activity phase (slow ticks 2 and 3 of every four): sensed + 20, clamped to 50..120
- brady: 60
- tachy or irregular: keep the current paced rate

Confidence is 80 when the last three stored classes agree, otherwise 40. Below 40, or while Failsafe is latched, nothing is posted. The graph still records the event, the decision (`accepted=0`), and the therapy. Host runs use `:memory:`. QNX opens the directory `pacemaker-graph` (JSON snapshot; the crate is built without the Parquet feature). If Relate fails to open, pacing continues on the compiled-in limits.

## Ventilator

`VentilatorProfile` runs a 1 second breath on the fast cycle. Inspiration is the first third. Airway pressure moves toward the setpoint (default 15.00 cmH2O, accepted from 5.00 to 40.00) and tidal volume accumulates during inspiration. Expiration opens the expiratory path and drops pressure toward 5.00 cmH2O. `on_slow` counts the selected PCV mode. `fault overpressure` returns `Anomaly::Critical`. Failsafe opens the expiratory path and holds the blower at 0. Reset clears the overpressure and allows the next breath. The valve driver and the blower driver stay outside the core.

## Surgical supervisor

`SurgicalProfile` starts with position and setpoint at 0.00 mm and force at 2.00 N. A new setpoint is tracked in 0.10 mm steps. `fault force` sets force to 15.00 N, above the 10.00 N limit, and returns Critical. `fault motion` freezes position. If the position is already at the setpoint, the fault arms a 10.00 mm move that does not advance. After 50 fast cycles still short of the setpoint, that returns Critical. Failsafe publishes stop and holds it. Reset clears the stop and keeps the position already reached. Kinematics and tool logic stay outside.

## Portable monitor

`PortableProfile` uses the vitals fast-cycle rules. Sensor failure or heart rate outside 40..150 latches Failsafe and keeps the last in-range heart rate. `on_slow` steps the battery down from 80. Power is `battery` above 20 and `low` at 20 or below. A low battery does not latch. Battery management and the radio stay outside. The control thread's priority and the alert channel do not change.

## Faults the demo already injects

| Fault | Where it is handled | Result |
| --- | --- | --- |
| `stall` | Control thread spins past the 2 ms budget | Miss count increments, Failsafe latches |
| `sensor` | Profile returns `SensorInvalid` | Failsafe, sample marked invalid |
| `occlusion` | Infusion profile only | Command 0 ml/h, pressure 300 mmHg, Failsafe |
| `arrhythmia` | Pacemaker profile only | Short run, then a pause, VVI at 60 bpm, Failsafe |
| `overpressure` | Ventilator profile only | Expiratory path open, blower 0, Failsafe |
| `force` | Surgical profile only | Force 15.00 N, stop published, Failsafe |
| `motion` | Surgical profile only | Position frozen, stop after 50 cycles, Failsafe |

`stall` is the one that proves the clock: `misses` increments. Every other row proves that a profile anomaly uses the same latch and leaves `misses` unchanged. A named fault on the wrong profile is a no-op.
