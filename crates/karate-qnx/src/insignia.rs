//! Insignia advisor. Cypher runs here, never inside the measured fast cycle.
//! The control thread only reads [`SuggestionSlot`].

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use karate_core::{
    parse_pace_line, Command, DeviceProfile, Engine, RunState, SharedSnap, PACE_MAX_BPM,
    PACE_MIN_BPM, PACE_SAFE_BPM,
};
use relate::{Database, Value};

const PATIENT_ID: &str = "demo";
/// A suggestion posted more than this many slow ticks ago is dropped.
const STALE_TICKS: u64 = 2;

pub struct SuggestionSlot {
    bpm: AtomicI32,
    tick: AtomicU64,
}

impl SuggestionSlot {
    pub fn new() -> Self {
        Self {
            bpm: AtomicI32::new(0),
            tick: AtomicU64::new(0),
        }
    }

    pub fn post(&self, bpm: i32, tick: u64) {
        if bpm == 0 {
            return;
        }
        self.tick.store(tick, Ordering::Release);
        self.bpm.store(bpm, Ordering::Release);
    }

    /// Takes a suggestion posted at `now` or at most [`STALE_TICKS`] earlier.
    pub fn take_if_fresh(&self, now: u64) -> Option<i32> {
        let bpm = self.bpm.swap(0, Ordering::AcqRel);
        if bpm == 0 {
            return None;
        }
        let posted = self.tick.load(Ordering::Acquire);
        if now.saturating_sub(posted) > STALE_TICKS {
            return None;
        }
        Some(bpm)
    }
}

impl Default for SuggestionSlot {
    fn default() -> Self {
        Self::new()
    }
}

struct Store {
    _db: Database,
    conn: relate::Connection,
}

pub struct Insignia {
    store: Option<Store>,
    seq: i64,
}

pub struct Advice {
    pub line: String,
    pub suggestion: Option<i32>,
}

impl Insignia {
    pub fn open(uri: &str) -> Self {
        let store = (|| -> relate::Result<Store> {
            let db = Database::open(uri)?;
            let mut conn = db.connect()?;
            seed(&mut conn)?;
            Ok(Store { _db: db, conn })
        })();
        match store {
            Ok(store) => Self {
                store: Some(store),
                seq: 0,
            },
            Err(err) => {
                eprintln!(
                    "relate graph unavailable ({err}); pacing continues on compiled-in limits"
                );
                Self {
                    store: None,
                    seq: 0,
                }
            }
        }
    }

    pub fn observe(&mut self, snap: &SharedSnap, tick: u64) -> Advice {
        let Some(fields) = parse_pace_line(snap.line_str()) else {
            return Advice {
                line: "rhythm=unknown suggested=0 accepted=0 events=0\n".to_string(),
                suggestion: None,
            };
        };
        let failsafe = snap.status.state == RunState::Failsafe as u32;
        let recent = self.recent();
        let recent_rr: Vec<i32> = recent.iter().map(|(rr, _)| *rr).collect();
        let hr = snap.sample.hr_bpm;
        let class = classify(hr, fields.rr_ms, &recent_rr);
        let suggested = suggest_bpm(class, hr, fields.paced, activity(tick));
        let recent_classes: Vec<&str> = recent.iter().map(|(_, class)| class.as_str()).collect();
        let confidence = confidence(class, &recent_classes);
        let in_band = (PACE_MIN_BPM..=PACE_MAX_BPM).contains(&suggested);
        let accepted = !failsafe && confidence >= 40 && in_band;
        let suggestion = if accepted { Some(suggested) } else { None };
        let mode = fields.mode;
        let applied = if failsafe {
            PACE_SAFE_BPM
        } else {
            fields.paced
        };
        self.record(Record {
            hr,
            rr_ms: fields.rr_ms,
            class,
            suggested,
            confidence,
            accepted,
            applied,
            mode: &mode,
            failsafe,
        });
        Advice {
            line: format!(
                "rhythm={class} suggested={suggested} accepted={} events={} score={}\n",
                u32::from(accepted),
                self.seq,
                score(class),
            ),
            suggestion,
        }
    }

    fn recent(&mut self) -> Vec<(i32, String)> {
        let Some(store) = self.store.as_mut() else {
            return Vec::new();
        };
        let result = store.conn.query_with_params(
            "MATCH (e:Event)-[:OBSERVED_ON]->(:Patient {id: $id})
             MATCH (e)-[:DETECTED_AS]->(r:Rhythm)
             RETURN e.rr_ms AS rr, r.class AS class
             ORDER BY e.seq DESC
             LIMIT 8",
            params(&[("id", Value::String(PATIENT_ID.into()))]),
        );
        let Ok(result) = result else {
            return Vec::new();
        };
        result
            .rows
            .iter()
            .filter_map(|row| {
                let rr = as_int(row.first()?)?;
                let class = as_string(row.get(1)?)?;
                Some((rr, class))
            })
            .collect()
    }

    fn record(&mut self, row: Record<'_>) -> bool {
        let Some(store) = self.store.as_mut() else {
            return false;
        };
        let seq = self.seq.saturating_add(1);
        if store.conn.begin().is_err() {
            return false;
        }
        let wrote = store.conn.query_with_params(
            "MATCH (p:Patient {id: $id})
             CREATE (e:Event {seq: $seq, hr: $hr, rr_ms: $rr})
             CREATE (e)-[:OBSERVED_ON]->(p)
             WITH e, p
             MERGE (r:Rhythm {class: $class})
             CREATE (e)-[:DETECTED_AS]->(r)
             CREATE (d:Decision {
               suggested_bpm: $suggested,
               confidence: $confidence,
               accepted: $accepted
             })
             CREATE (d)-[:BASED_ON]->(e)
             CREATE (d)-[:FOR]->(p)
             CREATE (t:Therapy {applied_bpm: $applied, mode: $mode, failsafe: $failsafe})
             CREATE (t)-[:APPLIED_TO]->(p)
             CREATE (t)-[:FROM]->(d)",
            params(&[
                ("id", Value::String(PATIENT_ID.into())),
                ("seq", Value::Int(seq)),
                ("hr", Value::Int(i64::from(row.hr))),
                ("rr", Value::Int(i64::from(row.rr_ms))),
                ("class", Value::String(row.class.into())),
                ("suggested", Value::Int(i64::from(row.suggested))),
                ("confidence", Value::Int(i64::from(row.confidence))),
                ("accepted", Value::Int(i64::from(u8::from(row.accepted)))),
                ("applied", Value::Int(i64::from(row.applied))),
                ("mode", Value::String(row.mode.into())),
                ("failsafe", Value::Int(i64::from(u8::from(row.failsafe)))),
            ]),
        );
        if wrote.is_err() {
            let _ = store.conn.rollback();
            return false;
        }
        if store.conn.commit().is_err() {
            let _ = store.conn.rollback();
            return false;
        }
        self.seq = seq;
        true
    }
}

struct Record<'a> {
    hr: i32,
    rr_ms: i32,
    class: &'a str,
    suggested: i32,
    confidence: i32,
    accepted: bool,
    applied: i32,
    mode: &'a str,
    failsafe: bool,
}

/// Host session: one advisor, one slot, stepped between fast cycles.
pub struct PaceLink {
    insignia: Insignia,
    slot: SuggestionSlot,
    pub insight: String,
    tick: u64,
}

impl PaceLink {
    pub fn open(uri: &str) -> Self {
        Self {
            insignia: Insignia::open(uri),
            slot: SuggestionSlot::new(),
            insight: String::new(),
            tick: 0,
        }
    }

    pub fn observe_snap(&mut self, snap: &SharedSnap) {
        let advice = self.insignia.observe(snap, self.tick);
        if let Some(bpm) = advice.suggestion {
            self.slot.post(bpm, self.tick);
        }
        self.insight = advice.line;
        self.tick = self.tick.saturating_add(1);
    }

    pub fn apply<P: DeviceProfile>(&self, engine: &mut Engine<P>) {
        let posted = self.tick.saturating_sub(1);
        let Some(bpm) = self.slot.take_if_fresh(posted) else {
            return;
        };
        if engine.state() == RunState::Failsafe {
            return;
        }
        engine.post(Command::Setpoint(bpm.saturating_mul(100)));
    }
}

fn seed(conn: &mut relate::Connection) -> relate::Result<()> {
    conn.query_with_params(
        "MERGE (p:Patient {id: $id})
         MERGE (lim:RateLimit {id: $id})
         SET lim.min_bpm = $min_bpm, lim.max_bpm = $max_bpm, lim.safe_bpm = $safe_bpm
         MERGE (p)-[:HAS_LIMIT]->(lim)",
        params(&[
            ("id", Value::String(PATIENT_ID.into())),
            ("min_bpm", Value::Int(i64::from(PACE_MIN_BPM))),
            ("max_bpm", Value::Int(i64::from(PACE_MAX_BPM))),
            ("safe_bpm", Value::Int(i64::from(PACE_SAFE_BPM))),
        ]),
    )?;
    Ok(())
}

fn params(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

fn activity(tick: u64) -> bool {
    tick % 4 >= 2
}

fn classify(hr: i32, rr_ms: i32, recent_rr: &[i32]) -> &'static str {
    let mut min_rr = rr_ms;
    let mut max_rr = rr_ms;
    for rr in recent_rr {
        min_rr = min_rr.min(*rr);
        max_rr = max_rr.max(*rr);
    }
    if !recent_rr.is_empty() && max_rr - min_rr > 80 {
        return "irregular";
    }
    if hr > 100 {
        "tachy"
    } else if hr < PACE_MIN_BPM {
        "brady"
    } else {
        "sinus"
    }
}

fn suggest_bpm(class: &str, hr: i32, paced: i32, active: bool) -> i32 {
    match class {
        "sinus" if active => clamp_bpm(hr.saturating_add(20)),
        "sinus" => clamp_bpm(hr.max(PACE_SAFE_BPM)),
        "brady" => PACE_SAFE_BPM,
        "tachy" | "irregular" => paced,
        _ => paced,
    }
}

fn clamp_bpm(bpm: i32) -> i32 {
    bpm.clamp(PACE_MIN_BPM, PACE_MAX_BPM)
}

fn confidence(class: &str, recent: &[&str]) -> i32 {
    if recent.len() >= 3 && recent.iter().take(3).all(|item| *item == class) {
        80
    } else {
        40
    }
}

fn score(class: &str) -> i32 {
    match class {
        "sinus" => 0,
        "brady" => 40,
        "tachy" => 70,
        "irregular" => 80,
        _ => 0,
    }
}

fn as_int(value: &Value) -> Option<i32> {
    match value {
        Value::Int(n) => i32::try_from(*n).ok(),
        _ => None,
    }
}

fn as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use karate_core::{FaultKind, PacemakerProfile};

    #[test]
    fn stale_suggestion_is_dropped() {
        let slot = SuggestionSlot::new();
        slot.post(70, 1);
        assert_eq!(slot.take_if_fresh(3), Some(70));
        slot.post(90, 1);
        assert_eq!(slot.take_if_fresh(4), None);
        assert_eq!(slot.take_if_fresh(4), None);
    }

    #[test]
    fn activity_suggestion_is_clamped_into_the_band() {
        assert_eq!(suggest_bpm("sinus", 70, 70, false), 70);
        assert_eq!(suggest_bpm("sinus", 70, 70, true), 90);
        assert_eq!(suggest_bpm("sinus", 105, 70, true), 120);
        assert_eq!(suggest_bpm("tachy", 180, 70, true), 70);
        assert_eq!(suggest_bpm("brady", 40, 70, false), 60);
        assert_eq!(clamp_bpm(40), 50);
        assert_eq!(clamp_bpm(140), 120);
    }

    #[test]
    fn graph_records_sinus_then_holds_rate_on_a_fast_run() {
        let mut insignia = Insignia::open(":memory:");
        let mut engine = Engine::new(PacemakerProfile::new(), 1_000_000_000);
        let snap = engine.snapshot();
        let first = insignia.observe(&snap, 0);
        assert_eq!(first.suggestion, Some(70));
        assert!(first.line.contains("rhythm=sinus"));
        assert!(first.line.contains("events=1"));
        assert!(first.line.contains("accepted=1"));

        let rest = insignia.observe(&engine.snapshot(), 1);
        assert_eq!(rest.suggestion, Some(70));
        let active = insignia.observe(&engine.snapshot(), 2);
        assert_eq!(active.suggestion, Some(90));
        assert!(active.line.contains("events=3"));

        engine.post(Command::Fault(FaultKind::Arrhythmia));
        let mut snap = engine.snapshot();
        for _ in 0..100 {
            snap = engine.step(500);
            if snap.status.state == RunState::Failsafe as u32 {
                break;
            }
        }
        assert_eq!(snap.status.state, RunState::Failsafe as u32);
        let latched = insignia.observe(&snap, 4);
        assert_eq!(latched.suggestion, None);
        assert!(latched.line.contains("accepted=0"));
        assert!(latched.line.contains("events=4"));
    }

    #[test]
    fn pace_link_applies_the_activity_rate_on_the_next_cycle() {
        let mut engine = Engine::new(PacemakerProfile::new(), 1_000_000_000);
        let mut link = PaceLink::open(":memory:");
        for index in 0..250 {
            if index % 100 == 0 {
                engine.on_slow();
                link.observe_snap(&engine.snapshot());
            }
            link.apply(&mut engine);
            engine.step(50_000);
        }
        assert_eq!(engine.state(), RunState::Normal);
        assert!(engine.snapshot().line_str().contains("paced=90"));
        assert!(link.insight.contains("rhythm=sinus"));
        assert!(link.insight.contains("accepted=1"));
    }
}
