use std::process::ExitCode;

use karate_core::{FaultKind, ProfileId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    pub profile: ProfileId,
    pub cycles: u64,
    pub demo_fault: Option<FaultKind>,
}

pub enum Cli {
    Help,
    Run(Opts),
}

pub const KARATED_USAGE: &str = "\
karated --profile vitals|infusion [--cycles N] [--demo-fault stall|sensor|occlusion]

Host builds run a fast simulator and exit. QNX builds serve /dev/karate until killed.
--cycles is the host run length (default 300). A demo fault is injected near cycle 200.
Setpoint units: heart rate for vitals, ml/h for infusion (25 or 25.5).
";

pub const CTL_USAGE: &str = "\
karate-ctl status
karate-ctl fault stall|sensor|occlusion
karate-ctl reset
karate-ctl setpoint <value>
karate-ctl load <seconds>

status reads /dev/karate and GET_METRICS.
setpoint is heart rate for vitals and ml/h for infusion.
load spins at priority 10 so it cannot preempt the control thread.
";

pub fn parse<I, S>(args: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut profile = None;
    let mut cycles = 300u64;
    let mut demo_fault = None;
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
                    .ok_or_else(|| "--profile needs vitals or infusion".to_string())?;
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
            }
            "--demo-fault" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--demo-fault needs stall, sensor, or occlusion".to_string())?;
                demo_fault = Some(parse_fault(value.as_ref())?);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let profile = profile.ok_or_else(|| "--profile is required".to_string())?;
    Ok(Cli::Run(Opts {
        profile,
        cycles,
        demo_fault,
    }))
}

fn parse_profile(name: &str) -> Result<ProfileId, String> {
    ProfileId::parse(name).ok_or_else(|| "profile must be vitals or infusion".to_string())
}

fn parse_fault(name: &str) -> Result<FaultKind, String> {
    match FaultKind::parse(name) {
        Some(FaultKind::None) | None => {
            Err("demo fault must be stall, sensor, or occlusion".to_string())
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
}
