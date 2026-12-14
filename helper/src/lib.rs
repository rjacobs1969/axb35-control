//! What the privileged helper may do, and in which order.
//!
//! The helper takes assignments on its command line. It checks every one of them before it
//! changes anything, then turns them into a fixed list of steps: writes to the board's embedded
//! controller driver (`ec_su_axb35`) and one `ryzenadj` call for the power limits. The paths and
//! the program are constants. The caller supplies only numbers and a few words, each checked
//! against a closed list or a range.
//!
//! The app uses this crate too, so it can check a request before it asks for root.
//!
//! | assignment | meaning |
//! |---|---|
//! | `limits=STAPM,SLOW,FAST,APU` | power limits in whole watts (`ryzenadj --stapm-limit --slow-limit --fast-limit --apu-slow-limit`) |
//! | `power_mode=quiet\|balanced\|performance` | the board's own power mode |
//! | `fanN=auto` | fan N under the board's own control (1 and 2: CPU fans, 3: system fan) |
//! | `fanN=fixed:L` | fan N at level L (0 off, 1 20 %, 2 40 %, 3 60 %, 4 80 %, 5 100 %) |
//! | `fanN=curve:U1,U2,U3,U4,U5/D1,D2,D3,D4,D5` | the driver's curve: up to level i at Ui °C, down from level i at Di °C |

use std::fmt;

/// The program that sets the power limits, called by absolute path with an empty environment.
pub const RYZENADJ: &str = "/usr/bin/ryzenadj";
/// The class directory of the board's embedded controller driver.
pub const EC_ROOT: &str = "/sys/class/ec_su_axb35";
/// Where the install script puts the helper; the polkit action names this path.
pub const INSTALL_PATH: &str = "/usr/local/libexec/axb35-control/axb35-helper";

/// Sustained limits (STAPM, slow, APU), in watts. 120 W is the board's own performance mode.
pub const SUSTAINED_W: (u32, u32) = (25, 120);
/// The fast (burst) limit, in watts.
pub const FAST_W: (u32, u32) = (25, 140);
/// A curve must reach full speed at this board temperature or lower (the driver's own default
/// curve goes to full speed at 97 °C; the chip throttles at 98 °C).
pub const CURVE_TOP_MAX_C: u8 = 97;
/// Fans 1 and 2 cool the chip, fan 3 is the system fan.
pub const FANS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn err<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error(message.into()))
}

/// The chip's power limits, in whole watts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub stapm_w: u32,
    pub slow_w: u32,
    pub fast_w: u32,
    pub apu_w: u32,
}

impl Limits {
    pub fn check(&self) -> Result<(), Error> {
        let rows = [
            ("sustained (STAPM)", self.stapm_w, SUSTAINED_W),
            ("slow", self.slow_w, SUSTAINED_W),
            ("APU", self.apu_w, SUSTAINED_W),
            ("fast", self.fast_w, FAST_W),
        ];
        for (name, value, (low, high)) in rows {
            if !(low..=high).contains(&value) {
                return err(format!("the {name} limit, {value} W, is outside {low}-{high} W"));
            }
        }
        if self.fast_w < self.slow_w || self.fast_w < self.stapm_w {
            return err(format!(
                "the fast limit ({} W) must be at least the sustained and slow limits",
                self.fast_w
            ));
        }
        Ok(())
    }

    /// `ryzenadj`'s arguments, in milliwatts.
    pub fn ryzenadj_args(&self) -> Vec<String> {
        vec![
            format!("--stapm-limit={}", self.stapm_w * 1000),
            format!("--slow-limit={}", self.slow_w * 1000),
            format!("--apu-slow-limit={}", self.apu_w * 1000),
            format!("--fast-limit={}", self.fast_w * 1000),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    Quiet,
    Balanced,
    Performance,
}

impl PowerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PowerMode::Quiet => "quiet",
            PowerMode::Balanced => "balanced",
            PowerMode::Performance => "performance",
        }
    }

    pub fn parse(word: &str) -> Result<Self, Error> {
        match word {
            "quiet" => Ok(PowerMode::Quiet),
            "balanced" => Ok(PowerMode::Balanced),
            "performance" => Ok(PowerMode::Performance),
            _ => err(format!("unknown power mode '{word}' (quiet, balanced or performance)")),
        }
    }
}

/// The driver's curve. It checks the board temperature once a second and moves one level at a
/// time: up to level i when the temperature is at least `up[i - 1]`, down from level i when it is
/// at most `down[i - 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Curve {
    pub up: [u8; 5],
    pub down: [u8; 5],
}

impl Curve {
    pub fn check(&self) -> Result<(), Error> {
        for (name, values) in [("up", &self.up), ("down", &self.down)] {
            if let Some(v) = values.iter().find(|&&v| v > 100) {
                return err(format!("{v} °C in the {name} curve is over 100 °C"));
            }
            if values.windows(2).any(|w| w[1] < w[0]) {
                return err(format!("the {name} curve must not fall from one level to the next"));
            }
        }
        for level in 0..5 {
            let (up, down) = (self.up[level], self.down[level]);
            // Both 0: the level is never left downwards (level 1 at 0/0 keeps the fan from stopping).
            if down >= up && !(up == 0 && down == 0) {
                return err(format!(
                    "level {}: the down temperature ({down} °C) must be lower than the up temperature ({up} °C), or the fan swings between levels",
                    level + 1
                ));
            }
        }
        if self.up[4] > CURVE_TOP_MAX_C {
            return err(format!(
                "full speed (level 5) must start at {CURVE_TOP_MAX_C} °C or lower, not {} °C",
                self.up[4]
            ));
        }
        Ok(())
    }

    fn list(values: &[u8; 5]) -> String {
        values.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanSetting {
    Auto,
    Fixed(u8),
    Curve(Curve),
}

impl FanSetting {
    pub fn check(&self) -> Result<(), Error> {
        match self {
            FanSetting::Auto => Ok(()),
            FanSetting::Fixed(level) if *level <= 5 => Ok(()),
            FanSetting::Fixed(level) => err(format!("fan level {level} is not 0-5")),
            FanSetting::Curve(curve) => curve.check(),
        }
    }

    fn word(&self) -> String {
        match self {
            FanSetting::Auto => "auto".into(),
            FanSetting::Fixed(level) => format!("fixed:{level}"),
            FanSetting::Curve(c) => format!("curve:{}/{}", Curve::list(&c.up), Curve::list(&c.down)),
        }
    }
}

/// Everything one call of the helper changes. Fields left `None` stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Request {
    pub limits: Option<Limits>,
    pub power_mode: Option<PowerMode>,
    /// Fans 1, 2 and 3.
    pub fans: [Option<FanSetting>; FANS],
}

/// One change, as the helper makes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Write { path: String, value: String },
    Run { program: &'static str, args: Vec<String> },
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Write { path, value } => write!(f, "write '{value}' to {path}"),
            Step::Run { program, args } => write!(f, "run {program} {}", args.join(" ")),
        }
    }
}

fn number<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, Error> {
    // Digits only: no signs, spaces or anything else a number parser might let through.
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) || text.len() > 6 {
        return err(format!("'{text}' is not a {what}"));
    }
    text.parse().or_else(|_| err(format!("'{text}' is not a {what}")))
}

fn five(text: &str) -> Result<[u8; 5], Error> {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != 5 {
        return err(format!("'{text}' needs five temperatures"));
    }
    let mut out = [0u8; 5];
    for (slot, part) in out.iter_mut().zip(parts) {
        *slot = number(part, "temperature")?;
    }
    Ok(out)
}

fn fan_setting(text: &str) -> Result<FanSetting, Error> {
    let setting = if text == "auto" {
        FanSetting::Auto
    } else if let Some(level) = text.strip_prefix("fixed:") {
        FanSetting::Fixed(number(level, "fan level")?)
    } else if let Some(curve) = text.strip_prefix("curve:") {
        let Some((up, down)) = curve.split_once('/') else {
            return err("a curve is curve:UP1,…,UP5/DOWN1,…,DOWN5");
        };
        FanSetting::Curve(Curve { up: five(up)?, down: five(down)? })
    } else {
        return err(format!("unknown fan setting '{text}' (auto, fixed:LEVEL or curve:UP/DOWN)"));
    };
    setting.check()?;
    Ok(setting)
}

impl Request {
    /// Reads assignments and checks all of them. Nothing is changed by this.
    pub fn parse<S: AsRef<str>>(args: &[S]) -> Result<Request, Error> {
        let mut request = Request::default();
        if args.is_empty() {
            return err("nothing to change");
        }
        for arg in args {
            let arg = arg.as_ref();
            let Some((key, value)) = arg.split_once('=') else {
                return err(format!("'{arg}' is not an assignment (key=value)"));
            };
            match key {
                "limits" => {
                    if request.limits.is_some() {
                        return err("limits given twice");
                    }
                    let parts: Vec<&str> = value.split(',').collect();
                    let [stapm, slow, fast, apu] = parts[..] else {
                        return err("limits=STAPM,SLOW,FAST,APU (four whole watts)");
                    };
                    let limits = Limits {
                        stapm_w: number(stapm, "number of watts")?,
                        slow_w: number(slow, "number of watts")?,
                        fast_w: number(fast, "number of watts")?,
                        apu_w: number(apu, "number of watts")?,
                    };
                    limits.check()?;
                    request.limits = Some(limits);
                }
                "power_mode" => {
                    if request.power_mode.is_some() {
                        return err("power_mode given twice");
                    }
                    request.power_mode = Some(PowerMode::parse(value)?);
                }
                "fan1" | "fan2" | "fan3" => {
                    let index = usize::from(key.as_bytes()[3] - b'1');
                    if request.fans[index].is_some() {
                        return err(format!("{key} given twice"));
                    }
                    request.fans[index] = Some(fan_setting(value)?);
                }
                _ => return err(format!("unknown key '{key}' (limits, power_mode, fan1, fan2, fan3)")),
            }
        }
        Ok(request)
    }

    /// The assignments that [`Request::parse`] reads back as this request.
    pub fn to_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(mode) = self.power_mode {
            args.push(format!("power_mode={}", mode.as_str()));
        }
        if let Some(l) = self.limits {
            args.push(format!("limits={},{},{},{}", l.stapm_w, l.slow_w, l.fast_w, l.apu_w));
        }
        for (index, fan) in self.fans.iter().enumerate() {
            if let Some(setting) = fan {
                args.push(format!("fan{}={}", index + 1, setting.word()));
            }
        }
        args
    }

    pub fn is_empty(&self) -> bool {
        self.limits.is_none() && self.power_mode.is_none() && self.fans.iter().all(Option::is_none)
    }

    /// The steps, in the order they are made. The power mode comes before the limits because the
    /// board may set its own limits when its mode changes. A curve is written before the fan is
    /// switched to it, and a fixed fan is switched before its level is set.
    pub fn steps(&self) -> Vec<Step> {
        let mut steps = Vec::new();
        let write = |path: String, value: String| Step::Write { path, value };
        if let Some(mode) = self.power_mode {
            steps.push(write(format!("{EC_ROOT}/apu/power_mode"), mode.as_str().into()));
        }
        if let Some(limits) = self.limits {
            steps.push(Step::Run { program: RYZENADJ, args: limits.ryzenadj_args() });
        }
        for (index, fan) in self.fans.iter().enumerate() {
            let dir = format!("{EC_ROOT}/fan{}", index + 1);
            match fan {
                None => {}
                Some(FanSetting::Auto) => steps.push(write(format!("{dir}/mode"), "auto".into())),
                Some(FanSetting::Fixed(level)) => {
                    steps.push(write(format!("{dir}/mode"), "fixed".into()));
                    steps.push(write(format!("{dir}/level"), level.to_string()));
                }
                Some(FanSetting::Curve(curve)) => {
                    steps.push(write(format!("{dir}/rampup_curve"), Curve::list(&curve.up)));
                    steps.push(write(format!("{dir}/rampdown_curve"), Curve::list(&curve.down)));
                    steps.push(write(format!("{dir}/mode"), "curve".into()));
                }
            }
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAMING: &str = "curve:0,45,55,68,80/0,40,50,63,75";

    fn parse(args: &[&str]) -> Result<Request, Error> {
        Request::parse(args)
    }

    #[test]
    fn the_power_steps_make_the_expected_ryzenadj_line() {
        let request = parse(&["limits=85,85,100,85"]).unwrap();
        assert_eq!(
            request.steps(),
            vec![Step::Run {
                program: RYZENADJ,
                args: vec![
                    "--stapm-limit=85000".into(),
                    "--slow-limit=85000".into(),
                    "--apu-slow-limit=85000".into(),
                    "--fast-limit=100000".into(),
                ],
            }]
        );
        for line in ["limits=55,55,100,70", "limits=120,120,140,120", "limits=25,25,25,25"] {
            assert!(parse(&[line]).is_ok(), "{line}");
        }
    }

    #[test]
    fn limits_outside_their_ranges_are_refused() {
        for line in [
            "limits=121,121,140,121",
            "limits=85,85,141,85",
            "limits=20,20,100,20",
            "limits=85,85,80,85",
            "limits=85,85,100",
            "limits=85,85,100,85,1",
            "limits=-5,85,100,85",
            "limits=+85,85,100,85",
            "limits=85 ,85,100,85",
            "limits=85.5,85,100,85",
            "limits=99999999999,85,100,85",
        ] {
            assert!(parse(&[line]).is_err(), "{line}");
        }
    }

    #[test]
    fn the_users_gaming_curve_is_taken_and_written_before_the_mode() {
        let request = parse(&[&format!("fan1={GAMING}")]).unwrap();
        let steps: Vec<String> = request.steps().iter().map(ToString::to_string).collect();
        assert_eq!(
            steps,
            [
                "write '0,45,55,68,80' to /sys/class/ec_su_axb35/fan1/rampup_curve",
                "write '0,40,50,63,75' to /sys/class/ec_su_axb35/fan1/rampdown_curve",
                "write 'curve' to /sys/class/ec_su_axb35/fan1/mode",
            ]
        );
        // The driver's own default curve.
        assert!(parse(&["fan3=curve:20,60,83,95,97/0,50,80,94,96"]).is_ok());
    }

    #[test]
    fn curves_that_would_swing_fall_or_never_reach_full_speed_are_refused() {
        for fan in [
            "fan1=curve:0,45,55,68,80/0,45,50,63,75",  // down equals up at level 2
            "fan1=curve:0,45,55,68,80/0,50,50,63,75",  // down above up
            "fan1=curve:0,55,45,68,80/0,40,40,63,75",  // up falls
            "fan1=curve:0,45,55,68,98/0,40,50,63,75",  // full speed too late
            "fan1=curve:0,45,55,68,101/0,40,50,63,75", // over 100
            "fan1=curve:0,45,55,68/0,40,50,63",        // four values
            "fan1=curve:0,45,55,68,80",                // no down curve
            "fan1=fixed:6",
            "fan1=manual",
            "fan4=auto",
            "fan0=auto",
            "fan=auto",
        ] {
            assert!(parse(&[fan]).is_err(), "{fan}");
        }
    }

    #[test]
    fn a_fixed_fan_is_switched_before_its_level_is_set() {
        let steps: Vec<String> = parse(&["fan2=fixed:0"]).unwrap().steps().iter().map(ToString::to_string).collect();
        assert_eq!(
            steps,
            ["write 'fixed' to /sys/class/ec_su_axb35/fan2/mode", "write '0' to /sys/class/ec_su_axb35/fan2/level"]
        );
    }

    #[test]
    fn the_power_mode_comes_before_the_limits_whatever_the_order_given() {
        let request = parse(&["fan3=auto", "limits=70,70,100,70", "power_mode=balanced"]).unwrap();
        let steps = request.steps();
        assert_eq!(steps[0].to_string(), "write 'balanced' to /sys/class/ec_su_axb35/apu/power_mode");
        assert!(matches!(steps[1], Step::Run { .. }));
        assert_eq!(steps[2].to_string(), "write 'auto' to /sys/class/ec_su_axb35/fan3/mode");
    }

    #[test]
    fn keys_given_twice_unknown_keys_and_empty_calls_are_refused() {
        assert!(parse(&["fan1=auto", "fan1=auto"]).is_err());
        assert!(parse(&["power_mode=quiet", "power_mode=quiet"]).is_err());
        assert!(parse(&["limits=85,85,100,85", "limits=85,85,100,85"]).is_err());
        assert!(parse(&["power_mode=turbo"]).is_err());
        assert!(parse(&["path=/etc/passwd"]).is_err());
        assert!(parse(&["fan1"]).is_err());
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn a_request_reads_back_from_its_own_arguments() {
        let request = parse(&[
            "power_mode=performance",
            "limits=100,100,120,100",
            &format!("fan1={GAMING}"),
            &format!("fan2={GAMING}"),
            "fan3=fixed:2",
        ])
        .unwrap();
        assert_eq!(Request::parse(&request.to_args()).unwrap(), request);
        assert!(!request.is_empty());
        assert!(Request::default().is_empty());
    }

    #[test]
    fn every_written_path_is_under_the_driver_directory() {
        let request = parse(&["power_mode=quiet", "fan1=auto", "fan2=fixed:3", "fan3=curve:0,45,55,68,80/0,40,50,63,75"]).unwrap();
        for step in request.steps() {
            if let Step::Write { path, .. } = step {
                assert!(path.starts_with(EC_ROOT) && !path.contains(".."), "{path}");
            }
        }
    }
}
