use tidyelp_core::organizer::{self, MoveRecord, Suggestion};
use tidyelp_core::system;
use std::path::PathBuf;
use std::sync::Mutex;

/// Moves made this session, newest last, so any can be undone.
#[derive(Default)]
struct UndoLog(Mutex<Vec<MoveRecord>>);

fn downloads_dir() -> Result<PathBuf, String> {
    dirs::download_dir().ok_or_else(|| "Could not find your Downloads folder".to_string())
}

fn documents_dir() -> Result<PathBuf, String> {
    dirs::document_dir().ok_or_else(|| "Could not find your Documents folder".to_string())
}

#[tauri::command]
fn system_status() -> Result<system::Status, String> {
    system::status()
}

/// Looks at Downloads and returns a suggestion per file. Moves nothing.
#[tauri::command]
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(UndoLog::default())
        .invoke_handler(tauri::generate_handler![system_status, scan_downloads, apply_suggestion, undo_last])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
