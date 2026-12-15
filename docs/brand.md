# Brand

KARATE-QNX is the shared clock and failsafe for simulated healthcare devices on QNX. The mark is a pulse inside a timing ring. The ring is the deadline. The trace is the plant.

It is not a clinical product and it does not connect to patients.

## Name

Write it `KARATE-QNX`. In a sentence, "KARATE-QNX". Do not expand the letters into a phrase. Do not write "Karate QNX" without the hyphen in titles.

The one-line description:

> One control loop. Six simulated devices. Failsafe stays latched until a person resets it.

## What to say

- The fast cycle is 10 ms. A miss latches Failsafe.
- Six profiles share that latch: vitals, infusion, pacemaker, ventilator, surgical supervisor, portable monitor.
- The pacemaker advisor reads a Relate graph and cannot override the latch.
- Sensors and plants are simulated so the timing can be measured on QEMU.

## What not to say

- Do not claim a clinical clearance, a patient connection, or a diagnosis.
- Do not call the advisor a doctor, a closed-loop therapy, or an autonomous medical device.
- Do not put another company's mark on the seal. QNX is the operating system the foundation runs on, named in the wordmark, not drawn inside the ring.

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
KARATE-QNX
```

## Voice

Short sentences. Name the cycle, the latch, and the profile. Prefer "latches Failsafe" to "ensures safety". Prefer "simulated" to "smart" when the value is generated in software.

A poster line that stays inside those rules:

> The deadline is the product. The device profile only decides what Failsafe holds.
