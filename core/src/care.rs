//! Predictive care: looks ahead using measurements Tidyelp already keeps.
//! Everything here only reads and reports. Nothing changes the computer.
//!
//! - `forecast`: when the main disk may run out of space, from the daily
//!   free-space readings.
//! - `Growth`: apps whose memory keeps climbing across many samples.
//! - `startup_items`: what starts at login (read-only list).
//! - `crashes`: which apps crashed this week, by name and count only.

use crate::db::DiskDay;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

// ---------- Storage forecast ----------

/// Fewer readings than this and any trend is guesswork.
pub const MIN_DAYS: usize = 7;
/// Ignore a decline slower than this (GB per day); it is noise.
const MIN_LOSS_PER_DAY: f64 = 0.05;
/// The line must explain at least this much of the change (R squared).
const MIN_FIT: f64 = 0.6;
/// Don't warn about something more than half a year away.
const MAX_DAYS_AHEAD: f64 = 180.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Forecast {
    pub mount: String,
    pub free_gb: f64,
    /// Average loss per day over the readings, in GB.
    pub gb_per_day: f64,
    pub days_left: u32,
    pub readings: usize,
    pub text: String,
}

/// Days since 1970-01-01 for a "YYYY-MM-DD" date.
fn day_number(day: &str) -> Option<i64> {
    let mut parts = day.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Predicts when the biggest disk runs out of free space. Returns `None`
/// unless there are at least `MIN_DAYS` readings, free space is clearly
/// shrinking, and the trend is steady enough to trust.
pub fn forecast(days: &[DiskDay]) -> Option<Forecast> {
    let main = days.iter().max_by(|a, b| a.total_gb.total_cmp(&b.total_gb))?.mount.clone();
    let mut points: Vec<(f64, f64)> = days
        .iter()
        .filter(|d| d.mount == main)
        .filter_map(|d| Some((day_number(&d.day)? as f64, d.free_gb)))
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| a.0 == b.0);
    if points.len() < MIN_DAYS {
        return None;
    }
    let n = points.len() as f64;
    let mx = points.iter().map(|p| p.0).sum::<f64>() / n;
    let my = points.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let syy: f64 = points.iter().map(|p| (p.1 - my).powi(2)).sum();
    if sxx == 0.0 || syy == 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let fit = sxy * sxy / (sxx * syy);
    if slope > -MIN_LOSS_PER_DAY || fit < MIN_FIT {
        return None;
    }
    let free_gb = points.last()?.1;
    let days_left = free_gb / -slope;
    if !(0.0..=MAX_DAYS_AHEAD).contains(&days_left) {
        return None;
    }
    let days_left = days_left.floor() as u32;
    let when = match days_left {
        0..=1 => "in about a day".to_string(),
        2..=13 => format!("in about {days_left} days"),
        14..=59 => format!("in about {} weeks", (days_left + 3) / 7),
        _ => format!("in about {} months", (days_left + 15) / 30),
    };
    let text = format!(
        "At the rate of the last {} days (about {:.1} GB a day), your main disk could be full {when}. \
         This is an estimate from past readings, not a promise.",
        points.len(),
        -slope
    );
    Some(Forecast { mount: main, free_gb, gb_per_day: -slope, days_left, readings: points.len(), text })
}

// ---------- Apps whose memory keeps growing ----------

/// Keep this many samples per app (at one per 10 minutes, two hours).
pub const GROWTH_SAMPLES: usize = 12;
/// Need at least this many samples (one hour) before saying anything.
const GROWTH_MIN_SAMPLES: usize = 6;
/// Ignore growth smaller than this, in MB.
const GROWTH_MIN_MB: u64 = 300;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Growing {
    pub name: String,
    pub from_mb: u64,
    pub to_mb: u64,
    pub minutes: u64,
}

/// Remembers recent memory readings per app name, in memory only.
#[derive(Debug, Default)]
pub struct Growth {
    seen: HashMap<String, VecDeque<u64>>,
}

impl Growth {
    /// Adds one sample: total memory per app name, in MB. Apps missing from a
    /// sample have closed, so their history is dropped.
    pub fn sample(&mut self, apps: &[(String, u64)]) {
        let mut now: HashMap<&str, u64> = HashMap::new();
        for (name, mb) in apps {
            *now.entry(name.as_str()).or_default() += mb;
        }
        self.seen.retain(|name, _| now.contains_key(name.as_str()));
        for (name, mb) in now {
            let q = self.seen.entry(name.to_string()).or_default();
            q.push_back(mb);
            while q.len() > GROWTH_SAMPLES {
                q.pop_front();
            }
        }
    }

    /// Apps that have grown steadily: at least `GROWTH_MIN_MB` and half again
    /// their starting size, rising in at least 4 of every 5 steps.
    pub fn growing(&self, minutes_per_sample: u64) -> Vec<Growing> {
        let mut out: Vec<Growing> = self
            .seen
            .iter()
            .filter_map(|(name, q)| {
                if q.len() < GROWTH_MIN_SAMPLES {
                    return None;
                }
                let first = *q.front()?;
                let last = *q.back()?;
                let rises = q.iter().zip(q.iter().skip(1)).filter(|(a, b)| b >= a).count();
                let steps = q.len() - 1;
                let steady = rises * 5 >= steps * 4;
                let big = last >= first + GROWTH_MIN_MB && last * 2 >= first * 3;
                (steady && big).then(|| Growing {
                    name: name.clone(),
                    from_mb: first,
                    to_mb: last,
                    minutes: steps as u64 * minutes_per_sample,
                })
            })
            .collect();
        out.sort_by_key(|g| std::cmp::Reverse(g.to_mb - g.from_mb));
        out
    }
}

// ---------- Startup items (read-only) ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartupItem {
    pub name: String,
    /// Where it was found, in plain words, e.g. "Your login items".
    pub source: String,
    /// False when the entry exists but is turned off.
    pub enabled: bool,
}

/// Reads the Name and whether a Linux autostart .desktop entry is turned off.
pub fn parse_desktop_entry(text: &str) -> Option<(String, bool)> {
    let mut in_entry = false;
    let mut name = None;
    let mut enabled = true;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            name.get_or_insert_with(|| v.trim().to_string());
        } else if line == "Hidden=true" || line == "X-GNOME-Autostart-enabled=false" {
            enabled = false;
        }
    }
    name.filter(|n| !n.is_empty()).map(|n| (n, enabled))
}

/// A readable name from a launch agent file such as "com.example.Helper.plist".
pub fn plist_name(file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".plist")?;
    if stem.is_empty() || stem.starts_with('.') {
        return None;
    }
    Some(stem.to_string())
}

/// Lists entries in one folder, reading at most 200 files of up to 64 KB each.
/// Symlinks are skipped so a planted link can't make us read elsewhere.
fn files_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort();
    out.truncate(200);
    out
}

fn read_small(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

pub fn linux_autostart(dir: &Path) -> Vec<StartupItem> {
    files_in(dir)
        .into_iter()
        .filter(|(n, _)| n.ends_with(".desktop"))
        .filter_map(|(_, p)| {
            let (name, enabled) = parse_desktop_entry(&read_small(&p)?)?;
            Some(StartupItem { name, source: "Your autostart folder".into(), enabled })
        })
        .collect()
}

pub fn mac_launch_agents(dir: &Path, source: &str) -> Vec<StartupItem> {
    files_in(dir)
        .into_iter()
        .filter_map(|(n, _)| plist_name(&n))
        .map(|name| StartupItem { name, source: source.into(), enabled: true })
        .collect()
}

/// Shortcuts in the Windows Startup folder, named without ".lnk".
pub fn startup_folder(dir: &Path) -> Vec<StartupItem> {
    files_in(dir)
        .into_iter()
        .filter(|(n, _)| !n.eq_ignore_ascii_case("desktop.ini") && !n.starts_with('.'))
        .map(|(n, _)| {
            let name = n.strip_suffix(".lnk").or_else(|| n.strip_suffix(".LNK")).unwrap_or(&n).to_string();
            StartupItem { name, source: "Your Startup folder".into(), enabled: true }
        })
        .collect()
}

#[cfg(windows)]
fn registry_run(all_users: bool) -> Vec<StartupItem> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumValueW, RegOpenKeyExW,
    };
    let path: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0".encode_utf16().collect();
    let root = if all_users { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    let source = if all_users { "Starts for every user" } else { "Starts when you sign in" };
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: path is NUL-terminated and key is a valid out pointer.
    if unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..200u32 {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        // SAFETY: buffers are valid for the lengths given; data is not requested.
        let r = unsafe {
            RegEnumValueW(
                key,
                i,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if r != ERROR_SUCCESS {
            break;
        }
        let n = String::from_utf16_lossy(&name[..len as usize]);
        if !n.is_empty() {
            out.push(StartupItem { name: n, source: source.into(), enabled: true });
        }
    }
    // SAFETY: key was opened above.
    unsafe { RegCloseKey(key) };
    out
}

/// What starts at login on this computer. Read-only: Tidyelp never edits these.
pub fn startup_items() -> Vec<StartupItem> {
    let mut out = Vec::new();
    #[cfg(target_os = "linux")]
    if let Some(cfg) = dirs::config_dir() {
        out.extend(linux_autostart(&cfg.join("autostart")));
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            out.extend(mac_launch_agents(&home.join("Library/LaunchAgents"), "Your launch agents"));
        }
        out.extend(mac_launch_agents(Path::new("/Library/LaunchAgents"), "Launch agents for every user"));
    }
    #[cfg(windows)]
    {
        out.extend(registry_run(false));
        out.extend(registry_run(true));
        if let Some(cfg) = dirs::config_dir() {
            out.extend(startup_folder(&cfg.join("Microsoft\\Windows\\Start Menu\\Programs\\Startup")));
        }
    }
    out
}

// ---------- Crash summary ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CrashCount {
    pub app: String,
    pub count: u32,
}

/// The app name in a macOS crash report file name, e.g.
/// "Safari-2026-12-01-101112.ips" gives "Safari".
pub fn mac_crash_app(file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".ips").or_else(|| file_name.strip_suffix(".crash"))?;
    // The date starts at the first "-YYYY-" part.
    let bytes = stem.as_bytes();
    let cut = (0..bytes.len()).find(|&i| {
        bytes[i] == b'-'
            && bytes.len() >= i + 6
            && bytes[i + 1..i + 5].iter().all(u8::is_ascii_digit)
            && bytes[i + 5] == b'-'
    })?;
    let app = stem[..cut].trim();
    (!app.is_empty()).then(|| app.to_string())
}

/// The app name in a Windows Error Reporting folder name, e.g.
/// "AppCrash_chrome.exe_7c0c9f…_cab_1a2b" gives "chrome.exe".
pub fn wer_crash_app(dir_name: &str) -> Option<String> {
    let rest = dir_name.strip_prefix("AppCrash_").or_else(|| dir_name.strip_prefix("AppHang_"))?;
    let lower = rest.to_ascii_lowercase();
    let end = lower.find(".exe_").map(|i| i + 4).or_else(|| rest.find('_'))?;
    let app = &rest[..end];
    (!app.is_empty()).then(|| app.to_string())
}

/// Counts crash reports newer than `since` in the given folders, using
/// `name_of` to read the app name from each entry's name. Only names and
/// dates are read, never the report contents.
pub fn count_crashes(dirs: &[PathBuf], since: SystemTime, name_of: fn(&str) -> Option<String>) -> Vec<CrashCount> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten().take(2000) {
            let Ok(meta) = e.metadata() else { continue };
            if meta.modified().map(|m| m < since).unwrap_or(true) {
                continue;
            }
            if let Some(app) = name_of(&e.file_name().to_string_lossy()) {
                *counts.entry(app).or_default() += 1;
            }
        }
    }
    let mut out: Vec<CrashCount> = counts.into_iter().map(|(app, count)| CrashCount { app, count }).collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then(a.app.cmp(&b.app)));
    out
}

/// Whether this computer has a crash report folder Tidyelp knows how to read.
pub const CRASHES_SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

/// Apps that crashed in the last 7 days, most first. Empty on Linux.
pub fn crashes() -> Vec<CrashCount> {
    let since = SystemTime::now() - Duration::from_secs(7 * 24 * 3600);
    #[cfg(target_os = "macos")]
    {
        let folders: Vec<PathBuf> =
            dirs::home_dir().map(|h| h.join("Library/Logs/DiagnosticReports")).into_iter().collect();
        count_crashes(&folders, since, mac_crash_app)
    }
    #[cfg(windows)]
    {
        let mut folders: Vec<PathBuf> = Vec::new();
        let roots = dirs::data_local_dir().into_iter().chain(std::env::var_os("ProgramData").map(PathBuf::from));
        for root in roots {
            folders.push(root.join("Microsoft\\Windows\\WER\\ReportArchive"));
            folders.push(root.join("Microsoft\\Windows\\WER\\ReportQueue"));
        }
        count_crashes(&folders, since, wer_crash_app)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = since;
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: u32, free: f64) -> DiskDay {
        DiskDay { day: format!("2026-11-{n:02}"), mount: "/".into(), total_gb: 500.0, free_gb: free }
    }

    #[test]
    fn day_numbers_count_real_calendar_days() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2026-03-01").unwrap() - day_number("2026-02-28").unwrap(), 1);
        assert_eq!(day_number("2024-03-01").unwrap() - day_number("2024-02-28").unwrap(), 2);
        assert_eq!(day_number("2026-13-01"), None);
        assert_eq!(day_number("nonsense"), None);
    }

    #[test]
    fn forecast_needs_a_week_of_readings() {
        let six: Vec<DiskDay> = (1..=6).map(|n| day(n, 60.0 - n as f64 * 2.0)).collect();
        assert_eq!(forecast(&six), None);
    }

    #[test]
    fn steady_loss_gives_an_estimate() {
        // Losing 2 GB a day, 40 GB left on the last day: about 20 days.
        let days: Vec<DiskDay> = (1..=10).map(|n| day(n, 60.0 - n as f64 * 2.0)).collect();
        let f = forecast(&days).unwrap();
        assert_eq!(f.days_left, 20);
        assert!((f.gb_per_day - 2.0).abs() < 1e-9);
        assert_eq!(f.readings, 10);
        assert!(f.text.contains("about 3 weeks"), "{}", f.text);
        assert!(f.text.contains("not a promise"));
    }

    #[test]
    fn no_forecast_when_space_is_flat_growing_or_noisy() {
        let flat: Vec<DiskDay> = (1..=10).map(|n| day(n, 50.0 + if n % 2 == 0 { 0.01 } else { 0.0 })).collect();
        assert_eq!(forecast(&flat), None);
        let growing: Vec<DiskDay> = (1..=10).map(|n| day(n, 40.0 + n as f64)).collect();
        assert_eq!(forecast(&growing), None);
        // Big swings up and down with only a slight overall drop.
        let noisy: Vec<DiskDay> =
            (1..=10).map(|n| day(n, if n % 2 == 0 { 80.0 } else { 40.0 } - n as f64 * 0.2)).collect();
        assert_eq!(forecast(&noisy), None);
    }

    #[test]
    fn far_away_runs_out_are_not_mentioned() {
        // 0.1 GB a day with 400 GB free is years away.
        let days: Vec<DiskDay> = (1..=10).map(|n| day(n, 401.0 - n as f64 * 0.1)).collect();
        assert_eq!(forecast(&days), None);
    }

    #[test]
    fn forecast_uses_the_biggest_disk_only() {
        let mut days: Vec<DiskDay> = (1..=10).map(|n| day(n, 300.0)).collect();
        for n in 1..=10 {
            days.push(DiskDay {
                day: format!("2026-11-{n:02}"),
                mount: "/small".into(),
                total_gb: 32.0,
                free_gb: 20.0 - n as f64,
            });
        }
        assert_eq!(forecast(&days), None);
    }

    fn apps(list: &[(&str, u64)]) -> Vec<(String, u64)> {
        list.iter().map(|(n, m)| (n.to_string(), *m)).collect()
    }

    #[test]
    fn steady_growth_is_reported_after_an_hour() {
        let mut g = Growth::default();
        for i in 0..5u64 {
            g.sample(&apps(&[("Leaky", 400 + i * 150), ("Calm", 500)]));
        }
        assert!(g.growing(10).is_empty(), "too few samples");
        for i in 5..8u64 {
            g.sample(&apps(&[("Leaky", 400 + i * 150), ("Calm", 500)]));
        }
        let found = g.growing(10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Leaky");
        assert_eq!((found[0].from_mb, found[0].to_mb, found[0].minutes), (400, 1450, 70));
    }

    #[test]
    fn jumpy_or_small_growth_and_closed_apps_are_ignored() {
        let mut g = Growth::default();
        let jumpy = [400, 900, 300, 1000, 350, 1100, 300, 1200];
        for (i, j) in jumpy.iter().enumerate() {
            g.sample(&apps(&[("Jumpy", *j), ("Small", 100 + i as u64 * 20)]));
        }
        assert!(g.growing(10).is_empty());
        // An app that closes loses its history.
        let mut g = Growth::default();
        for i in 0..8u64 {
            g.sample(&apps(&[("Leaky", 400 + i * 150)]));
        }
        g.sample(&apps(&[("Other", 10)]));
        assert!(g.growing(10).is_empty());
    }

    #[test]
    fn helper_processes_with_one_name_are_added_together() {
        let mut g = Growth::default();
        for i in 0..8u64 {
            g.sample(&apps(&[("Browser", 200 + i * 60), ("Browser", 200 + i * 60)]));
        }
        let found = g.growing(10);
        assert_eq!(found[0].from_mb, 400);
        assert_eq!(found[0].to_mb, 1240);
    }

    #[test]
    fn samples_are_capped() {
        let mut g = Growth::default();
        for i in 0..40u64 {
            g.sample(&apps(&[("A", i)]));
        }
        assert_eq!(g.seen["A"].len(), GROWTH_SAMPLES);
    }

    #[test]
    fn desktop_entries_are_read_safely() {
        let on = "[Desktop Entry]\nType=Application\nName=Syncer\nExec=/usr/bin/syncer\n";
        assert_eq!(parse_desktop_entry(on), Some(("Syncer".into(), true)));
        let off = "[Desktop Entry]\nName=Chat\nX-GNOME-Autostart-enabled=false\n";
        assert_eq!(parse_desktop_entry(off), Some(("Chat".into(), false)));
        let hidden = "[Desktop Entry]\nName=Old\nHidden=true\n[Desktop Action x]\nName=Other\n";
        assert_eq!(parse_desktop_entry(hidden), Some(("Old".into(), false)));
        assert_eq!(parse_desktop_entry("[Other]\nName=X\n"), None);
        assert_eq!(parse_desktop_entry("garbage"), None);
    }

    #[test]
    fn autostart_folder_is_listed_without_following_links() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.desktop"), "[Desktop Entry]\nName=Alpha\n").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "[Desktop Entry]\nName=Nope\n").unwrap();
        std::fs::write(dir.path().join("big.desktop"), "x".repeat(70 * 1024)).unwrap();
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::fs::write(outside.path().join("s.desktop"), "[Desktop Entry]\nName=Secret\n").unwrap();
            std::os::unix::fs::symlink(outside.path().join("s.desktop"), dir.path().join("s.desktop")).unwrap();
        }
        let items = linux_autostart(dir.path());
        assert_eq!(items, vec![StartupItem { name: "Alpha".into(), source: "Your autostart folder".into(), enabled: true }]);
    }

    #[test]
    fn launch_agents_and_startup_shortcuts_get_plain_names() {
        assert_eq!(plist_name("com.example.helper.plist"), Some("com.example.helper".into()));
        assert_eq!(plist_name(".hidden.plist"), None);
        assert_eq!(plist_name("readme.txt"), None);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Music.lnk"), "").unwrap();
        std::fs::write(dir.path().join("desktop.ini"), "").unwrap();
        let names: Vec<String> = startup_folder(dir.path()).into_iter().map(|i| i.name).collect();
        assert_eq!(names, vec!["Music".to_string()]);
    }

    #[test]
    fn crash_names_are_read_from_report_names() {
        assert_eq!(mac_crash_app("Safari-2026-12-01-101112.ips"), Some("Safari".into()));
        assert_eq!(mac_crash_app("Google Chrome Helper-2026-12-01-101112.crash"), Some("Google Chrome Helper".into()));
        assert_eq!(mac_crash_app("my-app-2026-12-01-101112.ips"), Some("my-app".into()));
        assert_eq!(mac_crash_app("notes.txt"), None);
        assert_eq!(mac_crash_app("-2026-12-01.ips"), None);
        assert_eq!(wer_crash_app("AppCrash_chrome.exe_7c0c9f2a_cab_1a2b"), Some("chrome.exe".into()));
        assert_eq!(wer_crash_app("AppHang_Teams.EXE_abc_def"), Some("Teams.EXE".into()));
        assert_eq!(wer_crash_app("Critical_svc_abc"), None);
    }

    #[test]
    fn crashes_are_counted_for_the_last_week_only() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Safari-2026-12-01-1.ips", "Safari-2026-12-02-2.ips", "Mail-2026-12-02-3.ips", "x.txt"] {
            std::fs::write(dir.path().join(name), "contents are never read").unwrap();
        }
        let now = SystemTime::now();
        let counts = count_crashes(&[dir.path().to_path_buf()], now - Duration::from_secs(3600), mac_crash_app);
        assert_eq!(
            counts,
            vec![CrashCount { app: "Safari".into(), count: 2 }, CrashCount { app: "Mail".into(), count: 1 }]
        );
        let later = count_crashes(&[dir.path().to_path_buf()], now + Duration::from_secs(3600), mac_crash_app);
        assert!(later.is_empty());
    }
}
