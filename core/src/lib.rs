//! What the window (`src-tauri`) and the MCP server (`mcp`) share: the readings ([`sensors`]), the
//! settings, profiles and config file ([`profiles`]), and the call of the privileged helper
//! ([`privileged`]).

pub mod privileged;
pub mod profiles;
pub mod sensors;

use profiles::{Applied, Config, Fan, Settings};
use serde::Serialize;

/// Everything the window shows and the MCP server's `get_status` returns.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    #[serde(flatten)]
    pub status: sensors::Status,
    pub helper: privileged::HelperInfo,
    pub last_applied: Option<Applied>,
    /// The limits in effect are not the ones applied last (a reboot or sleep reset them).
    pub limits_reset: bool,
}

pub fn report(roots: &sensors::Roots, config: &Config) -> Report {
    let status = sensors::read(roots);
    Report {
        limits_reset: config.limits_reset(status.limits.as_ref()),
        last_applied: config.last_applied.clone(),
        helper: privileged::info(),
        status,
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What to say about settings before or after applying them, with the board as it is now. The
/// helper refuses what is unsafe; these are what it lets through but should be known.
pub fn warnings(report: &Report, settings: &Settings) -> Vec<String> {
    let mut out = Vec::new();
    let cpu_fans_on_board = match settings.cpu_fans {
        Some(Fan::Auto) => true,
        Some(_) => false,
        None => report.status.ec.as_ref().is_some_and(|ec| ec.fans.iter().any(|f| f.id <= 2 && f.mode.as_deref() == Some("auto"))),
    };
    if settings.limits.is_some_and(|l| l.stapm > 85) && cpu_fans_on_board {
        out.push(
            "The sustained limit is above 85 W with the CPU fans on the board's own control, which let the chip reach 91-98 °C at 85 W on a Bosgame M5: put the CPU fans on a curve."
                .into(),
        );
    }
    if settings.cpu_fans == Some(Fan::Fixed { level: 0 }) {
        out.push("The CPU fans are set to 0 %: nothing moves air over the chip.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use profiles::{WattLimits, builtin_profiles};

    fn report_with_cpu_fans(mode: &str) -> Report {
        let fan = |id| sensors::Fan { id, mode: Some(mode.into()), ..Default::default() };
        Report {
            status: sensors::Status { ec: Some(sensors::Ec { fans: vec![fan(1), fan(2)], ..Default::default() }), ..Default::default() },
            helper: privileged::info(),
            last_applied: None,
            limits_reset: false,
        }
    }

    #[test]
    fn high_limits_warn_only_while_the_cpu_fans_stay_on_the_board() {
        let high = Settings { limits: Some(WattLimits { stapm: 100, slow: 100, fast: 120, apu: 100 }), ..Settings::default() };
        assert_eq!(warnings(&report_with_cpu_fans("auto"), &high).len(), 1);
        assert!(warnings(&report_with_cpu_fans("curve"), &high).is_empty());
        // Fans set in the same call count, not the ones running now.
        assert!(warnings(&report_with_cpu_fans("auto"), &builtin_profiles()[3].settings).is_empty());
        let off = Settings { cpu_fans: Some(Fan::Fixed { level: 0 }), ..Settings::default() };
        assert_eq!(warnings(&report_with_cpu_fans("curve"), &off).len(), 1);
    }
}
