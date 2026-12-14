//! Changes go through the installed helper, run as root by pkexec. The polkit action that
//! `scripts/install-helper.sh` installs lets the user of the active desktop session run it
//! without a password, and nobody else.
//!
//! `AXB35_DRY_RUN=1` makes the app and the MCP server change nothing: an apply returns the steps it
//! would make.

use crate::profiles::Settings;
use axb35_helper::INSTALL_PATH;
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize)]
pub struct HelperInfo {
    pub installed: bool,
    pub path: &'static str,
    pub dry_run: bool,
}

pub fn dry_run() -> bool {
    std::env::var("AXB35_DRY_RUN").is_ok_and(|v| v == "1")
}

pub fn info() -> HelperInfo {
    HelperInfo { installed: Path::new(INSTALL_PATH).is_file(), path: INSTALL_PATH, dry_run: dry_run() }
}

/// The steps an apply of these settings makes, without making them.
pub fn plan(settings: &Settings) -> Result<Vec<String>, String> {
    let request = settings.to_request().map_err(|e| e.to_string())?;
    Ok(request.steps().iter().map(ToString::to_string).collect())
}

/// Applies the settings and returns what the helper reports (dry run with `AXB35_DRY_RUN=1`).
pub fn apply(settings: &Settings) -> Result<String, String> {
    apply_with(settings, dry_run())
}

/// Applies the settings, or with `dry_run` only lists the steps.
pub fn apply_with(settings: &Settings, dry_run: bool) -> Result<String, String> {
    let request = settings.to_request().map_err(|e| e.to_string())?;
    if request.is_empty() {
        return Err("nothing to change".into());
    }
    if dry_run {
        let steps: Vec<String> = request.steps().iter().map(|s| format!("would {s}")).collect();
        return Ok(format!("Dry run (AXB35_DRY_RUN=1), nothing changed:\n{}", steps.join("\n")));
    }
    if !Path::new(INSTALL_PATH).is_file() {
        return Err(format!("the helper is not installed at {INSTALL_PATH}: run scripts/install-helper.sh"));
    }
    let out = Command::new("pkexec")
        .arg(INSTALL_PATH)
        .arg("set")
        .args(request.to_args())
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("pkexec did not start: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    match out.status.code() {
        Some(0) => Ok(stdout),
        Some(126) => Err("not allowed: the authorization was dismissed".into()),
        Some(127) if !stderr.starts_with("axb35-helper:") => {
            Err(format!("not allowed by polkit (is the policy installed?): {stderr}"))
        }
        _ => Err(if stderr.is_empty() { format!("the helper failed ({})", out.status) } else { stderr }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::builtin_profiles;

    #[test]
    fn a_plan_lists_the_helpers_steps_and_bad_settings_never_reach_it() {
        let steps = plan(&builtin_profiles()[0].settings).unwrap();
        assert_eq!(steps[0], "run /usr/bin/ryzenadj --stapm-limit=55000 --slow-limit=55000 --apu-slow-limit=70000 --fast-limit=100000");
        assert_eq!(steps.len(), 4);

        let mut settings = builtin_profiles()[0].settings.clone();
        settings.limits.as_mut().unwrap().fast = 50;
        assert!(plan(&settings).is_err());
        assert!(apply(&settings).is_err());
        assert_eq!(apply(&Settings::default()).unwrap_err(), "nothing to change");
    }
}
