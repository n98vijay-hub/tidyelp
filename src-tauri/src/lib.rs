use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tidyelp_core::organizer::{self, MoveRecord, Suggestion};
use tidyelp_core::{antivirus, problems, storage, system};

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

/// Sends files the user picked to the Trash. Returns bytes freed.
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

/// Applies a fix after the user said yes. Returns bytes freed, where that applies.
#[tauri::command(async)]
fn apply_fix(fix: problems::Fix) -> Result<u64, String> {
    match fix {
        problems::Fix::ClearOldTemp => {
            let temp = std::env::temp_dir();
            let (files, _) = problems::old_temp_files(&temp, 7 * DAY);
            // Some temp files are in use; trash what can be moved and skip the rest.
            Ok(files.iter().filter_map(|f| storage::move_to_trash(std::slice::from_ref(f), &[temp.clone()]).ok()).sum())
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(UndoLog::default())
        .invoke_handler(tauri::generate_handler![
            system_status,
            scan_downloads,
            apply_suggestion,
            undo_last,
            storage_report,
            trash_files,
            find_problems,
            apply_fix,
            scan_for_viruses
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
