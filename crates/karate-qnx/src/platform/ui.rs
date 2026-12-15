use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use karate_core::{fmt_x100, ProfileId, RunState, SharedSnap, GOOD_CYCLES_TO_CLEAR_WARNING};

use crate::app::{parse_console_line, ConsoleAction};

pub const PANEL_ADDR: &str = "127.0.0.1:4173";

const PANEL_HTML: &str = include_str!("panel.html");

#[derive(Clone)]
pub struct PanelView {
    pub snap: SharedSnap,
    pub good_streak: u32,
    pub insight: String,
}

pub struct Reply {
    pub status: &'static str,
    pub content_type: &'static str,
    pub body: String,
}

pub fn start_panel(
    commands: Sender<ConsoleAction>,
    live: Arc<Mutex<PanelView>>,
) -> Result<(), String> {
    let listener =
        TcpListener::bind(PANEL_ADDR).map_err(|err| format!("panel {PANEL_ADDR} failed: {err}"))?;
    thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            handle_stream(&mut stream, &commands, &live);
        }
    });
    Ok(())
}

pub fn snap_json(view: &PanelView) -> String {
    let status = &view.snap.status;
    let sample = &view.snap.sample;
    let state = RunState::from_u32(status.state)
        .map(RunState::as_str)
        .unwrap_or("unknown");
    let profile = ProfileId::from_u32(status.profile)
        .map(ProfileId::as_str)
        .unwrap_or("unknown");
    let line = view.snap.line_str();
    format!(
        concat!(
            "{{\"state\":\"{state}\",\"profile\":\"{profile}\",",
            "\"cycles\":{cycles},\"misses\":{misses},",
            "\"alarm\":{alarm},\"valid\":{valid},",
            "\"lat_min_us\":{lat_min},\"lat_avg_us\":{lat_avg},\"lat_max_us\":{lat_max},",
            "\"good_streak\":{streak},\"clear_at\":{clear_at},",
            "\"hr_bpm\":{hr},\"spo2_pct\":{spo2},\"nibp_sys\":{sys},\"nibp_dia\":{dia},",
            "\"temp_c\":\"{temp}\",\"setpoint\":\"{setpoint}\",\"command\":\"{command}\",",
            "\"pressure\":\"{pressure}\",\"volume\":\"{volume}\",\"occlusion\":{occlusion},",
            "\"paced_bpm\":{paced},\"paw\":\"{paw}\",\"tidal\":\"{tidal}\",",
            "\"blower_pct\":{blower},\"expiratory_open\":{expiratory},",
            "\"position\":\"{position}\",\"force\":\"{force}\",\"stop\":{stop},",
            "\"battery_pct\":{battery},\"power\":\"{power}\",",
            "\"mode\":\"{mode}\",\"rhythm\":\"{rhythm}\",\"phase\":\"{phase}\",",
            "\"motion\":\"{motion}\",\"insight\":\"{insight}\"}}"
        ),
        state = state,
        profile = profile,
        cycles = status.cycles,
        misses = status.misses,
        alarm = bool_json(status.alarm != 0),
        valid = bool_json(status.sample_valid != 0),
        lat_min = status.lat_min_ns / 1_000,
        lat_avg = status.lat_avg_ns / 1_000,
        lat_max = status.lat_max_ns / 1_000,
        streak = view.good_streak,
        clear_at = GOOD_CYCLES_TO_CLEAR_WARNING,
        hr = sample.hr_bpm,
        spo2 = sample.spo2_pct,
        sys = sample.nibp_sys,
        dia = sample.nibp_dia,
        temp = temp_c(sample.temp_c_x10),
        setpoint = fmt_x100(sample.setpoint_ml_h_x100),
        command = fmt_x100(sample.command_ml_h_x100),
        pressure = fmt_x100(sample.pressure_mmhg_x100),
        volume = fmt_x100(sample.volume_ml_x100),
        occlusion = bool_json(sample.occlusion != 0),
        paced = sample.paced_bpm,
        paw = fmt_x100(sample.paw_cmh2o_x100),
        tidal = fmt_x100(sample.tidal_ml_x100),
        blower = sample.blower_pct,
        expiratory = bool_json(sample.expiratory_open != 0),
        position = fmt_x100(sample.position_mm_x100),
        force = fmt_x100(sample.force_n_x100),
        stop = bool_json(sample.stop != 0),
        battery = sample.battery_pct,
        power = json_escape(&line_token(line, "power")),
        mode = json_escape(&line_token(line, "mode")),
        rhythm = json_escape(&line_token(line, "rhythm")),
        phase = json_escape(&line_token(line, "phase")),
        motion = json_escape(&line_token(line, "motion")),
        insight = json_escape(view.insight.trim()),
    )
}

fn line_token(line: &str, key: &str) -> String {
    line.split_whitespace()
        .find_map(|token| {
            let (name, value) = token.split_once('=')?;
            (name == key).then(|| value.to_string())
        })
        .unwrap_or_default()
}

fn json_escape(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => {}
            other => out.push(other),
        }
    }
    out
}

pub fn route(
    method: &str,
    path: &str,
    body: &str,
    commands: &Sender<ConsoleAction>,
    live: &Mutex<PanelView>,
) -> Reply {
    match (method, path) {
        ("GET", "/") => Reply {
            status: "200 OK",
            content_type: "text/html; charset=utf-8",
            body: PANEL_HTML.to_string(),
        },
        ("GET", "/api/snap") => {
            let view = live.lock().unwrap_or_else(|err| err.into_inner()).clone();
            Reply {
                status: "200 OK",
                content_type: "application/json",
                body: snap_json(&view),
            }
        }
        ("POST", "/api/command") => match parse_console_line(body) {
            Ok(Some(action)) => {
                if commands.send(action).is_err() {
                    plain("400 Bad Request", "session closed\n")
                } else {
                    Reply {
                        status: "204 No Content",
                        content_type: "text/plain; charset=utf-8",
                        body: String::new(),
                    }
                }
            }
            Ok(None) => plain("400 Bad Request", "empty command\n"),
            Err(err) => plain("400 Bad Request", &format!("{err}\n")),
        },
        _ => plain("404 Not Found", "not found\n"),
    }
}

fn plain(status: &'static str, body: &str) -> Reply {
    Reply {
        status,
        content_type: "text/plain; charset=utf-8",
        body: body.to_string(),
    }
}

fn bool_json(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn temp_c(x10: i32) -> String {
    format!("{}.{}", x10 / 10, x10.unsigned_abs() % 10)
}

fn handle_stream(
    stream: &mut TcpStream,
    commands: &Sender<ConsoleAction>,
    live: &Mutex<PanelView>,
) {
    let Some(raw) = read_http(stream) else {
        return;
    };
    let reply = match split_request(&raw) {
        Some((method, path, body)) => route(method, path, body, commands, live),
        None => plain("400 Bad Request", "bad request\n"),
    };
    write_reply(stream, &reply);
}

fn read_http(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        if buf.len() > 16 * 1024 {
            return None;
        }
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if http_complete(&buf) {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        None
    } else {
        String::from_utf8(buf).ok()
    }
}

fn http_complete(buf: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(buf) else {
        return false;
    };
    let Some(idx) = text.find("\r\n\r\n") else {
        return false;
    };
    let have = text.len() - idx - 4;
    have >= content_length(&text[..idx]).unwrap_or(0)
}

fn content_length(head: &str) -> Option<usize> {
    for line in head.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            return value.trim().parse().ok();
        }
    }
    None
}

fn split_request(raw: &str) -> Option<(&str, &str, &str)> {
    let (head, rest) = raw.split_once("\r\n\r\n")?;
    let request = head.lines().next()?;
    let mut parts = request.split_whitespace();
    let method = parts.next()?;
    let path = parts.next()?.split('?').next()?;
    let body = match content_length(head) {
        Some(n) => {
            let n = n.min(rest.len());
            &rest[..n]
        }
        None => rest,
    };
    Some((method, path, body))
}

fn write_reply(stream: &mut TcpStream, reply: &Reply) {
    let header = format!(
        "HTTP/1.0 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        reply.status,
        reply.content_type,
        reply.body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(reply.body.as_bytes());
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use karate_core::{Command, Engine, InfusionProfile};

    use super::*;

    fn infusion_view(streak: u32) -> PanelView {
        let engine = Engine::new(InfusionProfile::new(), 1_000_000_000);
        PanelView {
            snap: engine.snapshot(),
            good_streak: streak,
            insight: String::new(),
        }
    }

    #[test]
    fn snap_json_names_state_streak_and_infusion_fields() {
        let json = snap_json(&infusion_view(3));
        assert!(json.contains("\"state\":\"Normal\""));
        assert!(json.contains("\"profile\":\"infusion\""));
        assert!(json.contains("\"good_streak\":3"));
        assert!(json.contains("\"clear_at\":10"));
        assert!(json.contains("\"setpoint\":\"25.00\""));
        assert!(json.contains("\"occlusion\":false"));
        assert!(json.contains("\"insight\":\"\""));
    }

    #[test]
    fn snap_json_names_ventilator_and_pacemaker_channels() {
        let vent = Engine::new(karate_core::VentilatorProfile::new(), 1_000_000_000);
        let mut view = infusion_view(0);
        view.snap = vent.snapshot();
        let json = snap_json(&view);
        assert!(json.contains("\"profile\":\"ventilator\""));
        assert!(json.contains("\"paw\":\"5.00\""));
        assert!(json.contains("\"phase\":\"exp\""));

        let pace = Engine::new(karate_core::PacemakerProfile::new(), 1_000_000_000);
        view.snap = pace.snapshot();
        view.insight = "rhythm=sinus suggested=70 accepted=1 events=1\n".to_string();
        let json = snap_json(&view);
        assert!(json.contains("\"profile\":\"pacemaker\""));
        assert!(json.contains("\"paced_bpm\":70"));
        assert!(json.contains("\"mode\":\"AAI\""));
        assert!(json.contains("\"rhythm\":\"sinus\""));
        assert!(json.contains("\"insight\":\"rhythm=sinus suggested=70 accepted=1 events=1\""));
    }

    #[test]
    fn command_route_posts_a_late_cycle() {
        let (tx, rx) = mpsc::channel();
        let live = Mutex::new(infusion_view(0));
        let reply = route("POST", "/api/command", "fault warn\n", &tx, &live);
        assert_eq!(reply.status, "204 No Content");
        assert_eq!(
            rx.try_recv().unwrap(),
            ConsoleAction::Post(Command::LatencyWarn)
        );
        let missing = route("GET", "/missing", "", &tx, &live);
        assert_eq!(missing.status, "404 Not Found");
        let page = route("GET", "/", "", &tx, &live);
        assert!(page.body.contains("KARATE-QNX"));
    }
}
