//! How short the machine is of memory, read from `/proc`.
//!
//! The original listens for macOS's memory-pressure events; Linux has two
//! honest signals, both plain files: what is still available out of the total
//! (`/proc/meminfo`) and how long tasks have been stalled waiting on memory
//! (`/proc/pressure/memory`, the kernel's PSI).

use std::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pressure {
    Normal,
    Warning,
    Critical,
}

/// Available memory below this share of the total is a warning, and below
/// the second one, critical.
const WARN_AVAILABLE: f64 = 0.15;
const CRIT_AVAILABLE: f64 = 0.07;
/// Share of the last ten seconds some task spent stalled on memory (percent).
const WARN_STALL: f64 = 15.0;
const CRIT_STALL: f64 = 40.0;

pub fn read() -> Pressure {
    let by_available = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| available_share(&s))
        .map(|share| {
            if share < CRIT_AVAILABLE {
                Pressure::Critical
            } else if share < WARN_AVAILABLE {
                Pressure::Warning
            } else {
                Pressure::Normal
            }
        })
        .unwrap_or(Pressure::Normal);

    let by_stall = fs::read_to_string("/proc/pressure/memory")
        .ok()
        .and_then(|s| stall_avg10(&s))
        .map(|avg| {
            if avg >= CRIT_STALL {
                Pressure::Critical
            } else if avg >= WARN_STALL {
                Pressure::Warning
            } else {
                Pressure::Normal
            }
        })
        .unwrap_or(Pressure::Normal);

    by_available.max(by_stall)
}

/// MemAvailable / MemTotal, from the text of `/proc/meminfo`.
fn available_share(meminfo: &str) -> Option<f64> {
    let field = |name: &str| -> Option<f64> {
        meminfo
            .lines()
            .find(|l| l.starts_with(name))?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    };
    let total = field("MemTotal:")?;
    let available = field("MemAvailable:")?;
    (total > 0.0).then(|| available / total)
}

/// The `some avg10=` figure of `/proc/pressure/memory`.
fn stall_avg10(psi: &str) -> Option<f64> {
    psi.lines()
        .find(|l| l.starts_with("some"))?
        .split_whitespace()
        .find_map(|kv| kv.strip_prefix("avg10="))?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_available_share() {
        let text = "MemTotal:       16000000 kB\nMemFree:  100 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(available_share(text), Some(0.25));
    }

    #[test]
    fn missing_fields_are_none() {
        assert_eq!(available_share("MemTotal: 10 kB\n"), None);
        assert_eq!(available_share(""), None);
    }

    #[test]
    fn reads_psi_avg10() {
        let text = "some avg10=12.50 avg60=3.00 avg300=1.00 total=123\nfull avg10=1.00 avg60=0.00 avg300=0.00 total=4\n";
        assert_eq!(stall_avg10(text), Some(12.5));
    }

    #[test]
    fn levels_are_ordered() {
        assert!(Pressure::Critical > Pressure::Warning && Pressure::Warning > Pressure::Normal);
    }
}
