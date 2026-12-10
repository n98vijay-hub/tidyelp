// Is this computer running on battery, and how full is it? Read-only, used
// only to slow Pip down when the battery is low. Windows asks the system
// (GetSystemPowerStatus); Linux reads /sys/class/power_supply; Mac isn't
// supported yet, so Pip only saves battery there when the user picks it.

use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PowerStatus {
    /// None when the computer can't tell (or has no battery).
    pub on_battery: Option<bool>,
    /// Battery charge, 0 to 100, when known.
    pub percent: Option<u8>,
}

#[cfg(windows)]
pub fn status() -> PowerStatus {
    #[repr(C)]
    #[derive(Default)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
    }
    let mut s = SystemPowerStatus::default();
    // SAFETY: the function fills one SYSTEM_POWER_STATUS through a valid pointer.
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.battery_flag == 128 {
        return PowerStatus::default();
    }
    PowerStatus {
        on_battery: match s.ac_line_status {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        },
        percent: (s.battery_life_percent <= 100).then_some(s.battery_life_percent),
    }
}

#[cfg(target_os = "linux")]
pub fn status() -> PowerStatus {
    from_sysfs(Path::new("/sys/class/power_supply"))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn status() -> PowerStatus {
    PowerStatus::default()
}

/// Reads Linux power supplies: a mains adapter that's online means not on
/// battery; otherwise a discharging battery means on battery.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn from_sysfs(dir: &Path) -> PowerStatus {
    let read = |p: &Path, f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).ok();
    let Ok(entries) = std::fs::read_dir(dir) else { return PowerStatus::default() };
    let (mut mains, mut battery, mut discharging, mut percent) = (None, false, false, None);
    for e in entries.flatten() {
        let p = e.path();
        match read(&p, "type").as_deref() {
            Some("Mains") => mains = Some(mains.unwrap_or(false) || read(&p, "online").as_deref() == Some("1")),
            Some("Battery") => {
                battery = true;
                discharging |= read(&p, "status").as_deref() == Some("Discharging");
                percent = percent.or_else(|| read(&p, "capacity").and_then(|c| c.parse::<u8>().ok()).filter(|c| *c <= 100));
            }
            _ => {}
        }
    }
    if !battery {
        return PowerStatus::default();
    }
    let on_battery = match mains {
        Some(online) => Some(!online),
        None => Some(discharging),
    };
    PowerStatus { on_battery, percent }
}

#[tauri::command]
pub fn power_status() -> PowerStatus {
    status()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        for (f, v) in files {
            std::fs::write(d.join(f), format!("{v}\n")).unwrap();
        }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tidyelp-power-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn laptop_unplugged() {
        let d = tmp("unplugged");
        supply(&d, "AC", &[("type", "Mains"), ("online", "0")]);
        supply(&d, "BAT0", &[("type", "Battery"), ("status", "Discharging"), ("capacity", "23")]);
        assert_eq!(from_sysfs(&d), PowerStatus { on_battery: Some(true), percent: Some(23) });
    }

    #[test]
    fn laptop_plugged_in() {
        let d = tmp("plugged");
        supply(&d, "AC", &[("type", "Mains"), ("online", "1")]);
        supply(&d, "BAT0", &[("type", "Battery"), ("status", "Charging"), ("capacity", "80")]);
        assert_eq!(from_sysfs(&d), PowerStatus { on_battery: Some(false), percent: Some(80) });
    }

    #[test]
    fn desktop_without_battery_is_unknown() {
        let d = tmp("desktop");
        supply(&d, "AC", &[("type", "Mains"), ("online", "1")]);
        assert_eq!(from_sysfs(&d), PowerStatus::default());
        assert_eq!(from_sysfs(&d.join("missing")), PowerStatus::default());
    }

    #[test]
    fn battery_without_adapter_info_uses_its_own_status() {
        let d = tmp("noac");
        supply(&d, "BAT1", &[("type", "Battery"), ("status", "Discharging"), ("capacity", "250")]);
        assert_eq!(from_sysfs(&d), PowerStatus { on_battery: Some(true), percent: None });
    }
}
