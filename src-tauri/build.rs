// Every app command gets an allow-<command> permission. Windows can call only
// the commands their capability lists (capabilities/*.json), so the desktop
// Pip window can't reach file commands.
const COMMANDS: &[&str] = &[
    "system_status",
    "scan_downloads",
    "file_item",
    "scan_download",
    "make_plan",
    "run_plan",
    "cancel_plan",
    "undo_plan",
    "pip_context",
    "list_rules",
    "save_rule",
    "delete_rule",
    "decline_rule",
    "disk_history",
    "care_report",
    "open_startup_settings",
    "set_background_settings",
    "get_autostart",
    "set_autostart",
    "history",
    "undo_entry",
    "undo_last",
    "storage_report",
    "trash_items",
    "find_problems",
    "apply_fix",
    "scan_for_viruses",
    "get_memory",
    "set_name",
    "add_fact",
    "update_fact",
    "delete_fact",
    "reset_memory",
    "import_old_memory",
    "get_digest_settings",
    "set_digest_settings",
    "send_digest_now",
    "ask_pip",
    "local_ai_available",
    "get_pip_window",
    "set_pip_window",
    "pip_open_main",
    "pip_hide_for_hour",
    "show_pip_now",
];

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)))
        .expect("failed to run tauri-build");
}
