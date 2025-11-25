use once_cell::sync::Lazy;
use regex::Regex;

/// Files that should NEVER be read (dangerous)
pub const DANGEROUS_FILES: &[&str] = &[
    "/proc/kcore",
    "/proc/kmem",
    "/proc/vmcore",
    "/proc/sys/kernel/random/uuid",
];

/// Regex patterns for paths to skip
pub static SKIP_PATTERNS: Lazy<Vec<Regex>> = Lazy::new(|| {
    vec![
        Regex::new(r"^/proc/[0-9]+").unwrap(),
        Regex::new(r"^/proc/self$").unwrap(),
        Regex::new(r"^/proc/thread-self$").unwrap(),
        Regex::new(r"^/proc/bus/pci").unwrap(),
        Regex::new(r"^/sys/kernel/debug").unwrap(),
        Regex::new(r"^/sys/firmware").unwrap(),
        Regex::new(r"^/sys/kernel/tracing/trace$").unwrap(),
        Regex::new(r"^/sys/kernel/tracing/per_cpu").unwrap(),
        Regex::new(r".*/uevent$").unwrap(),
        Regex::new(r"^/sys/power/state$").unwrap(),
        Regex::new(r"^/sys/power/disk$").unwrap(),
    ]
});

/// Directories to collect from /proc
pub const PROC_DIRS: &[&str] = &[
    "cpuinfo",
    "meminfo",
    "vmstat",
    "stat",
    "loadavg",
    "uptime",
    "version",
    "cmdline",
    "modules",
    "mounts",
    "swaps",
    "partitions",
    "diskstats",
    "interrupts",
    "softirqs",
    "iomem",
    "ioports",
    "dma",
    "buddyinfo",
    "slabinfo",
    "zoneinfo",
    "pagetypeinfo",
    "vmallocinfo",
    "timer_list",
    "timer_stats",
    "sched_debug",
    "schedstat",
    "cgroups",
    "crypto",
    "devices",
    "filesystems",
    "keys",
    "key-users",
    "locks",
    "misc",
    "sys",
    "net",
    "scsi",
    "driver",
    "fs",
    "irq",
    "tty",
    "acpi",
];

/// Directories to collect from /sys
pub const SYS_DIRS: &[&str] = &[
    "class/net",
    "class/block",
    "class/scsi_host",
    "class/scsi_device",
    "class/thermal",
    "class/powercap",
    "devices/system/cpu",
    "devices/system/node",
    "devices/system/memory",
    "devices/virtual",
    "kernel/mm",
    "kernel/config",
    "module",
    "fs",
    "block",
];

/// Maximum file size to read (10 MB)
pub const MAX_FILE_SIZE: u64 = 10 * 1024 * 1024;

/// Minimum file size to check for binary content (100 bytes)
pub const MIN_BINARY_CHECK_SIZE: usize = 100;

/// Threshold for binary detection (30% null bytes)
pub const BINARY_NULL_THRESHOLD: f64 = 0.30;

/// Check if a path should be skipped
pub fn should_skip(path: &str) -> bool {
    if DANGEROUS_FILES.contains(&path) {
        return true;
    }

    SKIP_PATTERNS.iter().any(|pattern| pattern.is_match(path))
}

/// Check if file content appears to be binary
pub fn is_binary_content(content: &[u8]) -> bool {
    if content.len() < MIN_BINARY_CHECK_SIZE {
        return false;
    }

    let null_count = content.iter().filter(|&&b| b == 0).count();
    let null_ratio = null_count as f64 / content.len() as f64;
    null_ratio > BINARY_NULL_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_skip() {
        assert!(should_skip("/proc/kcore"));
        assert!(should_skip("/proc/1234/status"));
        assert!(should_skip("/proc/self"));
        assert!(should_skip("/sys/power/state"));
        assert!(!should_skip("/proc/cpuinfo"));
        assert!(!should_skip("/sys/class/net/eth0/address"));
    }

    #[test]
    fn test_is_binary_content() {
        let text = b"This is plain text content";
        assert!(!is_binary_content(text));

        let mut binary = vec![0u8; 100];
        binary[0..9].copy_from_slice(b"Some text");
        assert!(is_binary_content(&binary));

        let small_binary = vec![0u8; 50];
        assert!(!is_binary_content(&small_binary));
    }
}
