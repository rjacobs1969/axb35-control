//! Live readings, all from files any user may read: the board's embedded controller driver
//! (`ec_su_axb35`), the hwmon devices of the CPU (`k10temp`) and the GPU (`amdgpu`), cpufreq,
//! and the SMU's power table (`ryzen_smu`), which holds the power limits in effect. Every value
//! is optional: a missing driver leaves its part empty and the rest still reads.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Where the readings come from; tests point these at a made-up tree.
#[derive(Debug, Clone)]
pub struct Roots {
    pub ec: PathBuf,
    pub hwmon: PathBuf,
    pub cpu: PathBuf,
    pub smu: PathBuf,
}

impl Roots {
    pub fn system() -> Self {
        Roots {
            ec: axb35_helper::EC_ROOT.into(),
            hwmon: "/sys/class/hwmon".into(),
            cpu: "/sys/devices/system/cpu".into(),
            smu: "/sys/kernel/ryzen_smu_drv".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    /// `None` when the EC driver is not loaded.
    pub ec: Option<Ec>,
    /// `None` when the power table cannot be read or its layout is not the one known here.
    pub limits: Option<Limits>,
    pub cpu: Cpu,
    pub gpu: Gpu,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Ec {
    pub temp_c: Option<f64>,
    pub temp_min_c: Option<f64>,
    pub temp_max_c: Option<f64>,
    pub power_mode: Option<String>,
    pub fans: Vec<Fan>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Fan {
    pub id: u8,
    pub label: &'static str,
    pub rpm: Option<u32>,
    pub mode: Option<String>,
    pub level: Option<u8>,
    pub up: Option<Vec<u8>>,
    pub down: Option<Vec<u8>>,
}

/// The limits in effect and the power each one is measured against, in watts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Limits {
    pub stapm_w: f64,
    pub stapm_now_w: f64,
    pub fast_w: f64,
    pub fast_now_w: f64,
    pub slow_w: f64,
    pub slow_now_w: f64,
    pub apu_w: f64,
    pub apu_now_w: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Cpu {
    pub tctl_c: Option<f64>,
    pub mhz_avg: Option<f64>,
    pub mhz_max: Option<f64>,
    pub governor: Option<String>,
    pub epp: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Gpu {
    /// The package power amdgpu reports (its "PPT" sensor): CPU and GPU together on this chip.
    pub ppt_w: Option<f64>,
    pub mhz: Option<f64>,
    pub edge_c: Option<f64>,
    pub busy_pct: Option<f64>,
}

const FAN_LABELS: [&str; 3] = ["CPU fan 1", "CPU fan 2", "System fan"];

/// ryzen_smu's codename for Strix Halo and the size of its power table (version 0x64020c).
const STRIX_HALO_CODENAME: &str = "26";
const STRIX_HALO_TABLE_BYTES: usize = 3664;

fn text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn number<T: FromStr>(path: &Path) -> Option<T> {
    text(path)?.parse().ok()
}

fn curve(path: &Path) -> Option<Vec<u8>> {
    text(path)?.split(',').map(|v| v.trim().parse().ok()).collect()
}

pub fn read(roots: &Roots) -> Status {
    Status { ec: read_ec(&roots.ec), limits: read_limits(&roots.smu), cpu: read_cpu(roots), gpu: read_gpu(&roots.hwmon) }
}

fn read_ec(root: &Path) -> Option<Ec> {
    if !root.is_dir() {
        return None;
    }
    let fans = (1..=3u8)
        .map(|id| {
            let dir = root.join(format!("fan{id}"));
            Fan {
                id,
                label: FAN_LABELS[usize::from(id - 1)],
                rpm: number(&dir.join("rpm")),
                mode: text(&dir.join("mode")),
                level: number(&dir.join("level")),
                up: curve(&dir.join("rampup_curve")),
                down: curve(&dir.join("rampdown_curve")),
            }
        })
        .collect();
    Some(Ec {
        temp_c: number(&root.join("temp1/temp")),
        temp_min_c: number(&root.join("temp1/min")),
        temp_max_c: number(&root.join("temp1/max")),
        power_mode: text(&root.join("apu/power_mode")),
        fans,
    })
}

fn read_limits(smu: &Path) -> Option<Limits> {
    let codename = text(&smu.join("codename"))?;
    let table = std::fs::read(smu.join("pm_table")).ok()?;
    limits_from_table(&codename, &table)
}

/// The limits at the start of the Strix Halo power table, where ryzenadj reads them: STAPM limit
/// and value, fast limit and value, slow limit and value, APU limit and value. Any other table
/// gives `None` rather than numbers from the wrong places.
pub fn limits_from_table(codename: &str, table: &[u8]) -> Option<Limits> {
    if codename != STRIX_HALO_CODENAME || table.len() != STRIX_HALO_TABLE_BYTES {
        return None;
    }
    let value = |index: usize| {
        let bytes: [u8; 4] = table[index * 4..index * 4 + 4].try_into().ok()?;
        let v = f64::from(f32::from_le_bytes(bytes));
        v.is_finite().then_some(v)
    };
    let limits = Limits {
        stapm_w: value(0)?,
        stapm_now_w: value(1)?,
        fast_w: value(2)?,
        fast_now_w: value(3)?,
        slow_w: value(4)?,
        slow_now_w: value(5)?,
        apu_w: value(6)?,
        apu_now_w: value(7)?,
    };
    let plausible = |w: f64| (5.0..=250.0).contains(&w);
    (plausible(limits.stapm_w) && plausible(limits.fast_w) && plausible(limits.slow_w)).then_some(limits)
}

fn hwmon_named(root: &Path, name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).collect();
    dirs.sort();
    dirs.into_iter().find(|dir| text(&dir.join("name")).as_deref() == Some(name))
}

fn read_cpu(roots: &Roots) -> Cpu {
    let tctl_c = hwmon_named(&roots.hwmon, "k10temp").and_then(|h| number::<f64>(&h.join("temp1_input"))).map(|m| m / 1000.0);
    let mut khz: Vec<f64> = std::fs::read_dir(&roots.cpu)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    name.strip_prefix("cpu").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                })
                .filter_map(|e| number::<f64>(&e.path().join("cpufreq/scaling_cur_freq")))
                .collect()
        })
        .unwrap_or_default();
    khz.sort_by(f64::total_cmp);
    let mhz_avg = (!khz.is_empty()).then(|| khz.iter().sum::<f64>() / khz.len() as f64 / 1000.0);
    let mhz_max = khz.last().map(|k| k / 1000.0);
    let cpu0 = roots.cpu.join("cpu0/cpufreq");
    Cpu {
        tctl_c,
        mhz_avg,
        mhz_max,
        governor: text(&cpu0.join("scaling_governor")),
        epp: text(&cpu0.join("energy_performance_preference")),
    }
}

fn read_gpu(hwmon: &Path) -> Gpu {
    let Some(dir) = hwmon_named(hwmon, "amdgpu") else {
        return Gpu::default();
    };
    let micro = |file: &str| number::<f64>(&dir.join(file)).map(|v| v / 1e6);
    Gpu {
        ppt_w: micro("power1_average").or_else(|| micro("power1_input")),
        mhz: micro("freq1_input"),
        edge_c: number::<f64>(&dir.join("temp1_input")).map(|m| m / 1000.0),
        busy_pct: number(&dir.join("device/gpu_busy_percent")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// A made-up sysfs tree in a fresh directory, removed when dropped.
    pub(crate) struct Tree(pub PathBuf);

    impl Tree {
        pub(crate) fn new(name: &str) -> Tree {
            let dir = std::env::temp_dir().join(format!("axb35-control-test-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Tree(dir)
        }

        pub(crate) fn put(&self, path: &str, content: impl AsRef<[u8]>) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }

        pub(crate) fn roots(&self) -> Roots {
            Roots { ec: self.0.join("ec"), hwmon: self.0.join("hwmon"), cpu: self.0.join("cpu"), smu: self.0.join("smu") }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn table(values: &[f32]) -> Vec<u8> {
        let mut bytes = vec![0u8; STRIX_HALO_TABLE_BYTES];
        for (i, v) in values.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn the_strix_halo_table_gives_the_limits_ryzenadj_shows() {
        // As read on a Bosgame M5 with the 85 W step in effect.
        let t = table(&[85.0, 11.508, 100.0, 11.886, 85.0, 11.939, 85.0, 0.0]);
        let limits = limits_from_table("26", &t).unwrap();
        assert_eq!((limits.stapm_w, limits.fast_w, limits.slow_w, limits.apu_w), (85.0, 100.0, 85.0, 85.0));
        assert!((limits.slow_now_w - 11.939).abs() < 1e-3);
    }

    #[test]
    fn another_chip_or_table_size_gives_no_limits() {
        let t = table(&[85.0, 11.0, 100.0, 11.0, 85.0, 11.0, 85.0, 0.0]);
        assert!(limits_from_table("25", &t).is_none());
        assert!(limits_from_table("26", &t[..t.len() - 4]).is_none());
        assert!(limits_from_table("26", &table(&[f32::NAN, 0.0, 100.0, 0.0, 85.0])).is_none());
        assert!(limits_from_table("26", &table(&[0.0; 8])).is_none());
    }

    #[test]
    fn a_full_tree_reads_and_a_missing_driver_leaves_only_its_part_empty() {
        let tree = Tree::new("sensors");
        tree.put("ec/temp1/temp", "43\n");
        tree.put("ec/temp1/max", "98\n");
        tree.put("ec/apu/power_mode", "quiet\n");
        for id in 1..=3 {
            tree.put(&format!("ec/fan{id}/rpm"), "1764\n");
            tree.put(&format!("ec/fan{id}/mode"), "auto\n");
            tree.put(&format!("ec/fan{id}/level"), "3\n");
            tree.put(&format!("ec/fan{id}/rampup_curve"), "0,45,55,68,80\n");
            tree.put(&format!("ec/fan{id}/rampdown_curve"), "0,40,50,63,75\n");
        }
        tree.put("hwmon/hwmon3/name", "amdgpu\n");
        tree.put("hwmon/hwmon3/power1_average", "12810000\n");
        tree.put("hwmon/hwmon3/freq1_input", "695000000\n");
        tree.put("hwmon/hwmon3/temp1_input", "36000\n");
        tree.put("hwmon/hwmon3/device/gpu_busy_percent", "7\n");
        tree.put("hwmon/hwmon4/name", "k10temp\n");
        tree.put("hwmon/hwmon4/temp1_input", "44413\n");
        tree.put("cpu/cpu0/cpufreq/scaling_cur_freq", "3000000\n");
        tree.put("cpu/cpu0/cpufreq/scaling_governor", "performance\n");
        tree.put("cpu/cpu1/cpufreq/scaling_cur_freq", "5000000\n");
        tree.put("cpu/cpufreq/ignored", "x");
        tree.put("smu/codename", "26\n");
        tree.put("smu/pm_table", table(&[55.0, 9.0, 100.0, 9.5, 55.0, 9.2, 70.0, 0.0]));

        let status = read(&tree.roots());
        let ec = status.ec.unwrap();
        assert_eq!(ec.temp_c, Some(43.0));
        assert_eq!(ec.power_mode.as_deref(), Some("quiet"));
        assert_eq!(ec.fans[2].label, "System fan");
        assert_eq!(ec.fans[0].up.as_deref(), Some(&[0, 45, 55, 68, 80][..]));
        assert_eq!(status.limits.unwrap().apu_w, 70.0);
        assert_eq!(status.cpu.tctl_c, Some(44.413));
        assert_eq!((status.cpu.mhz_avg, status.cpu.mhz_max), (Some(4000.0), Some(5000.0)));
        assert_eq!(status.gpu.mhz, Some(695.0));
        assert_eq!(status.gpu.busy_pct, Some(7.0));
        assert!((status.gpu.ppt_w.unwrap() - 12.81).abs() < 1e-9);

        fs::remove_dir_all(tree.0.join("ec")).unwrap();
        fs::remove_dir_all(tree.0.join("smu")).unwrap();
        let status = read(&tree.roots());
        assert!(status.ec.is_none() && status.limits.is_none());
        assert_eq!(status.gpu.edge_c, Some(36.0));
    }
}
