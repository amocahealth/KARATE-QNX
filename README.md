# Karate

![Karate: one timing seal and six device traces](assets/karate-banner.jpg)

Real-time control substrate for robotics and AI, written in Rust.

One control loop. A deadline miss latches Failsafe until a person resets it. The reference runtime is QNX OS 8.0. The reference plants are six simulated healthcare devices, so the latch can be measured on QEMU. Colors, the seal, and what not to claim are in [docs/brand.md](docs/brand.md).

Built for the QNX Global Hackathon (Robotics & Medical). The same loop is the piece a later hackathon can reuse for a robot joint, a vision deadline, or an on-device model: the profile owns the sample and the safe output, and the engine owns the latch.

Karate is not a clinical product and it does not connect to patients. The repository and the QNX crate stay named `karate-qnx`. The brand is Karate.

One control loop serves every profile. A fast cycle is 10 ms. A deadline miss, an invalid sensor, or a critical plant fault latches Failsafe until an operator reset. The profile decides the safe outputs. The engine decides when to latch.

## Profiles

| Profile | What a normal run shows | What Failsafe holds |
| --- | --- | --- |
| `vitals` | HR 72, SpO2 98, NIBP 120/80, temperature on the slow cycle | Alarm. Last in-range HR and SpO2 stay in the text line |
| `infusion` | 25.00 ml/h, volume accumulating | Command 0 ml/h, pressure 300 mmHg. Volume already delivered stays |
| `pacemaker` | Sensed rate near 70 bpm, AAI. The advisor may raise the paced rate to 90 | VVI at 60 bpm. The advisor is ignored |
| `ventilator` | 1 s breath, default pressure 15.00 cmH2O | Expiratory path open, blower 0 |
| `surgical` | Position tracking the setpoint, force 2.00 N | Stop published. Position already reached stays |
| `portable` | The vitals readings, battery counting down from 80 | Same latch as vitals. A low battery does not latch |

Profile behavior is specified in [docs/profiles.md](docs/profiles.md). Timing, threads, and `/dev/karate` are in [docs/architecture.md](docs/architecture.md). The QNX build is in [docs/build.md](docs/build.md).

## Host check

Host tests do not need the QNX SDP.

```sh
cargo test --workspace
cargo run -p karate-qnx --bin karated -- --profile infusion --demo-fault occlusion
cargo run -p karate-qnx --bin karated -- --profile pacemaker --demo-fault arrhythmia
cargo run -p karate-qnx --bin karated -- --profile infusion --ui
```

A batch run prints one status line per hundred cycles and exits. `--demo-fault` injects near cycle 200. The other plant faults are `stall`, `sensor`, `overpressure`, `force`, and `motion`. `stall` is the deadline miss. The rest are profile faults and do not increment `misses` unless the profile ignores them.

`--console` paces the same loop at 10 ms and reads operator lines until `quit`:

```text
status
insight
fault occlusion
setpoint 25.5
reset
quit
```

`--ui` serves that session at <http://127.0.0.1:4173>. Late cycle enters Warning and clears after 10 on-time cycles. Each profile draws its own readings. Occlusion, arrhythmia, overpressure, force, and motion stay disabled on the profiles that do not handle them.

The pacemaker batch run also prints a Relate insight line: `rhythm`, `suggested`, `accepted`, `events`. Resting suggestions stay near 70 bpm. After a few slow steps the advisor asks for 90. After arrhythmia, the insight line shows `accepted=0`. The host graph is in memory and disappears when the process exits. On QNX the same advisor keeps a directory store named `pacemaker-graph`.

The host binary does not create `/dev/karate`. `karate-ctl` does that only on QNX.

## Layout

- `crates/karate-core` — deadlines, failsafe, profiles, and the `devctl` blobs. No QNX imports. `cargo test` runs here.
- `crates/karate-qnx` — `karated` and `karate-ctl`. Linux runs the same control loop on a fake cycle counter. QNX 8.0 uses Neutrino pulses, `ClockCycles()`, and `/dev/karate`.
- `include/karate_devctl.h` — C layout of the same blobs.
- `crates/karate-qnx/src/insignia.rs` — the pacemaker advisor. It is the only code that runs Cypher.

## QNX

Install the free QNX Everywhere SDP 8.0, boot the x86_64 QEMU image, then follow [docs/build.md](docs/build.md). On the target, as root:

```sh
karated --profile vitals
karate-ctl status
tools/demo.sh vitals
```

`tools/demo.sh` also accepts `infusion`, `pacemaker`, `ventilator`, `surgical`, and `portable`. Every run proves the deadline with a priority-10 load and a stall. Pacemaker, ventilator, and surgical then inject their plant fault.

## License

MIT
