// The desktop Pip: a small, frameless, transparent window that shows Pip and
// what Tidyelp is doing. It is off until the user turns it on. It can't do
// anything to files: its capability (capabilities/pip.json) allows only
// listening to Pip's events, dragging itself, opening the main window and
// hiding itself. Approvals always happen in the main window.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;
use tauri::{Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "pip";
/// Logical size of the Pip window. Kept tight around Pip so it covers little.
pub const WIDTH: f64 = 200.0;
pub const HEIGHT: f64 = 250.0;
const MARGIN: i32 = 24;
const HIDE_FOR_SECS: i64 = 3600;
/// Set while a fullscreen app or presentation has Pip tucked away.
static FULLSCREEN: AtomicBool = AtomicBool::new(false);
/// Until this time (ms), moves are Pip stepping aside, not the user's choice.
static ASIDE_UNTIL_MS: AtomicI64 = AtomicI64::new(0);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PipWindowSettings {
    /// Off by default; offered during onboarding and in settings.
    #[serde(default)]
    pub enabled: bool,
    /// Stay above other windows. Off by default.
    #[serde(default)]
    pub on_top: bool,
    /// No speech bubble; Pip only breathes.
    #[serde(default)]
    pub quiet: bool,
    /// Last position on each monitor, by monitor name, in physical pixels.
    #[serde(default)]
    pub positions: BTreeMap<String, (i32, i32)>,
    /// Unix time until which Pip stays hidden ("hide for 1 hour").
    #[serde(default)]
    pub hidden_until: i64,
}

/// What the interface sees (positions stay in Rust).
#[derive(Serialize, Clone, Debug)]
pub struct PipWindowView {
    pub enabled: bool,
    pub on_top: bool,
    pub quiet: bool,
    pub hidden_until: i64,
}

impl From<&PipWindowSettings> for PipWindowView {
    fn from(s: &PipWindowSettings) -> Self {
        PipWindowView { enabled: s.enabled, on_top: s.on_top, quiet: s.quiet, hidden_until: s.hidden_until }
    }
}

pub struct PipWindowState(pub Mutex<PipWindowSettings>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Where the window goes: the saved spot if it still fits on a monitor that's
/// connected now, pulled fully onto that monitor; otherwise the bottom-right
/// corner of the first monitor. Monitors are work areas (no taskbar or dock).
pub fn place(saved: Option<(i32, i32)>, size: (i32, i32), monitors: &[Rect]) -> Option<(i32, i32)> {
    let first = monitors.first()?;
    let (w, h) = size;
    if let Some((x, y)) = saved {
        let (cx, cy) = (x + w / 2, y + h / 2);
        if let Some(m) = monitors.iter().find(|m| cx >= m.x && cx < m.x + m.w && cy >= m.y && cy < m.y + m.h) {
            return Some((clamp(x, m.x, m.x + m.w - w), clamp(y, m.y, m.y + m.h - h)));
        }
    }
    Some((clamp(first.x + first.w - w - MARGIN, first.x, first.x + first.w - w), clamp(first.y + first.h - h - MARGIN, first.y, first.y + first.h - h)))
}

/// Like `i32::clamp`, but a window bigger than the monitor keeps its top-left on screen.
fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if hi < lo { lo } else { v.clamp(lo, hi) }
}

/// Where Pip steps to when the cursor lingers on it: the other side of the
/// same monitor, same height.
pub fn aside(x: i32, w: i32, m: Rect) -> i32 {
    let centre = x + w / 2;
    if centre < m.x + m.w / 2 { clamp(m.x + m.w - w - MARGIN, m.x, m.x + m.w - w) } else { clamp(m.x + MARGIN, m.x, m.x + m.w - w) }
}

/// Windows' own answer to "is a fullscreen app, game or presentation running?"
/// (SHQueryUserNotificationState): busy, Direct3D fullscreen, presentation mode.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn fullscreen_state(quns: i32) -> bool {
    matches!(quns, 2..=4)
}

#[cfg(windows)]
pub fn fullscreen_now() -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    let mut state = 0i32;
    // SAFETY: the function writes one i32 through a valid pointer and returns an HRESULT.
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr == 0 && fullscreen_state(state)
}

/// Mac and Linux have no reliable signal yet; "hide for 1 hour" covers them.
#[cfg(not(windows))]
pub fn fullscreen_now() -> bool {
    false
}

/// Tucks Pip away while a fullscreen app or presentation runs (Windows), and
/// brings it back after.
pub fn start_fullscreen_watch(app: tauri::AppHandle) {
    if !cfg!(windows) {
        return;
    }
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let now = fullscreen_now();
            if now == FULLSCREEN.swap(now, Ordering::Relaxed) {
                continue;
            }
            if now {
                if let Some(w) = app.get_webview_window(LABEL) {
                    let _ = w.hide();
                }
            } else {
                let _ = open(&app);
            }
        }
    });
}

fn path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("pip_window.json"))
}

pub fn load(app: &tauri::AppHandle) -> PipWindowSettings {
    path(app).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(app: &tauri::AppHandle, s: &PipWindowSettings) -> Result<(), String> {
    let p = path(app).ok_or("No config folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn monitors(app: &tauri::AppHandle) -> Vec<(String, Rect)> {
    let mut list: Vec<(String, Rect)> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let a = m.work_area();
            let name = m.name().cloned().unwrap_or_else(|| format!("monitor-{i}"));
            (name, Rect { x: a.position.x, y: a.position.y, w: a.size.width as i32, h: a.size.height as i32 })
        })
        .collect();
    // The primary monitor first, so a lost window lands there.
    if let Ok(Some(p)) = app.primary_monitor()
        && let Some(i) = list.iter().position(|(n, _)| Some(n) == p.name())
    {
        let primary = list.remove(i);
        list.insert(0, primary);
    }
    list
}

/// Shows the Pip window, making it if needed, unless it's off or hidden for now.
pub fn open(app: &tauri::AppHandle) -> Result<(), String> {
    let s = app.state::<PipWindowState>().0.lock().map_err(|e| e.to_string())?.clone();
    if !s.enabled || s.hidden_until > tidyelp_core::db::now() || FULLSCREEN.load(Ordering::Relaxed) {
        return Ok(());
    }
    let window = match app.get_webview_window(LABEL) {
        Some(w) => w,
        None => WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=pip".into()))
            .title("Pip")
            .inner_size(WIDTH, HEIGHT)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .skip_taskbar(true)
            .always_on_top(s.on_top)
            .visible(false)
            .build()
            .map_err(|e| e.to_string())?,
    };
    let _ = window.set_always_on_top(s.on_top);
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
    let screens = monitors(app);
    let rects: Vec<Rect> = screens.iter().map(|(_, r)| *r).collect();
    // Try the spot saved for each connected monitor, primary first.
    let saved = screens.iter().find_map(|(n, _)| s.positions.get(n).copied());
    if let Some((x, y)) = place(saved, size, &rects) {
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    window.show().map_err(|e| e.to_string())
}

pub fn close(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}

/// Remembers where the user dragged Pip, per monitor.
pub fn moved(app: &tauri::AppHandle, x: i32, y: i32) {
    if now_ms() < ASIDE_UNTIL_MS.load(Ordering::Relaxed) {
        return;
    }
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let Ok(Some(m)) = w.current_monitor() else { return };
    let name = m.name().cloned().unwrap_or_else(|| "monitor-0".into());
    let state = app.state::<PipWindowState>();
    let Ok(mut s) = state.0.lock() else { return };
    if s.positions.get(&name) != Some(&(x, y)) {
        s.positions.insert(name, (x, y));
        let _ = save(app, &s);
    }
}

fn changed(app: &tauri::AppHandle, s: &PipWindowSettings) {
    let _ = app.emit("pip://window", PipWindowView::from(s));
}

#[tauri::command]
pub fn get_pip_window(state: tauri::State<PipWindowState>) -> Result<PipWindowView, String> {
    Ok(PipWindowView::from(&*state.0.lock().map_err(|e| e.to_string())?))
}

/// Turns the desktop Pip on or off and sets its options. Main window only.
#[tauri::command]
pub fn set_pip_window(app: tauri::AppHandle, enabled: bool, on_top: bool, quiet: bool) -> Result<PipWindowView, String> {
    let s = {
        let state = app.state::<PipWindowState>();
        let mut s = state.0.lock().map_err(|e| e.to_string())?;
        // Turning Pip on again cancels "hide for 1 hour".
        if enabled && !s.enabled {
            s.hidden_until = 0;
        }
        s.enabled = enabled;
        s.on_top = on_top;
        s.quiet = quiet;
        save(&app, &s)?;
        s.clone()
    };
    if enabled { open(&app)? } else { close(&app) }
    changed(&app, &s);
    Ok(PipWindowView::from(&s))
}

/// Clicking the desktop Pip opens Tidyelp.
#[tauri::command]
pub fn pip_open_main(app: tauri::AppHandle) {
    crate::show_main(&app);
}

/// The cursor lingered on Pip: step to the other side of the screen so Pip
/// never sits on top of what the user is working on. Not saved as the user's spot.
#[tauri::command]
pub fn pip_move_aside(app: tauri::AppHandle) -> Result<(), String> {
    let w = app.get_webview_window(LABEL).ok_or("Pip isn't showing")?;
    let pos = w.outer_position().map_err(|e| e.to_string())?;
    let size = w.outer_size().map_err(|e| e.to_string())?;
    let m = w.current_monitor().map_err(|e| e.to_string())?.ok_or("No monitor")?;
    let a = m.work_area();
    let rect = Rect { x: a.position.x, y: a.position.y, w: a.size.width as i32, h: a.size.height as i32 };
    ASIDE_UNTIL_MS.store(now_ms() + 800, Ordering::Relaxed);
    w.set_position(PhysicalPosition::new(aside(pos.x, size.width as i32, rect), pos.y)).map_err(|e| e.to_string())
}

/// Hides the desktop Pip for an hour, then it comes back on its own.
#[tauri::command]
pub fn pip_hide_for_hour(app: tauri::AppHandle) -> Result<(), String> {
    hide_for(&app, HIDE_FOR_SECS)
}

pub fn hide_for(app: &tauri::AppHandle, secs: i64) -> Result<(), String> {
    let until = tidyelp_core::db::now() + secs;
    let s = {
        let state = app.state::<PipWindowState>();
        let mut s = state.0.lock().map_err(|e| e.to_string())?;
        s.hidden_until = until;
        save(app, &s)?;
        s.clone()
    };
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
    changed(app, &s);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs.max(0) as u64 + 1));
        // Only if nothing changed meanwhile (turned off, or hidden again later).
        let due = app.state::<PipWindowState>().0.lock().map(|s| s.hidden_until == until).unwrap_or(false);
        if due {
            let _ = open(&app);
        }
    });
    Ok(())
}

/// Brings the desktop Pip back early, from the main window's settings.
#[tauri::command]
pub fn show_pip_now(app: tauri::AppHandle) -> Result<(), String> {
    unhide(&app)
}

/// Shows the desktop Pip again after "hide for 1 hour".
pub fn unhide(app: &tauri::AppHandle) -> Result<(), String> {
    let s = {
        let state = app.state::<PipWindowState>();
        let mut s = state.0.lock().map_err(|e| e.to_string())?;
        s.hidden_until = 0;
        save(app, &s)?;
        s.clone()
    };
    changed(app, &s);
    open(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };
    const B: Rect = Rect { x: 1920, y: 0, w: 1280, h: 984 };

    #[test]
    fn new_window_goes_bottom_right_of_first_monitor() {
        assert_eq!(place(None, (200, 250), &[A, B]), Some((1920 - 200 - 24, 1040 - 250 - 24)));
    }

    #[test]
    fn saved_spot_is_kept_when_it_fits() {
        assert_eq!(place(Some((100, 200)), (200, 250), &[A, B]), Some((100, 200)));
        assert_eq!(place(Some((2000, 50)), (200, 250), &[A, B]), Some((2000, 50)));
    }

    #[test]
    fn half_off_screen_is_pulled_back_on() {
        assert_eq!(place(Some((1800, 900)), (200, 250), &[A]), Some((1720, 790)));
        assert_eq!(place(Some((-50, -20)), (200, 250), &[A]), Some((0, 0)));
    }

    #[test]
    fn spot_on_an_unplugged_monitor_falls_back_to_the_first() {
        assert_eq!(place(Some((2500, 300)), (200, 250), &[A]), Some((1696, 766)));
    }

    #[test]
    fn window_bigger_than_monitor_keeps_its_corner_on_screen() {
        let tiny = Rect { x: 0, y: 0, w: 150, h: 150 };
        assert_eq!(place(None, (200, 250), &[tiny]), Some((0, 0)));
    }

    #[test]
    fn no_monitors_means_no_position() {
        assert_eq!(place(Some((1, 1)), (200, 250), &[]), None);
    }

    #[test]
    fn steps_aside_to_the_other_side_of_its_monitor() {
        assert_eq!(aside(100, 200, A), 1920 - 200 - 24);
        assert_eq!(aside(1600, 200, A), 24);
        assert_eq!(aside(1950, 200, B), 1920 + 1280 - 200 - 24);
    }

    #[test]
    fn only_fullscreen_states_hide_pip() {
        // 2 busy, 3 Direct3D fullscreen, 4 presentation mode
        assert!((2..=4).all(fullscreen_state));
        // 1 not present (locked), 5 normal, 6 quiet time, 7 store app
        assert!(![0, 1, 5, 6, 7].into_iter().any(fullscreen_state));
    }

    #[test]
    fn settings_default_to_off() {
        let s: PipWindowSettings = serde_json::from_str("{}").unwrap();
        assert!(!s.enabled && !s.on_top && !s.quiet);
    }

    /// The Pip window must never get file or system commands.
    #[test]
    fn pip_capability_grants_no_file_commands() {
        let cap: serde_json::Value = serde_json::from_str(include_str!("../capabilities/pip.json")).unwrap();
        assert_eq!(cap["windows"], serde_json::json!([LABEL]));
        let allowed = [
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            "core:window:allow-start-dragging",
            "allow-get-pip-window",
            "allow-pip-open-main",
            "allow-pip-hide-for-hour",
            "allow-pip-move-aside",
            "allow-power-status",
        ];
        for p in cap["permissions"].as_array().unwrap() {
            let p = p.as_str().expect("plain permission names only, no scopes");
            assert!(allowed.contains(&p), "pip window must not get {p}");
        }
    }

    /// And the main window's capability must not cover the Pip window.
    #[test]
    fn main_capability_is_main_only() {
        let cap: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert_eq!(cap["windows"], serde_json::json!(["main"]));
    }
}
