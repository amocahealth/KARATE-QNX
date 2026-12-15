use std::process::ExitCode;

use karate_core::{parse_x100, Command, FaultKind, ProfileId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    pub profile: ProfileId,
    pub cycles: u64,
    pub demo_fault: Option<FaultKind>,
    pub console: bool,
    pub ui: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleAction {
    Status,
    Insight,
    Post(Command),
    Quit,
}

pub enum Cli {
    Help,
    Run(Opts),
}

pub const KARATED_USAGE: &str = "\
karated --profile vitals|infusion|pacemaker|ventilator|surgical|portable [--cycles N] [--demo-fault stall|sensor|occlusion|arrhythmia|overpressure|force|motion]
karated --profile vitals|infusion|pacemaker|ventilator|surgical|portable --console
karated --profile vitals|infusion|pacemaker|ventilator|surgical|portable --ui

Host builds run a fast simulator and exit. QNX builds serve /dev/karate until killed.
--cycles is the host run length (default 300). A demo fault is injected near cycle 200.
--console is a paced host session. --ui serves http://127.0.0.1:4173.
Neither can be combined with the other, with --cycles, or with --demo-fault.
On QNX, use karate-ctl against /dev/karate instead of --console or --ui.
Commands: status, insight, fault warn|stall|sensor|occlusion|arrhythmia|overpressure|force|motion, setpoint <value>, reset, quit.
Setpoint units: heart rate for vitals, pacemaker, and portable; ml/h for infusion; cmH2O for ventilator; mm for surgical.
Pacemaker pacing accepts 50..120 bpm. The advisor reads a Relate graph off the fast cycle.
";

pub const CTL_USAGE: &str = "\
karate-ctl status
karate-ctl insight
karate-ctl fault stall|sensor|occlusion|arrhythmia|overpressure|force|motion
karate-ctl reset
karate-ctl setpoint <value>
karate-ctl load <seconds>

status reads /dev/karate and GET_METRICS.
insight reads the latest Relate summary. It does not run Cypher in the client.
setpoint is heart rate for vitals, pacemaker, and portable; ml/h for infusion; cmH2O for ventilator; mm for surgical.
load spins at priority 10 so it cannot preempt the control thread.
";

pub fn parse<I, S>(args: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut profile = None;
    let mut cycles = 300u64;
    let mut cycles_set = false;
    let mut demo_fault = None;
    let mut console = false;
    let mut ui = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg = arg.as_ref();
        if let Some(value) = arg.strip_prefix("--profile=") {
            profile = Some(parse_profile(value)?);
            continue;
        }
        match arg {
            "-h" | "--help" => return Ok(Cli::Help),
            "--profile" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--profile needs a known device profile".to_string())?;
                profile = Some(parse_profile(value.as_ref())?);
            }
            "--cycles" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--cycles needs a positive number".to_string())?;
                cycles = value
                    .as_ref()
                    .parse()
                    .map_err(|_| "--cycles needs a positive number".to_string())?;
                if cycles == 0 {
                    return Err("--cycles needs a positive number".to_string());
                }
                cycles_set = true;
            }
            "--console" => console = true,
            "--ui" => ui = true,
            "--demo-fault" => {
                let value = args.next().ok_or_else(|| {
                    "--demo-fault needs stall, sensor, occlusion, arrhythmia, overpressure, force, or motion".to_string()
                })?;
                demo_fault = Some(parse_fault(value.as_ref())?);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let profile = profile.ok_or_else(|| "--profile is required".to_string())?;
    if console && ui {
        return Err("--ui cannot be combined with --console".to_string());
    }
    if console && (cycles_set || demo_fault.is_some()) {
        return Err("--console cannot be combined with --cycles or --demo-fault".to_string());
    }
    if ui && (cycles_set || demo_fault.is_some()) {
        return Err("--ui cannot be combined with --cycles or --demo-fault".to_string());
    }
    Ok(Cli::Run(Opts {
        profile,
        cycles,
        demo_fault,
        console,
        ui,
    }))
}

/// One operator line from the host console. A blank line is ignored.
pub fn parse_console_line(line: &str) -> Result<Option<ConsoleAction>, String> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let verb = parts.next().unwrap_or("");
    let extra = |name: &str| format!("{name} takes no arguments");
    match verb {
        "status" => {
            if parts.next().is_some() {
                return Err(extra("status"));
            }
            Ok(Some(ConsoleAction::Status))
        }
        "insight" => {
            if parts.next().is_some() {
                return Err(extra("insight"));
            }
            Ok(Some(ConsoleAction::Insight))
        }
        "quit" => {
            if parts.next().is_some() {
                return Err(extra("quit"));
            }
            Ok(Some(ConsoleAction::Quit))
        }
        "reset" => {
            if parts.next().is_some() {
                return Err(extra("reset"));
            }
            Ok(Some(ConsoleAction::Post(Command::Reset)))
        }
        "fault" => {
            let name = parts.next().ok_or_else(|| {
                "fault needs warn, stall, sensor, occlusion, arrhythmia, overpressure, force, or motion".to_string()
            })?;
            if parts.next().is_some() {
                return Err("fault takes one argument".to_string());
            }
            if name == "warn" {
                return Ok(Some(ConsoleAction::Post(Command::LatencyWarn)));
            }
            match FaultKind::parse(name) {
                Some(FaultKind::None) | None => {
                    Err(
                        "fault needs warn, stall, sensor, occlusion, arrhythmia, overpressure, force, or motion"
                            .to_string(),
                    )
                }
                Some(fault) => Ok(Some(ConsoleAction::Post(Command::Fault(fault)))),
            }
        }
        "setpoint" => {
            let value = parts
                .next()
                .ok_or_else(|| "setpoint needs a value such as 25 or 25.5".to_string())?;
            if parts.next().is_some() {
                return Err("setpoint takes one value".to_string());
            }
            let parsed = parse_x100(value)
                .ok_or_else(|| "setpoint needs a value such as 25 or 25.5".to_string())?;
            Ok(Some(ConsoleAction::Post(Command::Setpoint(parsed))))
        }
        other => Err(format!("unknown command {other}")),
    }
}

fn parse_profile(name: &str) -> Result<ProfileId, String> {
    ProfileId::parse(name).ok_or_else(|| {
        "profile must be vitals, infusion, pacemaker, ventilator, surgical, or portable".to_string()
    })
}

fn parse_fault(name: &str) -> Result<FaultKind, String> {
    match FaultKind::parse(name) {
        Some(FaultKind::None) | None => {
            Err(
                "demo fault must be stall, sensor, occlusion, arrhythmia, overpressure, force, or motion"
                    .to_string(),
            )
        }
        Some(fault) => Ok(fault),
    }
}

pub fn karated_main() -> ExitCode {
    match parse(std::env::args().skip(1)) {
        Ok(Cli::Help) => {
            println!("{KARATED_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Run(opts)) => dispatch(opts),
        Err(err) => {
            eprintln!("{err}");
            eprintln!("{KARATED_USAGE}");
            ExitCode::from(2)
        }
    }
}

fn dispatch(opts: Opts) -> ExitCode {
    #[cfg(target_os = "nto")]
    {
        crate::platform::nto::serve(opts)
    }
    #[cfg(not(target_os = "nto"))]
    {
        crate::platform::host::simulate(opts)
    }
}

pub fn ctl_main() -> ExitCode {
    #[cfg(target_os = "nto")]
    {
        crate::platform::nto::ctl()
    }
    #[cfg(not(target_os = "nto"))]
    {
        crate::platform::host::ctl_unavailable()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_profile_cycles_and_fault() {
        let cli = parse([
            "--profile",
            "infusion",
            "--cycles",
            "20",
            "--demo-fault",
            "occlusion",
        ])
        .unwrap();
        match cli {
            Cli::Run(opts) => {
                assert_eq!(opts.profile, ProfileId::Infusion);
                assert_eq!(opts.cycles, 20);
                assert_eq!(opts.demo_fault, Some(FaultKind::Occlusion));
            }
            Cli::Help => panic!("expected a run"),
        }
    }

    #[test]
    fn rejects_a_missing_profile() {
        assert!(parse(["--cycles", "4"]).is_err());
    }

    #[test]
    fn parses_console_without_a_scripted_run() {
        let cli = parse(["--profile", "vitals", "--console"]).unwrap();
        match cli {
            Cli::Run(opts) => {
                assert!(opts.console);
                assert_eq!(opts.demo_fault, None);
            }
            Cli::Help => panic!("expected a run"),
        }
    }

    #[test]
    fn rejects_console_with_cycles_or_a_demo_fault() {
        assert!(parse(["--profile", "vitals", "--console", "--cycles", "20"]).is_err());
        assert!(parse([
            "--profile",
            "infusion",
            "--demo-fault",
            "occlusion",
            "--console",
        ])
        .is_err());
    }

    #[test]
    fn parses_ui_and_rejects_the_scripted_flags() {
        let cli = parse(["--profile", "infusion", "--ui"]).unwrap();
        match cli {
            Cli::Run(opts) => {
                assert!(opts.ui);
                assert!(!opts.console);
            }
            Cli::Help => panic!("expected a run"),
        }
        assert!(parse(["--profile", "vitals", "--ui", "--console"]).is_err());
        assert!(parse(["--profile", "vitals", "--ui", "--cycles", "20"]).is_err());
        assert!(parse(["--profile", "vitals", "--ui", "--demo-fault", "stall"]).is_err());
        assert!(parse(["--profile", "vitals", "--demo-fault", "warn"]).is_err());
    }

    #[test]
    fn parses_console_commands() {
        assert_eq!(parse_console_line("  ").unwrap(), None);
        assert_eq!(
            parse_console_line("status").unwrap(),
            Some(ConsoleAction::Status)
        );
        assert_eq!(
            parse_console_line("insight").unwrap(),
            Some(ConsoleAction::Insight)
        );
        assert_eq!(
            parse_console_line("quit").unwrap(),
            Some(ConsoleAction::Quit)
        );
        assert_eq!(
            parse_console_line("reset").unwrap(),
            Some(ConsoleAction::Post(Command::Reset))
        );
        assert_eq!(
            parse_console_line("fault occlusion").unwrap(),
            Some(ConsoleAction::Post(Command::Fault(FaultKind::Occlusion)))
        );
        assert_eq!(
            parse_console_line("fault warn").unwrap(),
            Some(ConsoleAction::Post(Command::LatencyWarn))
        );
        assert_eq!(
            parse_console_line("setpoint 25.5").unwrap(),
            Some(ConsoleAction::Post(Command::Setpoint(2_550)))
        );
        assert!(parse_console_line("fault").is_err());
        assert!(parse_console_line("setpoint").is_err());
        assert!(parse_console_line("nope").is_err());
    }
}
