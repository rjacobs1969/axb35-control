//! Settings as the window and the MCP server take them, the saved profiles, and what was applied
//! last, kept in `~/.config/axb35-control/config.json`. Settings become the helper's assignments here, and are
//! checked by the helper's own code before anything asks for root.

use axb35_helper::{Error, Request};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WattLimits {
    pub stapm: u32,
    pub slow: u32,
    pub fast: u32,
    pub apu: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Fan {
    Auto,
    Fixed { level: u8 },
    Curve { up: [u8; 5], down: [u8; 5] },
}

impl Fan {
    fn word(&self) -> String {
        let list = |v: &[u8; 5]| v.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(",");
        match self {
            Fan::Auto => "auto".into(),
            Fan::Fixed { level } => format!("fixed:{level}"),
            Fan::Curve { up, down } => format!("curve:{}/{}", list(up), list(down)),
        }
    }
}

/// What one apply changes; `None` leaves that part as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub limits: Option<WattLimits>,
    #[serde(default)]
    pub power_mode: Option<String>,
    /// Fans 1 and 2, which cool the chip.
    #[serde(default)]
    pub cpu_fans: Option<Fan>,
    /// Fan 3.
    #[serde(default)]
    pub system_fan: Option<Fan>,
}

impl Settings {
    pub fn to_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(mode) = &self.power_mode {
            args.push(format!("power_mode={mode}"));
        }
        if let Some(l) = self.limits {
            args.push(format!("limits={},{},{},{}", l.stapm, l.slow, l.fast, l.apu));
        }
        if let Some(fan) = self.cpu_fans {
            args.push(format!("fan1={}", fan.word()));
            args.push(format!("fan2={}", fan.word()));
        }
        if let Some(fan) = self.system_fan {
            args.push(format!("fan3={}", fan.word()));
        }
        args
    }

    /// The helper's request, with every check the helper makes.
    pub fn to_request(&self) -> Result<Request, Error> {
        Request::parse(&self.to_args())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    /// The profile's name, or "Custom" for settings applied from the window.
    pub name: String,
    pub settings: Settings,
    /// Seconds since 1970.
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub last_applied: Option<Applied>,
}

/// The gaming curve: never below 20 %, 40 % from 45 °C, 60 % from 55 °C, 80 % from
/// 68 °C, full speed from 80 °C, each 5 °C lower on the way down.
pub const GAMING_CURVE: Fan = Fan::Curve { up: [0, 45, 55, 68, 80], down: [0, 40, 50, 63, 75] };

pub fn builtin_profiles() -> Vec<Profile> {
    let profile = |name: &str, (stapm, slow, fast, apu), fans: Fan| Profile {
        name: name.into(),
        settings: Settings {
            limits: Some(WattLimits { stapm, slow, fast, apu }),
            power_mode: None,
            cpu_fans: Some(fans),
            system_fan: Some(fans),
        },
    };
    vec![
        profile("Quiet", (55, 55, 100, 70), Fan::Auto),
        profile("Balanced", (70, 70, 100, 70), Fan::Auto),
        profile("Gaming", (85, 85, 100, 85), GAMING_CURVE),
        profile("Performance", (120, 120, 140, 120), GAMING_CURVE),
    ]
}

impl Default for Config {
    fn default() -> Self {
        Config { profiles: builtin_profiles(), last_applied: None }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("axb35-control").join("config.json")
}

impl Config {
    /// The saved config, or the built-in profiles when there is none. A file that does not read
    /// is kept aside as `config.json.unreadable` rather than overwritten later.
    pub fn load(path: &Path) -> Config {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("axb35-control: {} does not read ({e}); starting from the built-in profiles", path.display());
                let _ = std::fs::rename(path, path.with_extension("json.unreadable"));
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temporary = path.with_extension("json.new");
        std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temporary, path)
    }

    /// Profiles need a name of their own and settings the helper takes.
    pub fn check_profiles(profiles: &[Profile]) -> Result<(), String> {
        for (i, p) in profiles.iter().enumerate() {
            let name = p.name.trim();
            if name.is_empty() || name.len() > 40 {
                return Err("a profile needs a name of 1-40 characters".into());
            }
            if profiles[..i].iter().any(|q| q.name.trim().eq_ignore_ascii_case(name)) {
                return Err(format!("two profiles are called '{name}'"));
            }
            if p.settings.to_args().is_empty() {
                return Err(format!("profile '{name}' changes nothing"));
            }
            p.settings.to_request().map_err(|e| format!("profile '{name}': {e}"))?;
        }
        Ok(())
    }

    /// Records settings as applied, merged over the ones applied before: parts left out stay as they
    /// were, and a new board power mode drops the earlier limits (the board may set its own).
    pub fn record(&mut self, name: &str, settings: &Settings, at: u64) {
        let mut merged = self.last_applied.as_ref().map(|a| a.settings.clone()).unwrap_or_default();
        if settings.power_mode.is_some() {
            merged.power_mode = settings.power_mode.clone();
            merged.limits = None;
        }
        merged.limits = settings.limits.or(merged.limits);
        merged.cpu_fans = settings.cpu_fans.or(merged.cpu_fans);
        merged.system_fan = settings.system_fan.or(merged.system_fan);
        self.last_applied = Some(Applied { name: name.to_owned(), settings: merged, at });
    }

    /// The profile of this name, case ignored.
    pub fn profile(&self, name: &str) -> Option<&Profile> {
        let name = name.trim();
        self.profiles.iter().find(|p| p.name.trim().eq_ignore_ascii_case(name))
    }

    /// Whether the limits in effect differ from the ones applied last: the chip forgets them on
    /// a reboot and may on sleep, and the board's power mode can set its own.
    pub fn limits_reset(&self, now: Option<&crate::sensors::Limits>) -> bool {
        let (Some(applied), Some(now)) = (self.last_applied.as_ref().and_then(|a| a.settings.limits), now) else {
            return false;
        };
        let off = |want: u32, have: f64| (f64::from(want) - have).abs() > 0.5;
        off(applied.stapm, now.stapm_w) || off(applied.slow, now.slow_w) || off(applied.fast, now.fast_w) || off(applied.apu, now.apu_w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::tests::Tree;

    #[test]
    fn the_builtin_profiles_pass_the_helpers_checks() {
        Config::check_profiles(&builtin_profiles()).unwrap();
        let gaming = &builtin_profiles()[2].settings;
        assert_eq!(
            gaming.to_args(),
            [
                "limits=85,85,100,85",
                "fan1=curve:0,45,55,68,80/0,40,50,63,75",
                "fan2=curve:0,45,55,68,80/0,40,50,63,75",
                "fan3=curve:0,45,55,68,80/0,40,50,63,75",
            ]
        );
    }

    #[test]
    fn bad_profiles_are_refused_before_they_are_saved() {
        let mut profiles = builtin_profiles();
        profiles[1].name = "quiet ".into();
        assert!(Config::check_profiles(&profiles).unwrap_err().contains("two profiles"));

        let mut profiles = builtin_profiles();
        profiles[0].settings.limits = Some(WattLimits { stapm: 150, slow: 150, fast: 150, apu: 150 });
        assert!(Config::check_profiles(&profiles).unwrap_err().contains("Quiet"));

        let empty = Profile { name: "Nothing".into(), settings: Settings::default() };
        assert!(Config::check_profiles(&[empty]).unwrap_err().contains("changes nothing"));

        let mut profiles = builtin_profiles();
        profiles[0].settings.power_mode = Some("turbo".into());
        assert!(Config::check_profiles(&profiles).is_err());
    }

    #[test]
    fn the_config_saves_and_loads_back_and_a_broken_file_is_kept_aside() {
        let tree = Tree::new("config");
        let path = tree.0.join("axb35-control/config.json");
        assert_eq!(Config::load(&path), Config::default());

        let mut config = Config::default();
        config.last_applied = Some(Applied { name: "Gaming".into(), settings: builtin_profiles()[2].settings.clone(), at: 1 });
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path), config);

        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert!(path.with_extension("json.unreadable").exists());
    }

    #[test]
    fn a_record_merges_over_the_last_and_a_power_mode_drops_the_old_limits() {
        let mut config = Config::default();
        let gaming = builtin_profiles()[2].settings.clone();
        config.record("Gaming", &gaming, 1);
        let fans_only = Settings { cpu_fans: Some(Fan::Fixed { level: 5 }), ..Settings::default() };
        config.record("Custom", &fans_only, 2);
        let last = config.last_applied.clone().unwrap();
        assert_eq!((last.name.as_str(), last.at), ("Custom", 2));
        assert_eq!(last.settings.limits, gaming.limits);
        assert_eq!(last.settings.cpu_fans, Some(Fan::Fixed { level: 5 }));
        assert_eq!(last.settings.system_fan, gaming.system_fan);

        config.record("Custom", &Settings { power_mode: Some("balanced".into()), ..Settings::default() }, 3);
        let last = config.last_applied.clone().unwrap();
        assert_eq!(last.settings.limits, None);
        assert_eq!(last.settings.power_mode.as_deref(), Some("balanced"));
        assert_eq!(config.profile(" gaming ").map(|p| p.name.as_str()), Some("Gaming"));
        assert!(config.profile("Turbo").is_none());
    }

    #[test]
    fn a_reset_is_seen_when_the_limits_in_effect_are_not_the_ones_applied() {
        let mut config = Config::default();
        let mut now = crate::sensors::Limits { stapm_w: 85.0, fast_w: 100.0, slow_w: 85.0, apu_w: 85.0, ..Default::default() };
        assert!(!config.limits_reset(Some(&now)));
        config.last_applied = Some(Applied { name: "Gaming".into(), settings: builtin_profiles()[2].settings.clone(), at: 1 });
        assert!(!config.limits_reset(Some(&now)));
        assert!(!config.limits_reset(None));
        now.stapm_w = 55.0;
        assert!(config.limits_reset(Some(&now)));
    }
}
