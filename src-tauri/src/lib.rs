use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tidyelp_core::organizer::{self, MoveRecord, Suggestion};
use tauri::Manager;
use tauri_plugin_notification::NotificationExt;
use tidyelp_core::{antivirus, brain, digest, problems, storage, system};

/// Moves made this session, newest last, so any can be undone.
#[derive(Default)]
struct UndoLog(Mutex<Vec<MoveRecord>>);

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn downloads_dir() -> Result<PathBuf, String> {
    dirs::download_dir().ok_or_else(|| "Could not find your Downloads folder".to_string())
}

fn documents_dir() -> Result<PathBuf, String> {
    dirs::document_dir().ok_or_else(|| "Could not find your Documents folder".to_string())
}

/// The folders Pip looks after for storage cleanup.
fn user_folders() -> Vec<PathBuf> {
    [dirs::download_dir(), dirs::document_dir(), dirs::desktop_dir(), dirs::picture_dir(), dirs::video_dir(), dirs::audio_dir()]
        .into_iter()
        .flatten()
        .collect()
}

#[tauri::command(async)]
fn system_status() -> Result<system::Status, String> {
    system::status()
}

/// Looks at Downloads and returns a suggestion per file. Moves nothing.
#[tauri::command(async)]
fn scan_downloads() -> Result<Vec<Suggestion>, String> {
    organizer::scan(&downloads_dir()?).map_err(|e| e.to_string())
}

/// Files one suggestion the user approved. Only files from Downloads are accepted.
#[tauri::command]
fn apply_suggestion(path: PathBuf, log: tauri::State<UndoLog>) -> Result<MoveRecord, String> {
    let downloads = downloads_dir()?;
    if path.parent() != Some(downloads.as_path()) {
        return Err("Pip only files things from your Downloads folder for now".into());
    }
    let s = organizer::classify(&path);
    let rec = organizer::apply(&s, &documents_dir()?).map_err(|e| e.to_string())?;
    log.0.lock().map_err(|e| e.to_string())?.push(rec.clone());
    Ok(rec)
}

/// Undoes the most recent move.
#[tauri::command]
fn undo_last(log: tauri::State<UndoLog>) -> Result<Option<PathBuf>, String> {
    let mut moves = log.0.lock().map_err(|e| e.to_string())?;
    match moves.pop() {
        Some(rec) => organizer::undo(&rec).map(Some).map_err(|e| e.to_string()),
        None => Ok(None),
    }
}

/// Duplicates, installers older than 30 days in Downloads, and files over 1 GB.
#[tauri::command(async)]
fn storage_report() -> Result<storage::Report, String> {
    let downloads = downloads_dir().ok();
    Ok(storage::analyze(&user_folders(), downloads.as_deref(), 30 * DAY, 1024 * 1024 * 1024))
}

/// Sends files the user picked to the Trash. Returns bytes moved (freed only once the Trash is emptied).
#[tauri::command(async)]
fn trash_files(paths: Vec<PathBuf>) -> Result<u64, String> {
    storage::move_to_trash(&paths, &user_folders())
}

#[tauri::command(async)]
fn find_problems() -> Result<Vec<problems::Problem>, String> {
    let status = system::status()?;
    let (_, temp_bytes) = problems::old_temp_files(&std::env::temp_dir(), 7 * DAY);
    Ok(problems::find(&status, temp_bytes))
}

/// Applies a fix after the user said yes. Returns bytes moved to the Trash, where that applies.
#[tauri::command(async)]
fn apply_fix(fix: problems::Fix) -> Result<u64, String> {
    match fix {
        problems::Fix::ClearOldTemp => {
            let temp = std::env::temp_dir();
            let (files, _) = problems::old_temp_files(&temp, 7 * DAY);
            // Some temp files are in use; trash what can be moved and skip the rest.
            Ok(files.iter().filter_map(|f| storage::move_to_trash(std::slice::from_ref(f), std::slice::from_ref(&temp)).ok()).sum())
        }
        problems::Fix::FreeSpace => Err("Open Free up space to choose what to remove".into()),
    }
}

/// Scans files downloaded in the last 7 days with Defender or ClamAV.
#[tauri::command(async)]
fn scan_for_viruses() -> Result<antivirus::ScanResult, String> {
    let downloads = downloads_dir()?;
    let now = std::time::SystemTime::now();
    let recent: Vec<PathBuf> = std::fs::read_dir(&downloads)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| {
            e.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok()).and_then(|t| now.duration_since(t).ok()).is_some_and(|a| a <= 7 * DAY)
        })
        .map(|e| e.path())
        .collect();
    Ok(antivirus::scan(&recent))
}

// ---- Pip's AI brain ----

/// Asks the local AI model. None means "use the built-in rules instead".
#[tauri::command(async)]
fn ask_pip(text: String, model: String, name: Option<String>, facts: Vec<String>) -> Option<brain::Intent> {
    let text: String = text.chars().take(500).collect();
    brain::ask_local(&model, &text, name.as_deref(), &facts)
}

#[tauri::command(async)]
fn local_ai_available() -> bool {
    brain::local_available()
}

// ---- Morning update ----

/// Digest settings live in the app's config folder as settings.json.
struct DigestSettings(Mutex<digest::Settings>);

fn settings_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

fn load_settings(app: &tauri::AppHandle) -> digest::Settings {
    settings_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(app: &tauri::AppHandle, s: &digest::Settings) -> Result<(), String> {
    let p = settings_path(app).ok_or("No config folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, serde_json::to_string_pretty(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn build_digest(name: Option<&str>) -> Result<digest::Digest, String> {
    let status = system::status()?;
    let (_, temp_bytes) = problems::old_temp_files(&std::env::temp_dir(), 7 * DAY);
    let found = problems::find(&status, temp_bytes);
    let waiting = downloads_dir().ok().and_then(|d| organizer::scan(&d).ok()).map_or(0, |v| v.len());
    Ok(digest::compose(name, &status, &found, waiting))
}

fn notify(app: &tauri::AppHandle, d: &digest::Digest) -> Result<(), String> {
    app.notification().builder().title(&d.title).body(&d.body).show().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_digest_settings(state: tauri::State<DigestSettings>) -> Result<digest::Settings, String> {
    Ok(state.0.lock().map_err(|e| e.to_string())?.clone())
}

#[tauri::command]
fn set_digest_settings(
    app: tauri::AppHandle,
    state: tauri::State<DigestSettings>,
    enabled: bool,
    time: String,
    name: Option<String>,
) -> Result<digest::Settings, String> {
    if digest::parse_time(&time).is_none() {
        return Err("Use a time like 08:00".into());
    }
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    s.enabled = enabled;
    s.time = time;
    s.name = name;
    save_settings(&app, &s)?;
    Ok(s.clone())
}

/// Sends the morning update right now, so the user can see what it looks like.
#[tauri::command(async)]
fn send_digest_now(app: tauri::AppHandle) -> Result<digest::Digest, String> {
    let name = app.state::<DigestSettings>().0.lock().map_err(|e| e.to_string())?.name.clone();
    let d = build_digest(name.as_deref())?;
    notify(&app, &d)?;
    Ok(d)
}

/// Checks once a minute whether the morning update is due. After a failure
/// (no notification permission, a scan error) it waits before trying again,
/// instead of rebuilding the update every minute.
fn start_digest_timer(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut last_failure: Option<digest::Failure> = None;
        loop {
            let now = chrono::Local::now();
            let today = now.format("%Y-%m-%d").to_string();
            let minutes = now.format("%H").to_string().parse::<u32>().unwrap_or(0) * 60
                + now.format("%M").to_string().parse::<u32>().unwrap_or(0);
            let due = app
                .state::<DigestSettings>()
                .0
                .lock()
                .map(|s| digest::due(&s, &today, minutes).then(|| s.name.clone()))
                .ok()
                .flatten()
                .filter(|_| digest::may_retry(last_failure.as_ref(), &today, minutes));
            if let Some(name) = due {
                match build_digest(name.as_deref()).and_then(|d| notify(&app, &d)) {
                    Ok(()) => {
                        last_failure = None;
                        if let Ok(mut s) = app.state::<DigestSettings>().0.lock() {
                            s.last_sent = Some(today);
                            let _ = save_settings(&app, &s);
                        }
                    }
                    Err(_) => last_failure = Some((today, minutes)),
                }
            }
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(UndoLog::default())
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(DigestSettings(Mutex::new(load_settings(&handle))));
            start_digest_timer(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system_status,
            scan_downloads,
            apply_suggestion,
            undo_last,
            storage_report,
            trash_files,
            find_problems,
            apply_fix,
            scan_for_viruses,
            get_digest_settings,
            set_digest_settings,
            send_digest_now,
            ask_pip,
            local_ai_available
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
