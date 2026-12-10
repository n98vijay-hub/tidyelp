//! Reads computer health: disks, memory, CPU and the heaviest apps.

use serde::Serialize;
use sysinfo::{Disks, ProcessesToUpdate, System};

#[derive(Debug, Serialize)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub total_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Serialize)]
pub struct AppUsage {
    pub name: String,
    pub memory_mb: u64,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub disks: Vec<DiskInfo>,
    pub memory_used_pct: f64,
    pub cpu_used_pct: f32,
    pub top_apps: Vec<AppUsage>,
    /// 0 to 100, higher is better. A simple first formula; tuned later with real data.
    pub health_score: u8,
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn status() -> Result<Status, String> {
    let mut sys = System::new_all().map_err(|e| e.to_string())?;
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let disks: Vec<DiskInfo> = Disks::new_with_refreshed_list()
        .map_err(|e| e.to_string())?
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| DiskInfo {
            name: d.name().to_string_lossy().into_owned(),
            mount: d.mount_point().to_string_lossy().into_owned(),
            total_gb: round1(d.total_space() as f64 / GB),
            free_gb: round1(d.available_space() as f64 / GB),
        })
        .collect();

    let memory_used_pct = if sys.total_memory() > 0 {
        round1(sys.used_memory() as f64 / sys.total_memory() as f64 * 100.0)
    } else {
        0.0
    };
    let cpu_used_pct = sys.global_cpu_usage();

    let mut apps: Vec<AppUsage> = sys
        .processes()
        .values()
        .map(|p| AppUsage { name: p.name().to_string_lossy().into_owned(), memory_mb: p.memory() / (1024 * 1024) })
        .collect();
    apps.sort_by(|a, b| b.memory_mb.cmp(&a.memory_mb));
    apps.truncate(5);

    let min_free_pct = disks
        .iter()
        .map(|d| d.free_gb / d.total_gb * 100.0)
        .fold(100.0_f64, f64::min);
    let health_score = score(min_free_pct, memory_used_pct, cpu_used_pct as f64);

    Ok(Status { disks, memory_used_pct, cpu_used_pct, top_apps: apps, health_score })
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Penalizes low free disk space most, then memory and CPU pressure.
pub fn score(min_free_pct: f64, mem_pct: f64, cpu_pct: f64) -> u8 {
    let disk_pen = if min_free_pct < 20.0 { (20.0 - min_free_pct) * 2.0 } else { 0.0 };
    let mem_pen = if mem_pct > 70.0 { (mem_pct - 70.0) * 1.0 } else { 0.0 };
    let cpu_pen = if cpu_pct > 60.0 { (cpu_pct - 60.0) * 0.5 } else { 0.0 };
    (100.0 - disk_pen - mem_pen - cpu_pen).clamp(0.0, 100.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn healthy_machine_scores_100() {
        assert_eq!(score(50.0, 40.0, 10.0), 100);
    }

    #[test]
    fn full_disk_hurts_most() {
        assert!(score(2.0, 40.0, 10.0) < score(50.0, 90.0, 10.0));
    }
}
