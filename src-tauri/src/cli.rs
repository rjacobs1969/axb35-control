//! `axb35-control --apply PROFILE [--notify]`: applies a saved profile without opening the window,
//! for launchers, keyboard shortcuts and stream decks. It records the profile as the last applied,
//! as the window does; a window that is open reads the config file again and shows it.

use axb35_core::privileged;
use axb35_core::profiles::{self, Config, Fan, Settings};
use std::process::Command;

const USAGE: &str = "usage: axb35-control                            opens the window
       axb35-control --apply PROFILE [--notify]  applies a saved profile (name as in the window, case ignored)
                                                 without a window; --notify also shows a desktop notification";

/// Runs a command line of its own and answers the exit code, or `None` to open the window.
/// Arguments it does not know open the window, as before this existed.
pub fn run(args: &[String]) -> Option<i32> {
    let (first, rest) = args.split_first()?;
    Some(match first.as_str() {
        "--apply" => match parse(rest) {
            Ok((name, notify)) => apply(&name, notify),
            Err(e) => {
                eprintln!("axb35-control: {e}\n{USAGE}");
                2
            }
        },
        "--help" | "-h" => {
            println!("{USAGE}");
            0
        }
        "--version" => {
            println!("axb35-control {}", env!("CARGO_PKG_VERSION"));
            0
        }
        _ => return None,
    })
}

/// The profile's name and whether to notify.
fn parse(args: &[String]) -> Result<(String, bool), String> {
    let notify = args.iter().any(|a| a == "--notify");
    let names: Vec<&String> = args.iter().filter(|a| *a != "--notify").collect();
    match names.as_slice() {
        [name] if !name.trim().is_empty() && !name.starts_with("--") => Ok((name.trim().to_owned(), notify)),
        [] => Err("--apply needs a profile's name".into()),
        _ => Err(format!("--apply takes one profile's name (quote a name with spaces), not {names:?}")),
    }
}

fn apply(wanted: &str, notify: bool) -> i32 {
    let path = profiles::config_path();
    let Some(profile) = Config::load(&path).profile(wanted).cloned() else {
        let config = Config::load(&path);
        let names: Vec<&str> = config.profiles.iter().map(|p| p.name.as_str()).collect();
        let message = format!("no profile called '{wanted}'; the profiles are: {}", names.join(", "));
        return finish(notify, wanted, &profile_summary(None), Err(message));
    };
    let result = privileged::apply(&profile.settings);
    if result.is_ok() && !privileged::dry_run() {
        // Read again: the window may have saved while the helper ran.
        let mut config = Config::load(&path);
        config.record(&profile.name, &profile.settings, axb35_core::now());
        if let Err(e) = config.save(&path) {
            eprintln!("axb35-control: applied, but not recorded in {}: {e}", path.display());
        }
    }
    finish(notify, &profile.name, &profile_summary(Some(&profile.settings)), result)
}

fn finish(notify: bool, name: &str, summary: &str, result: Result<String, String>) -> i32 {
    let (code, title, body) = match result {
        Ok(output) => {
            println!("{output}");
            let done = if privileged::dry_run() { "Dry run, nothing changed" } else { "Applied" };
            (0, format!("{done}: {name}"), summary.to_owned())
        }
        Err(e) => {
            eprintln!("axb35-control: {e}");
            (1, format!("Not applied: {name}"), e)
        }
    };
    if notify {
        // Without a notification service the command line's output and exit code still tell.
        let _ = Command::new("notify-send")
            .args(["--app-name=AXB35 Control", "--icon=axb35-control", "--transient", "--expire-time=4000"])
            .args([&title, &body])
            .status();
    }
    code
}

/// One line on what a profile sets, for the notification.
fn profile_summary(settings: Option<&Settings>) -> String {
    let Some(s) = settings else { return String::new() };
    let fan = |fan: &Fan| match fan {
        Fan::Auto => "the board's control".to_owned(),
        Fan::Fixed { level } => format!("{} %", u32::from(*level) * 20),
        Fan::Curve { .. } => "a curve".to_owned(),
    };
    let mut parts = Vec::new();
    if let Some(l) = s.limits {
        parts.push(format!("{} W, bursts {} W", l.stapm, l.fast));
    }
    if let Some(mode) = &s.power_mode {
        parts.push(format!("board mode {mode}"));
    }
    match (s.cpu_fans, s.system_fan) {
        (Some(a), Some(b)) if a == b => parts.push(format!("fans on {}", fan(&a))),
        (cpu, system) => {
            parts.extend(cpu.map(|f| format!("CPU fans on {}", fan(&f))));
            parts.extend(system.map(|f| format!("system fan on {}", fan(&f))));
        }
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_window_opens_without_our_arguments() {
        assert_eq!(run(&[]), None);
        assert_eq!(run(&strings(&["--something-else"])), None);
    }

    #[test]
    fn apply_takes_one_name_and_an_optional_notify() {
        assert_eq!(parse(&strings(&["Gaming 100 W", "--notify"])), Ok(("Gaming 100 W".into(), true)));
        assert_eq!(parse(&strings(&["--notify", " quiet "])), Ok(("quiet".into(), true)));
        assert_eq!(parse(&strings(&["Gaming"])), Ok(("Gaming".into(), false)));
        assert!(parse(&strings(&[])).is_err());
        assert!(parse(&strings(&["Gaming", "100", "W"])).is_err());
        assert!(parse(&strings(&["--dry-run"])).is_err());
        assert_eq!(run(&strings(&["--apply"])), Some(2));
    }

    #[test]
    fn the_summary_says_what_a_profile_sets() {
        let curve = Fan::Curve { up: [0, 45, 55, 68, 80], down: [0, 40, 50, 63, 75] };
        let gaming = Settings {
            limits: Some(profiles::WattLimits { stapm: 100, slow: 100, fast: 120, apu: 100 }),
            power_mode: Some("performance".into()),
            cpu_fans: Some(curve),
            system_fan: Some(curve),
        };
        assert_eq!(profile_summary(Some(&gaming)), "100 W, bursts 120 W · board mode performance · fans on a curve");
        let mixed = Settings { cpu_fans: Some(Fan::Fixed { level: 3 }), system_fan: Some(Fan::Auto), ..Settings::default() };
        assert_eq!(profile_summary(Some(&mixed)), "CPU fans on 60 % · system fan on the board's control");
    }
}
