# KARATE-QNX

Deterministic, safety-oriented real-time foundation for healthcare devices on QNX OS 8.0, written in Rust.

Built for the QNX Global Hackathon (Robotics & Medical).

KARATE-QNX is the timing, monitoring, and failsafe substrate those devices share. It is not a clinical product and it does not connect to patients. Sensor values and the infusion plant are simulated so the real-time behavior can be measured on QEMU.

## What the QNX build provides

- Fast (100 Hz) and slow (1 Hz) cycles driven by QNX timer pulses
- Deadline check on every fast cycle with `ClockCycles()` against a 1 ms warn budget and a 2 ms miss budget
- Latched state machine: Normal, then Warning, then Failsafe until an operator reset
- Priority-inheriting snapshot lock, a priority-40 control thread, and a priority-50 alert thread woken by a pulse
- Resource manager at `/dev/karate` with `read` and `devctl`
- Six profiles on that same core: vital signs, infusion, a simulated pacemaker, a ventilator, a surgical supervisor, and a portable monitor
- For the pacemaker, a lower-priority Insignia advisor reads a Relate graph and posts a pacing suggestion. The fast cycle never runs Cypher. Failsafe ignores the suggestion and paces at 60 bpm

## Layout

- `crates/karate-core` — deadlines, failsafe, profiles, and the `devctl` blobs. No QNX imports. `cargo test` runs here.
- `crates/karate-qnx` — `karated` and `karate-ctl`. Linux runs the same control loop on a fake cycle counter. QNX 8.0 uses Neutrino pulses, `ClockCycles()`, and `/dev/karate`.
- `include/karate_devctl.h` — C layout of the same blobs.
- `docs/architecture.md`, `docs/build.md`, `docs/profiles.md` — timing, the QNX build, and how to add a device class.

## Host check

```sh
cargo test --workspace
cargo run -p karate-qnx --bin karated -- --profile vitals
cargo run -p karate-qnx --bin karated -- --profile infusion --demo-fault occlusion
cargo run -p karate-qnx --bin karated -- --profile pacemaker
cargo run -p karate-qnx --bin karated -- --profile pacemaker --demo-fault arrhythmia
cargo run -p karate-qnx --bin karated -- --profile ventilator --demo-fault overpressure
cargo run -p karate-qnx --bin karated -- --profile surgical --demo-fault force
cargo run -p karate-qnx --bin karated -- --profile surgical --demo-fault motion
cargo run -p karate-qnx --bin karated -- --profile portable
cargo run -p karate-qnx --bin karated -- --profile infusion --console
cargo run -p karate-qnx --bin karated -- --profile infusion --ui
```

The batch host run prints one status line per hundred cycles and exits. `--console` paces that same loop at 10 ms and reads operator lines until `quit`. `--ui` serves the same session at <http://127.0.0.1:4173>.

On the panel, Late cycle enters Warning and clears after 10 on-time cycles. Each profile shows its own readings. Occlusion, arrhythmia, overpressure, force, and motion are enabled only for the profile that handles them. Reset returns to Normal. Infusion keeps the volume already delivered. Surgical keeps the position already reached.

```text
fault occlusion
reset
quit
```

The pacemaker run prints a status line (`paced`, `mode`, `rhythm`) and a Relate insight line (`rhythm`, `suggested`, `accepted`, `events`). Resting suggestions stay near 70 bpm. After a few slow steps the advisor asks for 90 bpm. `--demo-fault arrhythmia` latches Failsafe at 60 bpm in VVI and the insight line shows `accepted=0`. The host graph is in memory and disappears when the process exits. On QNX the same advisor keeps a directory store named `pacemaker-graph`.

The host binary does not create `/dev/karate`. `karate-ctl` does that only on QNX.

## QNX

Install the free QNX Everywhere SDP 8.0, boot the x86_64 QEMU image, then follow `docs/build.md`. On the target, as root:

```sh
karated --profile vitals
karate-ctl status
tools/demo.sh vitals
```

## License

MIT
