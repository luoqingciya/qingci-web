use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use chrono::Utc;
use serde::Serialize;
use sysinfo::{Disks, Networks, Process, ProcessRefreshKind, ProcessesToUpdate, System};

const MAX_HISTORY_POINTS: usize = 1440; // 24 hours @ 1-minute granularity
const HISTORY_BUCKET_SECS: i64 = 60;

const PSEUDO_FS_TYPES: &[&str] = &[
    "proc",
    "sysfs",
    "tmpfs",
    "devtmpfs",
    "cgroup",
    "cgroup2",
    "squashfs",
    "nsfs",
    "autofs",
    "mqueue",
    "debugfs",
    "tracefs",
    "fusectl",
    "configfs",
    "pstore",
    "hugetlbfs",
    "ramfs",
];

struct TelemetryCollector {
    sys: System,
    disks: Disks,
    networks: Networks,
    last_sample: Option<Instant>,
    prev_net: HashMap<String, (u64, u64)>,
    history: VecDeque<HistoryPoint>,
}

impl TelemetryCollector {
    fn new() -> Self {
        Self {
            sys: System::new(),
            disks: Disks::new(),
            networks: Networks::new(),
            last_sample: None,
            prev_net: HashMap::new(),
            history: VecDeque::new(),
        }
    }

    fn record_history(&mut self, mut point: HistoryPoint) {
        if let Some(last) = self.history.back_mut() {
            // Five-second dashboard polls must not continually postpone the next minute.
            if point.epoch / HISTORY_BUCKET_SECS == last.epoch / HISTORY_BUCKET_SECS {
                if point.database.is_none() {
                    point.database = last.database;
                }
                *last = point;
                return;
            }
        }
        if self.history.len() >= MAX_HISTORY_POINTS {
            self.history.pop_front();
        }
        self.history.push_back(point);
    }
}

static COLLECTOR: OnceLock<Mutex<TelemetryCollector>> = OnceLock::new();

#[derive(Debug, Clone, Copy, Serialize)]
pub struct DatabaseSample {
    pub connections: i64,
    pub usage_percent: f64,
    pub slow_queries_delta: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
struct HistoryPoint {
    timestamp: String,
    epoch: i64,
    cpu_percent: f64,
    memory_percent: f64,
    disk_percent: Option<f64>,
    database: Option<DatabaseSample>,
    load_one: f64,
    rx_bytes_per_sec: f64,
    tx_bytes_per_sec: f64,
}

#[derive(Debug, Clone, Serialize)]
struct ContainerLimits {
    cgroup_version: String,
    memory_limit_bytes: Option<u64>,
    memory_usage_bytes: Option<u64>,
    memory_usage_percent: Option<f64>,
    cpu_quota_cores: Option<f64>,
}

#[derive(Debug, Serialize)]
struct HostInfo {
    hostname: String,
    os_name: String,
    os_version: String,
    kernel_version: String,
    arch: String,
    uptime_seconds: u64,
    boot_time_epoch: u64,
    process_count: usize,
    in_container: bool,
}

#[derive(Debug, Serialize)]
struct CpuInfo {
    brand: String,
    physical_cores: usize,
    logical_cores: usize,
    frequency_mhz: u64,
    usage_percent: f64,
    per_core_percent: Vec<f64>,
}

#[derive(Debug, Serialize)]
struct LoadAvgInfo {
    one: f64,
    five: f64,
    fifteen: f64,
}

#[derive(Debug, Serialize)]
struct MemoryInfo {
    total_bytes: u64,
    used_bytes: u64,
    available_bytes: u64,
    usage_percent: f64,
    swap_total_bytes: u64,
    swap_used_bytes: u64,
    swap_usage_percent: f64,
}

#[derive(Debug, Serialize)]
struct DiskInfo {
    name: String,
    mount_point: String,
    fs_type: String,
    total_bytes: u64,
    available_bytes: u64,
    used_bytes: u64,
    usage_percent: f64,
    is_removable: bool,
}

#[derive(Debug, Serialize)]
struct NetworkInfo {
    name: String,
    received_bytes: u64,
    transmitted_bytes: u64,
    rx_bytes_per_sec: f64,
    tx_bytes_per_sec: f64,
    rx_packets: u64,
    tx_packets: u64,
}

#[derive(Debug, Serialize)]
struct NetworkTotalInfo {
    received_bytes: u64,
    transmitted_bytes: u64,
    rx_bytes_per_sec: f64,
    tx_bytes_per_sec: f64,
}

#[derive(Debug, Serialize)]
struct ProcessInfo {
    pid: u32,
    name: String,
    cpu_percent: f64,
    memory_bytes: u64,
}

#[derive(Debug, Serialize)]
struct ServerStatus {
    collected_at: String,
    host: HostInfo,
    cpu: CpuInfo,
    load_avg: LoadAvgInfo,
    memory: MemoryInfo,
    container_limits: Option<ContainerLimits>,
    disks: Vec<DiskInfo>,
    networks: Vec<NetworkInfo>,
    network_total: NetworkTotalInfo,
    top_processes: Vec<ProcessInfo>,
}

fn round2(val: f64) -> f64 {
    if !val.is_finite() {
        return 0.0;
    }
    (val * 100.0).round() / 100.0
}

fn pct(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        round2(((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0))
    }
}

fn read_u64_file(path: &str) -> Option<u64> {
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "max" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

fn parse_cgroup_v2_cpu_max(raw: &str) -> Option<f64> {
    let mut parts = raw.split_whitespace();
    let quota_str = parts.next()?;
    let period_str = parts.next()?;
    if quota_str == "max" {
        return None;
    }
    let quota: f64 = quota_str.parse().ok()?;
    let period: f64 = period_str.parse().ok()?;
    if quota <= 0.0 || period <= 0.0 {
        return None;
    }
    Some(round2(quota / period))
}

fn detect_container_limits(host_total_mem: u64) -> Option<ContainerLimits> {
    let in_container = detect_in_container();
    // Sentinel threshold for "unlimited" in cgroup v1 (typically ~8 EiB)
    let unlimited_cutoff = if host_total_mem > 0 {
        host_total_mem
    } else {
        1u64 << 50
    };

    // Prefer cgroup v2 unified hierarchy
    if Path::new("/sys/fs/cgroup/cgroup.controllers").exists() {
        let mem_limit =
            read_u64_file("/sys/fs/cgroup/memory.max").filter(|&v| v > 0 && v < unlimited_cutoff);
        let mem_usage = read_u64_file("/sys/fs/cgroup/memory.current");
        let cpu_quota = std::fs::read_to_string("/sys/fs/cgroup/cpu.max")
            .ok()
            .and_then(|s| parse_cgroup_v2_cpu_max(&s));

        if in_container || mem_limit.is_some() || cpu_quota.is_some() {
            let mem_pct = match (mem_usage, mem_limit) {
                (Some(used), Some(limit)) if limit > 0 => Some(pct(used, limit)),
                _ => None,
            };
            return Some(ContainerLimits {
                cgroup_version: "v2".to_string(),
                memory_limit_bytes: mem_limit,
                memory_usage_bytes: mem_usage,
                memory_usage_percent: mem_pct,
                cpu_quota_cores: cpu_quota,
            });
        }
        return None;
    }

    // Fallback: cgroup v1
    if in_container && Path::new("/sys/fs/cgroup/memory/memory.limit_in_bytes").exists() {
        let mem_limit = read_u64_file("/sys/fs/cgroup/memory/memory.limit_in_bytes")
            .filter(|&v| v > 0 && v < unlimited_cutoff);
        let mem_usage = read_u64_file("/sys/fs/cgroup/memory/memory.usage_in_bytes");
        let cpu_quota = match (
            std::fs::read_to_string("/sys/fs/cgroup/cpu/cpu.cfs_quota_us")
                .ok()
                .and_then(|s| s.trim().parse::<i64>().ok()),
            std::fs::read_to_string("/sys/fs/cgroup/cpu/cpu.cfs_period_us")
                .ok()
                .and_then(|s| s.trim().parse::<i64>().ok()),
        ) {
            (Some(q), Some(p)) if q > 0 && p > 0 => Some(round2(q as f64 / p as f64)),
            _ => None,
        };
        let mem_pct = match (mem_usage, mem_limit) {
            (Some(used), Some(limit)) if limit > 0 => Some(pct(used, limit)),
            _ => None,
        };
        return Some(ContainerLimits {
            cgroup_version: "v1".to_string(),
            memory_limit_bytes: mem_limit,
            memory_usage_bytes: mem_usage,
            memory_usage_percent: mem_pct,
            cpu_quota_cores: cpu_quota,
        });
    }

    None
}

fn detect_in_container() -> bool {
    if Path::new("/.dockerenv").exists() {
        return true;
    }
    if let Ok(content) = std::fs::read_to_string("/proc/1/cgroup") {
        let lower = content.to_lowercase();
        if lower.contains("docker") || lower.contains("containerd") || lower.contains("kubepods") {
            return true;
        }
    }
    false
}

fn build_disk_list(disks: &Disks) -> Vec<DiskInfo> {
    let mut seen_mounts = HashSet::new();
    let mut filtered = Vec::new();
    let mut fallback = Vec::new();

    for disk in disks.list() {
        let total = disk.total_space();
        if total == 0 {
            continue;
        }
        let available = disk.available_space().min(total);
        let used = total.saturating_sub(available);
        let mount_point = disk.mount_point().to_string_lossy().to_string();
        let fs_type = disk.file_system().to_string_lossy().to_string();
        let name = disk.name().to_string_lossy().to_string();
        let item = DiskInfo {
            name,
            mount_point: mount_point.clone(),
            fs_type: fs_type.clone(),
            total_bytes: total,
            available_bytes: available,
            used_bytes: used,
            usage_percent: pct(used, total),
            is_removable: disk.is_removable(),
        };

        let fs_lower = fs_type.to_lowercase();
        if !PSEUDO_FS_TYPES.contains(&fs_lower.as_str()) && seen_mounts.insert(mount_point) {
            filtered.push(item);
        } else {
            fallback.push(item);
        }
    }

    if filtered.is_empty() {
        let mut seen_fallback = HashSet::new();
        for item in fallback {
            if seen_fallback.insert(item.mount_point.clone()) {
                filtered.push(item);
            }
        }
    }

    filtered.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    filtered
}

fn top_processes(sys: &System) -> Vec<ProcessInfo> {
    // Keep just the eight best candidates and copy only their names.
    const LIMIT: usize = 8;
    let mut top: Vec<(f64, &Process)> = Vec::with_capacity(LIMIT);
    for process in sys.processes().values() {
        let cpu = round2((process.cpu_usage() as f64).max(0.0));
        let rank = top.partition_point(|&(other_cpu, other)| {
            other_cpu > cpu || (other_cpu == cpu && other.memory() >= process.memory())
        });
        if rank < LIMIT {
            if top.len() == LIMIT {
                top.pop();
            }
            top.insert(rank, (cpu, process));
        }
    }
    top.into_iter()
        .map(|(cpu_percent, process)| ProcessInfo {
            pid: process.pid().as_u32(),
            name: process.name().to_string_lossy().into_owned(),
            cpu_percent,
            memory_bytes: process.memory(),
        })
        .collect()
}

fn collect_sample(
    detailed: bool,
    database: Option<DatabaseSample>,
) -> Result<Option<ServerStatus>, String> {
    let mutex = COLLECTOR.get_or_init(|| Mutex::new(TelemetryCollector::new()));
    let mut collector = mutex
        .lock()
        .map_err(|_| "telemetry collector lock poisoned".to_string())?;

    let is_first = collector.last_sample.is_none();
    let first_process_sample = detailed && collector.sys.processes().is_empty();
    let process_cpu = ProcessRefreshKind::nothing().with_cpu();
    if is_first || first_process_sample {
        collector.sys.refresh_cpu_usage();
        if first_process_sample {
            collector
                .sys
                .refresh_processes_specifics(ProcessesToUpdate::All, true, process_cpu);
        }
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    }

    let now = Instant::now();
    let elapsed_secs = collector
        .last_sample
        .map(|prev| now.duration_since(prev).as_secs_f64())
        .unwrap_or(0.0);

    if detailed {
        collector.sys.refresh_cpu_all();
    } else {
        collector.sys.refresh_cpu_usage();
    }
    collector.sys.refresh_memory();
    // Keep process and global CPU deltas in sync once the dashboard has requested
    // processes. History alone never needs to start scanning /proc.
    if detailed || !collector.sys.processes().is_empty() {
        collector.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            process_cpu.with_memory(),
        );
    }
    collector.networks.refresh(true);

    let usage_percent = round2((collector.sys.global_cpu_usage() as f64).clamp(0.0, 100.0));

    let load = System::load_average();

    let total_mem = collector.sys.total_memory();
    let used_mem = collector.sys.used_memory();

    let can_compute_rate = !is_first && elapsed_secs >= 0.1;
    let mut new_prev_net = HashMap::new();
    let mut networks = Vec::new();
    let mut total_rx: u64 = 0;
    let mut total_tx: u64 = 0;
    let mut total_rx_rate: f64 = 0.0;
    let mut total_tx_rate: f64 = 0.0;

    for (iface_name, data) in &collector.networks {
        let rx = data.total_received();
        let tx = data.total_transmitted();
        new_prev_net.insert(iface_name.clone(), (rx, tx));

        if iface_name == "lo" {
            continue;
        }

        let (rx_rate, tx_rate) = if can_compute_rate {
            if let Some((prev_rx, prev_tx)) = collector.prev_net.get(iface_name) {
                let drx = rx.saturating_sub(*prev_rx) as f64;
                let dtx = tx.saturating_sub(*prev_tx) as f64;
                (round2(drx / elapsed_secs), round2(dtx / elapsed_secs))
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        total_rx = total_rx.saturating_add(rx);
        total_tx = total_tx.saturating_add(tx);
        total_rx_rate += rx_rate;
        total_tx_rate += tx_rate;

        if detailed {
            networks.push(NetworkInfo {
                name: iface_name.clone(),
                received_bytes: rx,
                transmitted_bytes: tx,
                rx_bytes_per_sec: rx_rate,
                tx_bytes_per_sec: tx_rate,
                rx_packets: data.total_packets_received(),
                tx_packets: data.total_packets_transmitted(),
            });
        }
    }
    networks.sort_by(|a, b| {
        let total_a = a.received_bytes.saturating_add(a.transmitted_bytes);
        let total_b = b.received_bytes.saturating_add(b.transmitted_bytes);
        total_b.cmp(&total_a)
    });

    collector.prev_net = new_prev_net;
    collector.last_sample = Some(now);

    let container_limits = detect_container_limits(total_mem);
    let effective_mem_pct = container_limits
        .as_ref()
        .and_then(|c| c.memory_usage_percent)
        .unwrap_or_else(|| pct(used_mem, total_mem));

    let now_utc = Utc::now();
    let collected_at = now_utc.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let rx_rate_total = round2(total_rx_rate);
    let tx_rate_total = round2(total_tx_rate);

    collector.disks.refresh(true);
    let disks = build_disk_list(&collector.disks);
    let disk_percent = disks
        .iter()
        .find(|disk| disk.mount_point == "/")
        .or_else(|| disks.first())
        .map(|disk| disk.usage_percent);
    collector.record_history(HistoryPoint {
        timestamp: collected_at.clone(),
        epoch: now_utc.timestamp(),
        cpu_percent: usage_percent,
        memory_percent: effective_mem_pct,
        disk_percent,
        database,
        load_one: round2(load.one),
        rx_bytes_per_sec: rx_rate_total,
        tx_bytes_per_sec: tx_rate_total,
    });

    if !detailed {
        return Ok(None);
    }
    let cpus = collector.sys.cpus();
    let per_core_percent = cpus
        .iter()
        .map(|c| round2((c.cpu_usage() as f64).clamp(0.0, 100.0)))
        .collect();
    let brand = cpus
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_default();
    let frequency_mhz = cpus.first().map(|c| c.frequency()).unwrap_or(0);
    let logical_cores = cpus.len();
    let physical_cores = collector.sys.physical_core_count().unwrap_or(logical_cores);
    let available_mem = collector.sys.available_memory();
    let total_swap = collector.sys.total_swap();
    let used_swap = collector.sys.used_swap();

    Ok(Some(ServerStatus {
        collected_at,
        host: HostInfo {
            hostname: System::host_name().unwrap_or_default(),
            os_name: System::name().unwrap_or_default(),
            os_version: System::os_version().unwrap_or_default(),
            kernel_version: System::kernel_version().unwrap_or_default(),
            arch: System::cpu_arch(),
            uptime_seconds: System::uptime(),
            boot_time_epoch: System::boot_time(),
            process_count: collector.sys.processes().len(),
            in_container: detect_in_container(),
        },
        cpu: CpuInfo {
            brand,
            physical_cores,
            logical_cores,
            frequency_mhz,
            usage_percent,
            per_core_percent,
        },
        load_avg: LoadAvgInfo {
            one: round2(load.one),
            five: round2(load.five),
            fifteen: round2(load.fifteen),
        },
        memory: MemoryInfo {
            total_bytes: total_mem,
            used_bytes: used_mem,
            available_bytes: available_mem,
            usage_percent: pct(used_mem, total_mem),
            swap_total_bytes: total_swap,
            swap_used_bytes: used_swap,
            swap_usage_percent: pct(used_swap, total_swap),
        },
        container_limits,
        disks,
        networks,
        network_total: NetworkTotalInfo {
            received_bytes: total_rx,
            transmitted_bytes: total_tx,
            rx_bytes_per_sec: rx_rate_total,
            tx_bytes_per_sec: tx_rate_total,
        },
        top_processes: top_processes(&collector.sys),
    }))
}

pub fn collect_server_status_json() -> Result<String, String> {
    let status = collect_sample(true, None)?;
    serde_json::to_string(&status).map_err(|e| format!("failed to serialize server status: {e}"))
}

pub fn collect_server_history_json(limit: usize) -> Result<String, String> {
    let mutex = COLLECTOR.get_or_init(|| Mutex::new(TelemetryCollector::new()));
    let is_empty = mutex
        .lock()
        .map_err(|_| "telemetry collector lock poisoned".to_string())?
        .history
        .is_empty();
    if is_empty {
        collect_sample(false, None)?;
    }
    let collector = mutex
        .lock()
        .map_err(|_| "telemetry collector lock poisoned".to_string())?;
    let capped = limit.clamp(1, MAX_HISTORY_POINTS);
    let len = collector.history.len();
    let skip = len.saturating_sub(capped);
    let items: Vec<&HistoryPoint> = collector.history.iter().skip(skip).collect();
    serde_json::to_string(&items).map_err(|e| format!("failed to serialize history: {e}"))
}

pub fn collect_history_sample(database: Option<DatabaseSample>) -> Result<(), String> {
    collect_sample(false, database).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn live_polling_preserves_minute_boundaries_and_database_sample() {
        let mut collector = TelemetryCollector::new();
        for epoch in [60, 65, 119, 120, 121] {
            collector.record_history(HistoryPoint {
                timestamp: String::new(),
                epoch,
                cpu_percent: 1.,
                memory_percent: 3.,
                disk_percent: Some(25.),
                load_one: 0.,
                rx_bytes_per_sec: 1.,
                tx_bytes_per_sec: 1.,
                database: (epoch == 60).then_some(DatabaseSample {
                    connections: 3,
                    usage_percent: 5.,
                    slow_queries_delta: Some(1),
                }),
            });
        }
        assert_eq!(collector.history.len(), 2);
        assert_eq!(collector.history[0].database.unwrap().connections, 3);
        assert!(collector.history[1].database.is_none());
    }

    #[test]
    fn collect_status_returns_valid_structure_and_handles_repeat_sampling() {
        assert!(collect_sample(false, None).unwrap().is_none());
        {
            let collector = COLLECTOR.get().unwrap().lock().unwrap();
            assert!(!collector.history.is_empty());
            assert!(collector.sys.processes().is_empty());
        }
        let first_raw = collect_server_status_json().expect("first sample should succeed");
        let first: serde_json::Value =
            serde_json::from_str(&first_raw).expect("first sample should be valid json");

        assert!(first["collected_at"].as_str().unwrap_or("").ends_with('Z'));
        let cpu_pct = first["cpu"]["usage_percent"].as_f64().unwrap();
        assert!((0.0..=100.0).contains(&cpu_pct));
        assert!(first["cpu"]["logical_cores"].as_u64().unwrap() >= 1);

        let mem_pct = first["memory"]["usage_percent"].as_f64().unwrap();
        assert!((0.0..=100.0).contains(&mem_pct));
        assert!(first["memory"]["total_bytes"].as_u64().unwrap() > 0);
        assert!(first["disks"].is_array());
        assert!(first["networks"].is_array());
        let processes = first["top_processes"].as_array().unwrap();
        let count = first["host"]["process_count"].as_u64().unwrap() as usize;
        assert_eq!(processes.len(), count.min(8));
        let rank = |process: &serde_json::Value| {
            (
                process["cpu_percent"].as_f64().unwrap(),
                process["memory_bytes"].as_u64().unwrap(),
            )
        };
        assert!(processes
            .windows(2)
            .all(|pair| rank(&pair[0]) >= rank(&pair[1])));
        assert_eq!(
            first["cpu"]["per_core_percent"].as_array().unwrap().len() as u64,
            first["cpu"]["logical_cores"].as_u64().unwrap()
        );

        std::thread::sleep(Duration::from_millis(120));
        let second_raw = collect_server_status_json().expect("second sample should succeed");
        let second: serde_json::Value =
            serde_json::from_str(&second_raw).expect("second sample should be valid json");
        assert!(
            second["network_total"]["rx_bytes_per_sec"]
                .as_f64()
                .unwrap()
                >= 0.0
        );
        assert!(
            second["network_total"]["tx_bytes_per_sec"]
                .as_f64()
                .unwrap()
                >= 0.0
        );

        let hist_raw = collect_server_history_json(60).expect("history should succeed");
        let hist: serde_json::Value =
            serde_json::from_str(&hist_raw).expect("history should be valid json");
        let arr = hist.as_array().expect("history should be array");
        assert!(!arr.is_empty());
        assert!(arr[0]["timestamp"].as_str().unwrap_or("").ends_with('Z'));
    }

    #[test]
    fn parse_cgroup_v2_cpu_max_handles_quota_and_max() {
        assert_eq!(parse_cgroup_v2_cpu_max("200000 100000\n"), Some(2.0));
        assert_eq!(parse_cgroup_v2_cpu_max("50000 100000"), Some(0.5));
        assert_eq!(parse_cgroup_v2_cpu_max("max 100000"), None);
        assert_eq!(parse_cgroup_v2_cpu_max(""), None);
    }
}
