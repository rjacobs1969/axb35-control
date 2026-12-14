//! `axb35-helper`: applies power limits and fan settings as root.
//!
//! ```text
//! axb35-helper check ASSIGNMENT...   print the steps, change nothing (no root needed)
//! axb35-helper set ASSIGNMENT...     check everything, then make the steps (root, through pkexec)
//! axb35-helper version
//! ```
//!
//! The assignments are described in `lib.rs`. Nothing is changed unless every assignment passes
//! its checks. The steps run in a fixed order and stop at the first one that fails; the steps
//! before it stay made, and the error says how many there were.

use axb35_helper::{EC_ROOT, Request, Step};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "usage: axb35-helper check|set ASSIGNMENT... | version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("axb35-helper: {message}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some((command, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    match command.as_str() {
        "version" | "--version" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "check" => {
            let request = Request::parse(rest).map_err(|e| e.to_string())?;
            for step in request.steps() {
                println!("{step}");
            }
            Ok(())
        }
        "set" => {
            let request = Request::parse(rest).map_err(|e| e.to_string())?;
            if !effective_root() {
                return Err("'set' needs root: the app runs it through pkexec".into());
            }
            apply(&request.steps())
        }
        _ => Err(USAGE.into()),
    }
}

/// Whether the effective user is root, from /proc (this program has no libc binding).
fn effective_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            let line = status.lines().find(|l| l.starts_with("Uid:"))?;
            line.split_whitespace().nth(2).map(|euid| euid == "0")
        })
        .unwrap_or(false)
}

fn apply(steps: &[Step]) -> Result<(), String> {
    let writes = steps.iter().any(|s| matches!(s, Step::Write { .. }));
    if writes && !Path::new(EC_ROOT).is_dir() {
        return Err("the board's embedded controller driver (ec_su_axb35) is not loaded; nothing was changed".into());
    }
    for (done, step) in steps.iter().enumerate() {
        let failed = |why: String| format!("{step}: {why} ({done} of {} steps were made before it)", steps.len());
        match step {
            Step::Write { path, value } => std::fs::write(path, value).map_err(|e| failed(e.to_string()))?,
            Step::Run { program, args } => {
                let out = Command::new(program)
                    .args(args)
                    .env_clear()
                    .env("PATH", "/usr/bin")
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|e| failed(e.to_string()))?;
                let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
                if !out.status.success() || text.contains("Failed") || text.contains("failed") {
                    return Err(failed(format!("{}: {}", out.status, text.trim())));
                }
            }
        }
        println!("done: {step}");
    }
    Ok(())
}
