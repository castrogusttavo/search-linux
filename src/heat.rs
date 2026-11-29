//! Hidden tabs that burn CPU: found by sampling their web process, put to sleep long before the
//! usual half hour.
//!
//! WebKit already slows a hidden page's timers, but a page that keeps a worker, a WebGL loop or a
//! busy script going still costs a core while nobody looks at it. Here the decision is plain data
//! in, yes/no out; the window side (which process belongs to which tab, which tabs may be touched
//! at all) is in `browser/mod.rs`.

use std::collections::HashSet;
use std::time::Duration;

/// A web process using more than this share of one core over a sampling window is "hot".
pub const HOT_CPU: f64 = 30.0;
/// Windows in a row it must be hot (a page loading, or a one-off script, is not a reason).
pub const HOT_STREAK: u32 = 2;
/// A tab must have been out of sight at least this long before it can be put down for heat.
pub const HOT_MIN_HIDDEN: Duration = Duration::from_secs(120);

/// The number of consecutive hot windows, after one more window with `cpu` percent.
pub fn next_streak(previous: u32, cpu: f64) -> u32 {
    if cpu >= HOT_CPU { previous.saturating_add(1) } else { 0 }
}

/// Whether a hidden tab should go to sleep for the CPU it burns. Whether the tab may be touched at
/// all (playing sound, pinned, on the awake list, loading…) is decided by the caller first.
pub fn too_hot(streak: u32, hidden_for: Duration) -> bool {
    streak >= HOT_STREAK && hidden_for >= HOT_MIN_HIDDEN
}

/// CPU as a percentage of one core: `ticks` of CPU time (utime+stime) used over `elapsed`, at
/// `clk_tck` ticks per second.
pub fn cpu_percent(ticks: u64, elapsed: Duration, clk_tck: u64) -> f64 {
    let secs = elapsed.as_secs_f64();
    if secs <= 0.0 || clk_tck == 0 {
        return 0.0;
    }
    ticks as f64 / clk_tck as f64 / secs * 100.0
}

// ---- /proc ---------------------------------------------------------------------------------

/// utime+stime of a process, in ticks; `None` if it is gone.
pub fn read_ticks(pid: u32) -> Option<u64> {
    parse_ticks(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

fn parse_ticks(stat: &str) -> Option<u64> {
    // The name is in parentheses and may hold spaces: the fields start after the last one.
    let rest = stat.rsplit_once(')')?.1;
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
}

/// Ticks per second in /proc's CPU times: USER_HZ, fixed at 100 on Linux for every architecture.
pub const CLOCK_TICKS: u64 = 100;

fn comm_of(pid: u32) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn children_of(pid: u32) -> Vec<u32> {
    std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
        .map(|s| s.split_whitespace().filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_default()
}

/// Every WebKit web process under this one (they are grandchildren: the sandbox wrapper is between).
pub fn web_processes() -> HashSet<u32> {
    let mut found = HashSet::new();
    let mut todo = vec![std::process::id()];
    while let Some(p) = todo.pop() {
        for c in children_of(p) {
            if comm_of(c).starts_with("WebKitWebProc") {
                found.insert(c);
            } else {
                todo.push(c);
            }
        }
    }
    found
}

/// Still a web process of ours (a pid can be reused after the process ends).
pub fn is_web_process(pid: u32) -> bool {
    comm_of(pid).starts_with("WebKitWebProc")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn a_streak_counts_hot_windows_and_resets_on_a_cool_one() {
        let mut s = 0;
        s = next_streak(s, 80.0);
        s = next_streak(s, 45.0);
        assert_eq!(s, 2);
        s = next_streak(s, 5.0);
        assert_eq!(s, 0, "one quiet window starts over");
        assert_eq!(next_streak(0, HOT_CPU), 1, "the threshold itself is hot");
        assert_eq!(next_streak(0, HOT_CPU - 0.1), 0);
    }

    #[test]
    fn only_a_tab_that_stays_hot_and_stays_hidden_is_put_down() {
        assert!(too_hot(HOT_STREAK, HOT_MIN_HIDDEN));
        assert!(!too_hot(HOT_STREAK - 1, secs(3600)), "hot once is not enough");
        assert!(!too_hot(10, secs(30)), "a tab only just left is not touched, however hot");
        assert!(!too_hot(0, secs(3600)));
    }

    #[test]
    fn cpu_is_a_share_of_one_core() {
        assert_eq!(cpu_percent(100, secs(1), 100), 100.0);
        assert_eq!(cpu_percent(50, secs(10), 100), 5.0);
        assert_eq!(cpu_percent(300, secs(1), 100), 300.0, "more than one core is above 100");
        assert_eq!(cpu_percent(10, Duration::ZERO, 100), 0.0);
        assert_eq!(cpu_percent(10, secs(1), 0), 0.0);
    }

    #[test]
    fn ticks_are_read_past_a_name_with_spaces_and_parentheses() {
        let stat = "123 (Web Content (x)) S 1 2 3 4 5 6 7 8 9 10 40 2 0 0 20 0 1 0 5 0 0";
        assert_eq!(parse_ticks(stat), Some(42), "utime 40 + stime 2");
        assert_eq!(parse_ticks("garbage"), None);
        assert_eq!(parse_ticks("1 (a) S 1"), None);
    }

    #[test]
    fn this_process_has_ticks_and_a_clock() {
        assert!(read_ticks(std::process::id()).is_some());
        assert!(!is_web_process(std::process::id()));
    }
}
