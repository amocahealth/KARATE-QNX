# Brand

Karate is a real-time control loop for robotics and AI. The mark is a pulse inside a timing ring. The ring is the deadline. The trace is the plant.

The reference runtime is QNX OS 8.0. The reference plants are simulated healthcare devices. Karate is not a clinical product and it does not connect to patients.

## Name

Write it `Karate`. In a sentence, "Karate". Do not write `KARATE-QNX`, `Karate QNX`, or `Karate-QNX` as the brand.

The repository, the crate `karate-qnx`, and the binaries stay on that spelling. Those are the QNX build, not the wordmark.

The one-line description:

> Real-time control for robotics and AI. Failsafe stays latched until a person resets it.

## What to say

- The fast cycle is 10 ms. A miss latches Failsafe.
- A profile owns the sample and the safe output. The engine owns the latch. That split is what a robot joint, a vision deadline, or an on-device model would reuse.
- Today, six profiles share that latch: vitals, infusion, pacemaker, ventilator, surgical supervisor, portable monitor.
- The pacemaker advisor reads a Relate graph and cannot override the latch.
- Sensors and plants are simulated so the timing can be measured on QEMU.

## What not to say

- Do not claim a shipped robot, a general model runtime, a clinical clearance, a patient connection, or a diagnosis.
- Do not call the advisor a doctor, a closed-loop therapy, or an autonomous medical device.
- Do not put another company's mark on the seal. Name QNX when you mean the reference operating system. Do not put it in the wordmark.

## Color

Taken from the host panel. Use these, not a second palette.

| Role | Hex | Use |
| --- | --- | --- |
| Field | `#12140f` | Background |
| Card | `#1b1e16` | Panels |
| Line | `#2c3024` | Borders |
| Ink | `#ebe6d6` | Trace, type |
| Olive | `#9cba73` | Normal, the ring |
| Amber | `#e0a24a` | Warning |
| Rust | `#d4533a` | Failsafe |

Normal is olive. Warning is amber. Failsafe is rust. Do not recolor the state meanings.

## Mark

| File | Use |
| --- | --- |
| [assets/mark.svg](../assets/mark.svg) | UI, small sizes, the host panel |
| [assets/karate-mark.jpg](../assets/karate-mark.jpg) | Square lockup, social, slides |
| [assets/karate-banner.jpg](../assets/karate-banner.jpg) | Wide key art. Six cards, one seal |

Leave clear space around the seal equal to the width of one tick. Do not add a drop shadow, a gradient, or a heart. Do not set the seal on white; it is drawn for the field color.

The wordmark sits to the right of the seal, tracked, in the ink color:

```text
Karate
```

## Voice

Short sentences. Name the cycle, the latch, and the profile. Prefer "latches Failsafe" to "ensures safety". Prefer "simulated" to "smart" when the value is generated in software.

A poster line that stays inside those rules:

> The deadline is the product. The device profile only decides what Failsafe holds.
