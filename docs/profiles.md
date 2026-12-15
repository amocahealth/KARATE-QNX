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

The blobs in `include/karate_devctl.h` are shared. Prefer putting new numbers in the existing sample fields only when they already mean that quantity. A ventilator that needs extra channels should extend `SampleBlob` and the C struct in one change, then update the size asserts (`KARATE_SAMPLE_BYTES`, `KARATE_SHARED_BYTES`, and the `offset_of` checks). Do not append a field without updating both layouts.

## What the three unimplemented classes would add

These are the profile bodies only. None of them is shipped.

**Ventilator.** `on_fast` would track the pressure and volume phase of the current breath against the 10 ms cycle. `on_slow` would supervise the selected mode. Failsafe would command a known safe valve and blower state (open the expiratory path, stop the blower command) and latch until reset. Therapy modes, the valve driver, and the blower driver stay outside the core.

**Surgical safety supervisor.** `on_fast` would watch a motion deadline and a position or force limit supplied by the robot. Failsafe would publish a stop command and latch. Kinematics and tool logic stay outside. The core's job is the deadline and the fact that the stop is not cleared by the next sample.

**Portable monitor.** The same vitals profile, with `on_slow` reporting a power state and the alert pulse as the low-latency path. Battery management and the radio stay outside. The control thread's priority and the alert channel do not change.

## Faults the demo already injects

| Fault | Where it is handled | Result |
| --- | --- | --- |
| `stall` | Control thread spins past the 2 ms budget | Miss count increments, Failsafe latches |
| `sensor` | Profile returns `SensorInvalid` | Failsafe, sample marked invalid |
| `occlusion` | Infusion profile only | Command 0 ml/h, pressure 300 mmHg, Failsafe |

`stall` is the one that proves the clock. `sensor` and `occlusion` prove that a profile anomaly uses the same latch.
