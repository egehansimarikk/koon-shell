//! Hardware and OS summary for the settings "About" page.
//!
//! Everything comes from `/proc`, `/etc/os-release` and `lspci -mm`
//! (falling back to the PCI ids in `/sys/class/drm` without `lspci`).

use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemInfo {
    /// `PRETTY_NAME` from os-release.
    pub os: String,
    pub kernel: String,
    pub hostname: String,
    pub cpu: String,
    /// Logical CPUs.
    pub threads: usize,
    pub gpus: Vec<String>,
    /// Total memory in bytes.
    pub memory: u64,
}

impl SystemInfo {
    /// `15.4 GiB`.
    pub fn memory_label(&self) -> String {
        format!("{:.1} GiB", self.memory as f64 / (1u64 << 30) as f64)
    }
}

/// Gather the summary (blocking file reads run off the UI thread).
pub async fn gather() -> SystemInfo {
    tokio::task::spawn_blocking(gather_blocking)
        .await
        .unwrap_or_default()
}

fn gather_blocking() -> SystemInfo {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let (cpu, threads) = parse_cpuinfo(&read("/proc/cpuinfo"));
    let lspci = std::process::Command::new("lspci")
        .arg("-mm")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let gpus = match lspci {
        Some(out) => parse_lspci(&out),
        None => drm_gpus(Path::new("/sys/class/drm")),
    };
    SystemInfo {
        os: parse_os_release(&read("/etc/os-release")).unwrap_or_else(|| "Linux".into()),
        kernel: read("/proc/sys/kernel/osrelease").trim().to_string(),
        hostname: read("/proc/sys/kernel/hostname").trim().to_string(),
        cpu,
        threads,
        gpus,
        memory: parse_meminfo(&read("/proc/meminfo")),
    }
}

/// CPU model and logical CPU count.
pub fn parse_cpuinfo(data: &str) -> (String, usize) {
    let mut model = None;
    let mut threads = 0;
    for line in data.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "processor" => threads += 1,
            // x86 / ARM spellings.
            "model name" | "Model" | "Hardware" if model.is_none() => {
                model = Some(value.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            _ => {}
        }
    }
    (model.unwrap_or_else(|| "Unknown CPU".into()), threads)
}

/// `MemTotal` in bytes.
pub fn parse_meminfo(data: &str) -> u64 {
    data.lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
        .map_or(0, |kib| kib * 1024)
}

/// `PRETTY_NAME` (else `NAME`) from os-release.
pub fn parse_os_release(data: &str) -> Option<String> {
    let get = |key: &str| {
        data.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_string())
            .filter(|v| !v.is_empty())
    };
    get("PRETTY_NAME").or_else(|| get("NAME"))
}

/// Display controllers from `lspci -mm`: `Vendor Device`.
pub fn parse_lspci(data: &str) -> Vec<String> {
    data.lines()
        .filter_map(|line| {
            let fields = quoted_fields(line);
            let class = fields.first()?;
            let is_gpu = class.contains("VGA") || class.contains("3D") || class.contains("Display");
            if !is_gpu {
                return None;
            }
            let vendor = fields.get(1)?.replace(" Corporation", "");
            let device = fields.get(2)?;
            Some(format!("{vendor} {device}"))
        })
        .collect()
}

/// The `"…"` fields of an `lspci -mm` line, in order.
fn quoted_fields(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// Without `lspci`: the PCI vendor of each DRM card.
fn drm_gpus(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("card") && !name.contains('-')
        })
        .filter_map(|e| {
            let vendor = std::fs::read_to_string(e.path().join("device/vendor")).ok()?;
            Some(
                match vendor.trim() {
                    "0x8086" => "Intel graphics",
                    "0x10de" => "NVIDIA graphics",
                    "0x1002" => "AMD graphics",
                    _ => "Graphics adapter",
                }
                .to_string(),
            )
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpuinfo() {
        let data = "processor\t: 0\nmodel name\t: 13th Gen Intel(R) Core(TM)  i7-13620H\n\n\
                    processor\t: 1\nmodel name\t: 13th Gen Intel(R) Core(TM)  i7-13620H\n";
        assert_eq!(
            parse_cpuinfo(data),
            ("13th Gen Intel(R) Core(TM) i7-13620H".to_string(), 2)
        );
        assert_eq!(parse_cpuinfo(""), ("Unknown CPU".to_string(), 0));
    }

    #[test]
    fn meminfo() {
        assert_eq!(
            parse_meminfo("MemTotal:       16000000 kB\nMemFree: 1 kB\n"),
            16_000_000 * 1024
        );
        assert_eq!(parse_meminfo(""), 0);
    }

    #[test]
    fn os_release() {
        assert_eq!(
            parse_os_release("NAME=\"Kōon OS\"\nPRETTY_NAME=\"Kōon OS 1.0\"\n").as_deref(),
            Some("Kōon OS 1.0")
        );
        assert_eq!(parse_os_release("NAME=Arch\n").as_deref(), Some("Arch"));
        assert_eq!(parse_os_release(""), None);
    }

    #[test]
    fn lspci() {
        let data = "00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"Raptor Lake-P [UHD Graphics]\" -r04 -p00 \"CLEVO\" \"Device 2566\"\n\
                    00:14.0 \"USB controller\" \"Intel Corporation\" \"USB\" -r01 \"\" \"\"\n\
                    01:00.0 \"3D controller\" \"NVIDIA Corporation\" \"GB206M\" -ra1 \"\" \"\"\n";
        assert_eq!(
            parse_lspci(data),
            vec![
                "Intel Raptor Lake-P [UHD Graphics]".to_string(),
                "NVIDIA GB206M".to_string()
            ]
        );
    }
}
