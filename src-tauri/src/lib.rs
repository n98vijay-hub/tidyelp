use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;
use tidyelp_core::actions::{self, FilingRoots};
use tidyelp_core::db::{Db, DiskDay, Entry, Fact};
use tidyelp_core::rules::{self, Match, Rule};
use tidyelp_core::planner::{self, Plan, PlanInput};
use tidyelp_core::care::{self, CrashCount, Forecast, Growing, StartupItem};
use tidyelp_core::tasks::{ApprovalId, EventSink, Source, StepOutcome, StepRef, TaskHub, TaskId, TaskKind, TaskMessage};
use tidyelp_core::activity::{self, Activity, Actor, Kind as ActKind};
use tidyelp_core::{jobs, policy, tidy, trust};
use tidyelp_core::{antivirus, autopilot, brain, cloud, context, digest, organizer, problems, storage, system, watch};

mod idle;
mod pipwin;
mod power;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

// ---- Pip's task events ----

/// Sends task events to the window as `pip://task`. Pip's body reacts only to these.
struct WindowSink(tauri::AppHandle);

impl EventSink for WindowSink {
    fn send(&self, message: &TaskMessage) {
        let _ = self.0.emit("pip://task", message);
    }
}

/// Task states and approvals, plus which task made each journal batch (for undo).
struct Tasks {
    hub: TaskHub<WindowSink>,
    by_batch: std::collections::HashMap<i64, TaskId>,
}

struct TaskState(Mutex<Tasks>);

fn tasks<'a>(state: &'a tauri::State<'_, TaskState>) -> Result<MutexGuard<'a, Tasks>, String> {
    state.0.lock().map_err(|_| "Pip's task list is busy after an error. Restart Tidyelp.".to_string())
}

fn file_name_of(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Folder a filed file landed in, as the user would name it.
fn folder_of(p: &std::path::Path) -> String {
    p.parent().map(file_name_of).unwrap_or_default()
}

/// Writes to the activity log. The log never stops real work.
fn log(store: &tidyelp_core::db::Db, a: Activity) {
    let _ = activity::record(store, a);
}

/// The journal batch an entry belongs to, so the log can offer its undo.
fn batch_of(store: &tidyelp_core::db::Db, entry_id: i64) -> Option<i64> {
    store.entry(entry_id).ok().flatten().map(|e| e.batch)
}

/// "Documents/Taxes" or "your private folder", never a private file's name.
fn filed_words(done: &actions::Done, name: &str) -> String {
    let private = filing_roots().ok().and_then(|r| r.private).zip(done.to.as_ref()).is_some_and(|(p, to)| to.starts_with(p));
    let folder = done.to.as_deref().map(folder_of).unwrap_or_default();
    if private {
        "Filed a private document into your private folder".into()
    } else {
        format!("Filed {name} into {folder}")
    }
}

/// The folder a filed file landed in, relative to Documents ("Finance/Taxes").
fn documents_folder(done: &actions::Done) -> Option<String> {
    let docs = filing_roots().ok()?.documents;
    let rel = done.to.as_ref()?.parent()?.strip_prefix(&docs).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

/// After the user undid moves: any made by Autopilot send their rule back to asking.
fn demote_undone(store: &tidyelp_core::db::Db, entries: &[Entry]) {
    let now = tidyelp_core::db::now();
    for e in entries.iter().filter(|e| e.source.as_deref() == Some(autopilot::SOURCE)) {
        if e.op == "trash" {
            // An installer Pip trashed on its own: that job goes back to asking.
            if tidy::installers_auto(store) {
                let _ = tidy::set_installers_auto(store, false, now);
            }
        } else {
            let _ = trust::demote(store, &file_name_of(&e.src), now);
        }
    }
}

/// What the computer is doing now, for policy::good_time.
fn conditions() -> policy::Conditions {
    let p = power::status();
    policy::Conditions {
        idle_secs: idle::idle_secs(),
        on_battery: p.on_battery,
        battery_percent: p.percent,
        fullscreen: pipwin::fullscreen_now(),
    }
}

/// A sentence about free space, if it's under Pip's target or filling fast.
fn space_note(store: &tidyelp_core::db::Db, tidy_bytes: u64) -> Option<String> {
    let status = system::status().ok()?;
    let disk = status.disks.iter().max_by(|a, b| a.total_gb.total_cmp(&b.total_gb))?;
    let days_left = store.disk_history(30).ok().and_then(|d| care::forecast(&d)).map(|f| f.days_left);
    tidy::space_note(disk.total_gb, disk.free_gb, tidy_bytes, days_left)
}

fn size_words(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

/// Opens a task for work the user just approved with a click in the window,
/// and returns it ready for progress. The click is the approval; the hub
/// still binds it to exactly these steps.
fn approved_task(t: &mut Tasks, kind: TaskKind, summary: &str, steps: Vec<StepRef>) -> Result<TaskId, String> {
    approved_task_from(t, kind, Source::User, summary, steps)
}

/// Same, for work approved ahead of time: a rule the user set to automatic.
fn approved_task_from(t: &mut Tasks, kind: TaskKind, source: Source, summary: &str, steps: Vec<StepRef>) -> Result<TaskId, String> {
    let task = t.hub.discover(kind, source);
    t.hub.understood(task, summary)?;
    t.hub.planned(task, steps.clone())?;
    let ids: Vec<i64> = steps.iter().map(|s| s.item).collect();
    let approval = t.hub.request_approval(task, steps)?;
    t.hub.grant(approval, &ids)?;
    t.hub.started(task)?;
    Ok(task)
}

/// The local database. Every command that reads or changes it locks it briefly.
struct Store(Mutex<Db>);

fn db<'a>(state: &'a tauri::State<'_, Store>) -> Result<MutexGuard<'a, Db>, String> {
    state.0.lock().map_err(|_| "Pip's database is busy after an error. Restart Tidyelp.".to_string())
}

fn downloads_dir() -> Result<PathBuf, String> {
    dirs::download_dir().ok_or_else(|| "Could not find your Downloads folder".to_string())
}

fn documents_dir() -> Result<PathBuf, String> {
    dirs::document_dir().ok_or_else(|| "Could not find your Documents folder".to_string())
}

/// Where filed items may go. Private files go to "Tidyelp Private" in the home
/// folder when Documents syncs to a cloud service and the home folder doesn't.
fn filing_roots() -> Result<FilingRoots, String> {
    let home = dirs::home_dir();
    let documents = documents_dir()?;
    let documents_syncs_to = cloud::provider(&documents, home.as_deref());
    let private = home
        .as_ref()
        .map(|h| h.join("Tidyelp Private"))
        .filter(|p| cloud::provider(p, home.as_deref()).is_none());
    Ok(FilingRoots { documents, documents_syncs_to, private })
}

/// The folders Pip looks after for storage cleanup.
fn user_folders() -> Vec<PathBuf> {
    [dirs::download_dir(), dirs::document_dir(), dirs::desktop_dir(), dirs::picture_dir(), dirs::video_dir(), dirs::audio_dir()]
        .into_iter()
        .flatten()
        .collect()
}

/// Folders files may be moved between or restored into.
fn undo_roots() -> Vec<PathBuf> {
    let mut roots = user_folders();
    if let Ok(f) = filing_roots() {
        roots.extend(f.private);
    }
    roots
}

#[tauri::command(async)]
fn system_status() -> Result<system::Status, String> {
    system::status()
}

// ---- Tidy my downloads ----

/// Looks at Downloads and returns a suggestion per file, each with an ID. Moves nothing.
#[tauri::command(async)]
fn scan_downloads(state: tauri::State<Store>) -> Result<Vec<actions::OrganizeItem>, String> {
    let rules = db(&state)?.rules().map_err(|e| e.to_string())?;
    // Reading documents can take a moment, so the database isn't locked meanwhile.
    let found = organizer::scan(&downloads_dir()?, &rules).map_err(|e| e.to_string())?;
    actions::register_organize(&*db(&state)?, &found, &filing_roots()?)
}

/// Files one item the user approved, by the ID the scan gave it. `folder`
/// is a folder inside Documents the user picked instead of Pip's suggestion.
#[tauri::command(async)]
fn file_item(
    id: i64,
    folder: Option<String>,
    state: tauri::State<Store>,
    task_state: tauri::State<TaskState>,
) -> Result<actions::Done, String> {
    let store = db(&state)?;
    let name = actions::organize_path(&store, id).map(|p| file_name_of(&p)).unwrap_or_default();
    let mut t = tasks(&task_state)?;
    let task = approved_task(&mut t, TaskKind::FileDownloads, "File one download", vec![StepRef { item: id, name: name.clone() }]).ok();
    let result = actions::file_item(&store, id, folder.as_deref(), &downloads_dir()?, &filing_roots()?);
    if let Ok(done) = &result {
        log(&store, Activity::new(ActKind::Did, Actor::You, "file", filed_words(done, &name)).files(1, done.bytes).batch(batch_of(&store, done.entry_id)));
        if let Some(folder) = documents_folder(done) {
            let _ = trust::note_manual_filing(&store, &name, &folder);
        }
    }
    if let Some(task) = task {
        let outcome = match &result {
            Ok(done) => StepOutcome::Moved {
                item: id,
                journal_entry: done.entry_id,
                to_folder: done.to.as_deref().map(folder_of).unwrap_or_default(),
                new_folder: done.new_folder,
            },
            Err(why) => StepOutcome::Failed { item: id, reason: why.clone() },
        };
        let _ = t.hub.progress(task, outcome);
        let _ = t.hub.finish(task, None);
    }
    result
}

/// Moves one download the user picked (an installer they're done with) to the
/// Trash, by scan ID. Journaled, so it shows in "What Pip did".
#[tauri::command(async)]
fn trash_download(id: i64, state: tauri::State<Store>) -> Result<actions::Done, String> {
    let store = db(&state)?;
    let name = actions::organize_path(&store, id).map(|p| file_name_of(&p)).unwrap_or_default();
    let done = actions::trash_download(&store, id, &downloads_dir()?)?;
    let words = format!("Moved {name} to the Trash, as you asked");
    log(&store, Activity::new(ActKind::Did, Actor::You, "trash-download", words).files(1, done.bytes).batch(batch_of(&store, done.entry_id)));
    Ok(done)
}

/// Checks one download with the computer's antivirus, by scan ID.
#[tauri::command(async)]
fn scan_download(id: i64, state: tauri::State<Store>) -> Result<antivirus::ScanResult, String> {
    let path = actions::organize_path(&*db(&state)?, id)?;
    if path.parent() != Some(downloads_dir()?.as_path()) {
        return Err("Pip only checks files in your Downloads folder".into());
    }
    Ok(antivirus::scan(&[path]))
}

// ---- Action Planner ----

/// The plan the user is looking at, and the approval Pip asked for. Only its
/// steps can be run, by item ID.
struct PendingPlan {
    plan: Plan,
    task: Option<TaskId>,
    approval: Option<ApprovalId>,
}

struct PlanState(Mutex<Option<PendingPlan>>);

#[derive(Serialize)]
struct PlanView {
    plan: Plan,
    /// The fresh Downloads list the plan was made from (its IDs replace older ones).
    items: Vec<actions::OrganizeItem>,
    /// Why the plan came from Pip's suggestions when the AI was asked for, if it did.
    note: Option<String>,
}

/// Plan inputs: everything in the list except private files, which keep Pip's private folder.
fn plan_inputs(items: &[actions::OrganizeItem]) -> Vec<PlanInput> {
    items
        .iter()
        .filter(|i| !i.sensitive)
        .map(|i| PlanInput {
            id: i.id,
            file_name: i.file_name.clone(),
            kind: rules::ext_of(&i.file_name),
            category: i.category.clone(),
            suggested: i.destination.split_once('/').map(|(_, f)| f.to_string()).unwrap_or_default(),
        })
        .collect()
}

/// Scans Downloads and proposes a plan. With `use_ai`, asks the local model
/// with the user's goal; otherwise, or if it doesn't answer, uses Pip's suggestions.
/// Nothing is moved here.
#[tauri::command(async)]
fn make_plan(
    goal: Option<String>,
    use_ai: bool,
    state: tauri::State<Store>,
    plans: tauri::State<PlanState>,
    task_state: tauri::State<TaskState>,
) -> Result<PlanView, String> {
    // A new plan replaces the one on screen: its approval can't be used any more.
    let old = plans.0.lock().map_err(|e| e.to_string())?.take();
    let mut t = tasks(&task_state)?;
    if let Some(task) = old.and_then(|p| p.task) {
        let _ = t.hub.cancel(task);
    }
    let task = t.hub.discover(TaskKind::RunPlan, Source::User);
    drop(t);
    let rules = db(&state)?.rules().map_err(|e| e.to_string())?;
    let found = organizer::scan(&downloads_dir()?, &rules).map_err(|e| e.to_string())?;
    let items = actions::register_organize(&*db(&state)?, &found, &filing_roots()?)?;
    let inputs = plan_inputs(&items);
    let goal = goal.unwrap_or_default();
    let (plan, note) = if !use_ai || inputs.is_empty() {
        (planner::from_rules(&inputs), None)
    } else if !brain::local_available() {
        (planner::from_rules(&inputs), Some("Pip's AI isn't running on this computer, so this plan uses Pip's suggestions.".into()))
    } else {
        match planner::ask_local(brain::DEFAULT_MODEL, &goal, &inputs) {
            Some(p) => (p, None),
            None => (planner::from_rules(&inputs), Some("Pip's AI didn't give a usable plan, so this one uses Pip's suggestions.".into())),
        }
    };
    let steps: Vec<StepRef> = plan.steps.iter().map(|s| StepRef { item: s.item_id, name: s.file_name.clone() }).collect();
    let mut t = tasks(&task_state)?;
    let _ = t.hub.understood(task, &plan.summary);
    let _ = t.hub.planned(task, steps.clone());
    let approval = if steps.is_empty() {
        let _ = t.hub.cancel(task);
        None
    } else {
        t.hub.request_approval(task, steps).ok()
    };
    drop(t);
    *plans.0.lock().map_err(|e| e.to_string())? = Some(PendingPlan { plan: plan.clone(), task: Some(task), approval });
    Ok(PlanView { plan, items, note })
}

#[derive(Serialize)]
struct PlanRun {
    /// Journal batch, to undo the whole plan.
    batch: i64,
    filed: usize,
    failed: Vec<(String, String)>,
}

/// Runs the steps the user kept, by item ID, from the plan they previewed.
/// Each step is checked and journaled like a single filing.
#[tauri::command(async)]
fn run_plan(
    item_ids: Vec<i64>,
    state: tauri::State<Store>,
    plans: tauri::State<PlanState>,
    task_state: tauri::State<TaskState>,
) -> Result<PlanRun, String> {
    let pending = plans.0.lock().map_err(|e| e.to_string())?.take().ok_or("That plan is gone. Make a new one.")?;
    let chosen: std::collections::HashSet<i64> = item_ids.iter().copied().collect();
    // Lock order everywhere: database first, then tasks.
    let store = db(&state)?;
    let mut t = tasks(&task_state)?;
    // The approval must cover every step asked for; anything else is refused before a file moves.
    let task = match (pending.task, pending.approval) {
        (Some(task), Some(approval)) => {
            t.hub.grant(approval, &item_ids)?;
            let _ = t.hub.started(task);
            Some(task)
        }
        _ => None,
    };
    let (downloads, roots) = (downloads_dir()?, filing_roots()?);
    let batch = store.new_batch().map_err(|e| e.to_string())?;
    let mut out = PlanRun { batch, filed: 0, failed: Vec::new() };
    for step in pending.plan.steps.iter().filter(|s| chosen.contains(&s.item_id)) {
        let outcome = match actions::file_item_in(&store, step.item_id, Some(&step.folder), Some(batch), false, &downloads, &roots) {
            Ok(done) => {
                out.filed += 1;
                if let Some(folder) = documents_folder(&done) {
                    let _ = trust::note_manual_filing(&store, &step.file_name, &folder);
                }
                StepOutcome::Moved {
                    item: step.item_id,
                    journal_entry: done.entry_id,
                    to_folder: done.to.as_deref().map(folder_of).unwrap_or_default(),
                    new_folder: done.new_folder,
                }
            }
            Err(why) => {
                out.failed.push((step.file_name.clone(), why.clone()));
                StepOutcome::Failed { item: step.item_id, reason: why }
            }
        };
        if let Some(task) = task {
            let _ = t.hub.progress(task, outcome);
        }
    }
    if let Some(task) = task {
        let _ = t.hub.finish(task, Some(batch));
        t.by_batch.insert(batch, task);
    }
    if out.filed > 0 || !out.failed.is_empty() {
        let mut words = format!("You approved a plan: Pip filed {} file{}", out.filed, if out.filed == 1 { "" } else { "s" });
        if !out.failed.is_empty() {
            words.push_str(&format!(", {} couldn't be moved", out.failed.len()));
        }
        log(&store, Activity::new(ActKind::Did, Actor::You, "plan", words).files(out.filed, 0).batch(Some(batch)));
    }
    Ok(out)
}

/// Closes the plan on screen without running it. Its approval can't be used after.
#[tauri::command(async)]
fn cancel_plan(plans: tauri::State<PlanState>, task_state: tauri::State<TaskState>) -> Result<(), String> {
    let pending = plans.0.lock().map_err(|e| e.to_string())?.take();
    if let Some(task) = pending.and_then(|p| p.task) {
        let _ = tasks(&task_state)?.hub.cancel(task);
    }
    Ok(())
}

/// Puts back everything a plan moved.
#[tauri::command(async)]
fn undo_plan(batch: i64, state: tauri::State<Store>, task_state: tauri::State<TaskState>) -> Result<actions::BatchUndone, String> {
    let store = db(&state)?;
    let mut t = tasks(&task_state)?;
    let task = t.by_batch.remove(&batch).filter(|task| t.hub.undo_started(*task, batch).is_ok());
    let entries = store.batch_entries(batch).unwrap_or_default();
    let result = actions::undo_batch(&store, batch, &undo_roots());
    if result.is_ok() {
        demote_undone(&store, &entries);
    }
    if let Ok(r) = &result {
        log(&store, Activity::new(ActKind::Undone, Actor::You, "undo", format!("You put back {} file{}", r.undone, if r.undone == 1 { "" } else { "s" })).files(r.undone, 0));
    }
    if let Some(task) = task {
        match &result {
            Ok(r) => {
                let _ = t.hub.undo_succeeded(task, r.undone as u32, r.failed.len() as u32);
            }
            Err(why) => {
                let _ = t.hub.fail(task, why);
            }
        }
    }
    result
}

// ---- What Pip can say about this computer ----

#[tauri::command(async)]
fn pip_context(state: tauri::State<Store>) -> Result<context::Context, String> {
    let now = std::time::SystemTime::now();
    let files: Vec<context::DownloadFile> = downloads_dir()
        .ok()
        .and_then(|d| watch::list(&d).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(path, seen)| {
            let modified = std::time::UNIX_EPOCH + Duration::from_nanos(seen.mtime_ns.max(0) as u64);
            context::DownloadFile {
                size: seen.size,
                age_secs: now.duration_since(modified).map(|d| d.as_secs()).unwrap_or(0),
                ext: rules::ext_of(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            }
        })
        .collect();
    let store = db(&state)?;
    let days = store.disk_history(14).map_err(|e| e.to_string())?;
    let mut c = context::build(&files, &days);
    if let Some(line) = activity::summary_since(&store, tidyelp_core::db::now() - 24 * 3600) {
        c.lines.insert(0, line);
    }
    Ok(c)
}

// ---- Filing rules ----

fn parse_rule(kind: &str, value: &str, folder: &str) -> Result<(Match, String, String), String> {
    let kind = Match::parse(kind).ok_or("Unknown kind of rule")?;
    let value = rules::clean_value(kind, value).ok_or(match kind {
        Match::Extension => "Use a file type like pdf or stl",
        Match::NameContains => "Use 2 to 40 letters from the file name",
    })?;
    let folder = rules::clean_folder(folder).ok_or("Use a folder inside Documents, like Hobbies/3D prints")?;
    Ok((kind, value, folder))
}

#[tauri::command(async)]
fn list_rules(state: tauri::State<Store>) -> Result<Vec<Rule>, String> {
    db(&state)?.rules().map_err(|e| e.to_string())
}

/// Adds a rule, or changes the folder of an existing rule for the same thing.
#[tauri::command(async)]
fn save_rule(kind: String, value: String, folder: String, state: tauri::State<Store>) -> Result<Vec<Rule>, String> {
    let (kind, value, folder) = parse_rule(&kind, &value, &folder)?;
    let store = db(&state)?;
    store.save_rule(kind, &value, &folder).map_err(|e| e.to_string())?;
    store.rules().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn delete_rule(id: i64, state: tauri::State<Store>) -> Result<Vec<Rule>, String> {
    let store = db(&state)?;
    store.delete_rule(id).map_err(|e| e.to_string())?;
    store.rules().map_err(|e| e.to_string())
}

/// Lets a rule file matching downloads on its own, or stops it. Only the
/// user's click in the main window calls this.
#[tauri::command(async)]
/// Files already waiting are checked again when due, so turning it off stops them too.
fn set_rule_auto(id: i64, auto: bool, state: tauri::State<Store>) -> Result<Vec<Rule>, String> {
    let store = db(&state)?;
    if !store.set_rule_auto(id, auto).map_err(|e| e.to_string())? {
        return Err("That rule doesn't exist any more".into());
    }
    let rules = store.rules().map_err(|e| e.to_string())?;
    if let Some(r) = rules.iter().find(|r| r.id == id) {
        let words = if auto {
            format!("You let Pip file {} files into Documents/{} on its own", r.value, r.folder)
        } else {
            format!("Pip will ask again before filing {} files", r.value)
        };
        log(&store, Activity::new(ActKind::Did, Actor::You, "permission", words));
    }
    Ok(rules)
}

#[derive(Serialize)]
struct AutopilotStatus {
    paused: bool,
    left_today: usize,
    daily_limit: usize,
    /// Files Pip will file soon, with seconds left.
    waiting: Vec<(String, i64)>,
    /// Autopilot needs the Downloads watcher.
    watching: bool,
}

#[tauri::command(async)]
fn autopilot_status(
    state: tauri::State<Store>,
    ap: tauri::State<AutopilotState>,
    digest_state: tauri::State<DigestSettings>,
) -> Result<AutopilotStatus, String> {
    let store = db(&state)?;
    let now = tidyelp_core::db::now();
    let waiting = ap
        .0
        .lock()
        .map(|q| q.waiting().into_iter().map(|(p, t)| (file_name_of(&p), (t - now).max(0))).collect())
        .unwrap_or_default();
    let watching = digest_state.0.lock().map(|s| s.watch_downloads).unwrap_or(false);
    Ok(AutopilotStatus {
        paused: autopilot::paused(&store, now),
        left_today: autopilot::left_today(&store, now),
        daily_limit: autopilot::DAILY_LIMIT,
        waiting,
        watching,
    })
}

#[tauri::command(async)]
fn set_autopilot_paused(paused: bool, state: tauri::State<Store>, ap: tauri::State<AutopilotState>) -> Result<(), String> {
    let store = db(&state)?;
    store.set_pref(autopilot::PAUSED_PREF, paused.then_some("1")).map_err(|e| e.to_string())?;
    log(&store, Activity::new(ActKind::Did, Actor::You, "pause", if paused { "You paused Autopilot" } else { "You turned Autopilot back on" }));
    drop(store);
    if paused && let Ok(mut q) = ap.0.lock() {
        q.clear();
    }
    Ok(())
}

/// The user said no to a rule Pip offered; Pip won't offer it again.
#[tauri::command(async)]
fn decline_rule(kind: String, value: String, folder: String, state: tauri::State<Store>) -> Result<(), String> {
    let (kind, value, folder) = parse_rule(&kind, &value, &folder)?;
    let store = db(&state)?;
    store.decline_rule(kind, &value, &folder).map_err(|e| e.to_string())?;
    log(&store, Activity::new(ActKind::Declined, Actor::You, "rule", format!("You said no to a rule for {value} files, so Pip won't offer it again")));
    Ok(())
}

// ---- Storage history ----

#[tauri::command(async)]
fn disk_history(state: tauri::State<Store>) -> Result<Vec<DiskDay>, String> {
    db(&state)?.disk_history(90).map_err(|e| e.to_string())
}

/// Saves today's free space per disk. Called at start and by the daily timer.
fn record_disks(app: &tauri::AppHandle) {
    let Ok(status) = system::status() else { return };
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let disks: Vec<(String, f64, f64)> = status.disks.iter().map(|d| (d.mount.clone(), d.total_gb, d.free_gb)).collect();
    if let Ok(store) = app.state::<Store>().0.lock() {
        let _ = store.record_disks(&today, &disks);
    }
}

// ---- History and undo ----

#[derive(Serialize)]
struct Autonomy {
    level: policy::Level,
    pause: policy::Pause,
    left_today: usize,
    daily_limit: usize,
    /// Every job Pip knows, with the most it may ever do alone.
    jobs: Vec<JobView>,
}

#[derive(Serialize)]
struct JobView {
    job: jobs::Job,
    describe: &'static str,
    ceiling: jobs::Tier,
}

#[tauri::command(async)]
fn get_autonomy(state: tauri::State<Store>) -> Result<Autonomy, String> {
    let store = db(&state)?;
    let now = tidyelp_core::db::now();
    Ok(Autonomy {
        level: policy::level(&store),
        pause: policy::pause(&store, now),
        left_today: autopilot::left_today(&store, now),
        daily_limit: policy::DAILY_LIMIT,
        jobs: jobs::ALL.into_iter().map(|job| JobView { job, describe: job.describe(), ceiling: job.ceiling() }).collect(),
    })
}

/// Changes the autonomy level. Only the user's click in the main window calls this.
#[tauri::command(async)]
fn set_autonomy_level(level: policy::Level, state: tauri::State<Store>) -> Result<(), String> {
    let store = db(&state)?;
    policy::set_level(&store, level)?;
    let words = match level {
        policy::Level::HandsOn => "You chose Hands-on: Pip asks before everything",
        policy::Level::Helper => "You chose Helper: Pip does only the jobs you switched on",
        policy::Level::Autopilot => "You chose Autopilot: Pip does the jobs you switched on and offers to take on more sooner",
    };
    log(&store, Activity::new(ActKind::Did, Actor::You, "level", words));
    Ok(())
}

/// Pauses everything Pip does on its own. `minutes` 0 = until turned back on;
/// `resume` true = run again now.
#[tauri::command(async)]
fn pause_pip(minutes: i64, resume: bool, state: tauri::State<Store>, ap: tauri::State<AutopilotState>) -> Result<policy::Pause, String> {
    let store = db(&state)?;
    let now = tidyelp_core::db::now();
    let p = if resume {
        policy::Pause::Running
    } else if minutes > 0 {
        policy::Pause::Until { at: now + minutes.min(7 * 24 * 60) * 60 }
    } else {
        policy::Pause::UntilResumed
    };
    policy::set_pause(&store, p)?;
    let words = match p {
        policy::Pause::Running => "You let Pip carry on".to_string(),
        policy::Pause::UntilResumed => "You paused Pip until you turn it back on".to_string(),
        policy::Pause::Until { .. } if minutes <= 60 => format!("You paused Pip for {minutes} minutes"),
        policy::Pause::Until { .. } => format!("You paused Pip for {} hours", minutes / 60),
    };
    log(&store, Activity::new(ActKind::Did, Actor::You, "pause", words));
    drop(store);
    if p != policy::Pause::Running && let Ok(mut q) = ap.0.lock() {
        q.clear();
    }
    Ok(p)
}

/// Offers to let a rule try out, or run on its own, earned by the user's own choices.
#[tauri::command(async)]
fn autonomy_offers(state: tauri::State<Store>) -> Result<Vec<trust::Offer>, String> {
    let store = db(&state)?;
    trust::offers(&store, policy::level(&store), tidyelp_core::db::now())
}

/// The user's answer to an offer. Only the user's click in the main window calls this.
#[tauri::command(async)]
fn answer_offer(rule_id: i64, kind: trust::OfferKind, yes: bool, state: tauri::State<Store>) -> Result<Vec<trust::Offer>, String> {
    let store = db(&state)?;
    let now = tidyelp_core::db::now();
    trust::answer(&store, rule_id, kind, yes, now)?;
    trust::offers(&store, policy::level(&store), now)
}

/// The activity log, newest first.
#[tauri::command(async)]
fn activity_log(state: tauri::State<Store>) -> Result<Vec<activity::Shown>, String> {
    activity::recent(&*db(&state)?, 200, tidyelp_core::db::now())
}

/// Puts back everything Pip did on its own since local midnight.
/// `utc_offset_minutes` comes from the interface's clock.
#[tauri::command(async)]
fn undo_pip_today(utc_offset_minutes: i64, state: tauri::State<Store>) -> Result<actions::BatchUndone, String> {
    let store = db(&state)?;
    let since = activity::day_start(tidyelp_core::db::now(), utc_offset_minutes.clamp(-14 * 60, 14 * 60) * 60);
    let mut total = actions::BatchUndone { undone: 0, failed: Vec::new() };
    for batch in activity::pip_batches_since(&store, since)? {
        let entries = store.batch_entries(batch).unwrap_or_default();
        let r = actions::undo_batch(&store, batch, &undo_roots())?;
        demote_undone(&store, &entries);
        total.undone += r.undone;
        total.failed.extend(r.failed);
    }
    if total.undone > 0 {
        let words = format!("You put back everything Pip did on its own today ({} file{})", total.undone, if total.undone == 1 { "" } else { "s" });
        log(&store, Activity::new(ActKind::Undone, Actor::You, "undo", words).files(total.undone, 0));
    }
    Ok(total)
}

#[tauri::command(async)]
fn history(state: tauri::State<Store>) -> Result<Vec<Entry>, String> {
    db(&state)?.history(50).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn undo_entry(id: i64, state: tauri::State<Store>) -> Result<actions::Undone, String> {
    let store = db(&state)?;
    let undone = actions::undo(&store, id, &undo_roots())?;
    log_undo(&store, id);
    Ok(undone)
}

fn log_undo(store: &tidyelp_core::db::Db, entry_id: i64) {
    let entry = store.entry(entry_id).ok().flatten();
    if let Some(e) = &entry {
        demote_undone(store, std::slice::from_ref(e));
    }
    let name = entry.map(|e| file_name_of(&e.src)).unwrap_or_default();
    log(store, Activity::new(ActKind::Undone, Actor::You, "undo", format!("You put {name} back")).files(1, 0));
}

/// Undoes the most recent file move, even after a restart.
#[tauri::command(async)]
fn undo_last(state: tauri::State<Store>) -> Result<Option<actions::Undone>, String> {
    let store = db(&state)?;
    match store.last_undoable_move().map_err(|e| e.to_string())? {
        Some(e) => {
            let undone = actions::undo(&store, e.id, &undo_roots())?;
            log_undo(&store, e.id);
            Ok(Some(undone))
        }
        None => Ok(None),
    }
}

// ---- Free up space ----

/// Duplicates, installers older than 30 days in Downloads, and files over 1 GB, each with an ID.
#[tauri::command(async)]
fn storage_report(state: tauri::State<Store>) -> Result<actions::SpaceView, String> {
    let downloads = downloads_dir().ok();
    let report = storage::analyze(&user_folders(), downloads.as_deref(), 30 * DAY, 1024 * 1024 * 1024);
    actions::register_storage(&*db(&state)?, &report)
}

/// Sends the items the user ticked to the Trash, by ID. Each is re-checked first.
#[tauri::command(async)]
fn trash_items(ids: Vec<i64>, state: tauri::State<Store>, task_state: tauri::State<TaskState>) -> Result<actions::TrashOutcome, String> {
    let store = db(&state)?;
    let mut t = tasks(&task_state)?;
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    let steps: Vec<StepRef> = unique.iter().map(|&item| StepRef { item, name: String::new() }).collect();
    let task = if steps.is_empty() { None } else { approved_task(&mut t, TaskKind::FreeSpace, "Move what you picked to the Trash", steps).ok() };
    let result = actions::trash_items_reporting(&store, &ids, &user_folders(), &mut |step| {
        let Some(task) = task else { return };
        let outcome = match step {
            actions::TrashStep::Trashed { item, journal_entry } => StepOutcome::Trashed { item, journal_entry },
            actions::TrashStep::Skipped { item, reason } => StepOutcome::Skipped { item, reason },
        };
        let _ = t.hub.progress(task, outcome);
    });
    if let Ok(out) = &result
        && out.moved > 0
    {
        let words = format!("You approved: {} file{} ({}) moved to the Trash", out.moved, if out.moved == 1 { "" } else { "s" }, size_words(out.moved_bytes));
        log(&store, Activity::new(ActKind::Did, Actor::You, "free-space", words).files(out.moved, out.moved_bytes).batch(Some(out.batch)));
    }
    if let Some(task) = task {
        match &result {
            Ok(out) => {
                let _ = t.hub.finish(task, Some(out.batch));
                t.by_batch.insert(out.batch, task);
            }
            Err(why) => {
                let _ = t.hub.fail(task, why);
            }
        }
    }
    result
}

// ---- Fix problems ----

#[tauri::command(async)]
fn find_problems() -> Result<Vec<problems::Problem>, String> {
    let status = system::status()?;
    let (_, temp_bytes) = problems::old_temp_files(&std::env::temp_dir(), 7 * DAY);
    Ok(problems::find(&status, temp_bytes))
}

/// Applies a fix after the user said yes. Returns bytes moved to the Trash, where that applies.
#[tauri::command(async)]
fn apply_fix(fix: problems::Fix, state: tauri::State<Store>) -> Result<u64, String> {
    match fix {
        problems::Fix::ClearOldTemp => {
            let temp = std::env::temp_dir();
            let (files, _) = problems::old_temp_files(&temp, 7 * DAY);
            // Some temp files are in use; trash what can be moved and skip the rest.
            let store = db(&state)?;
            let out = actions::trash_paths(&store, &files, std::slice::from_ref(&temp))?;
            if out.moved > 0 {
                let words = format!("You approved: {} old temporary files ({}) moved to the Trash", out.moved, size_words(out.moved_bytes));
                log(&store, Activity::new(ActKind::Did, Actor::You, "clear-temp", words).files(out.moved, out.moved_bytes).batch(Some(out.batch)));
            }
            Ok(out.moved_bytes)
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

// ---- Pip's memory (what Pip knows about the user) ----

#[derive(Serialize)]
struct Memory {
    name: Option<String>,
    facts: Vec<Fact>,
    /// Where this is stored, so the user can see it.
    stored_in: Option<PathBuf>,
}

fn memory(store: &Db, app: &tauri::AppHandle) -> Result<Memory, String> {
    Ok(Memory {
        name: store.pref("name").map_err(|e| e.to_string())?,
        facts: store.facts().map_err(|e| e.to_string())?,
        stored_in: db_path(app),
    })
}

#[tauri::command(async)]
fn get_memory(app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    memory(&*db(&state)?, &app)
}

#[tauri::command(async)]
fn set_name(name: Option<String>, app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    let store = db(&state)?;
    let clean = match name.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(n) => Some(brain::clean_name(n).ok_or("Use letters only for your name")?),
    };
    store.set_pref("name", clean.as_deref()).map_err(|e| e.to_string())?;
    memory(&store, &app)
}

#[tauri::command(async)]
fn add_fact(text: String, app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    let store = db(&state)?;
    let fact = brain::clean_fact(&text).ok_or("Pip doesn't remember private details like numbers, emails or passwords")?;
    store.add_fact(&fact).map_err(|e| e.to_string())?;
    memory(&store, &app)
}

#[tauri::command(async)]
fn update_fact(id: i64, text: String, app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    let store = db(&state)?;
    let fact = brain::clean_fact(&text).ok_or("Pip doesn't remember private details like numbers, emails or passwords")?;
    store.update_fact(id, &fact).map_err(|e| e.to_string())?;
    memory(&store, &app)
}

#[tauri::command(async)]
fn delete_fact(id: i64, app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    let store = db(&state)?;
    store.delete_fact(id).map_err(|e| e.to_string())?;
    memory(&store, &app)
}

#[tauri::command(async)]
fn reset_memory(app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    let store = db(&state)?;
    store.reset_memory().map_err(|e| e.to_string())?;
    memory(&store, &app)
}

/// One-time move of what earlier versions kept in the window's local storage.
/// Ignored once the database has any memory, and every value is re-checked.
#[tauri::command(async)]
fn import_old_memory(name: Option<String>, facts: Vec<String>, app: tauri::AppHandle, state: tauri::State<Store>) -> Result<Memory, String> {
    let store = db(&state)?;
    let empty = store.pref("name").map_err(|e| e.to_string())?.is_none() && store.facts().map_err(|e| e.to_string())?.is_empty();
    if empty {
        if let Some(n) = name.as_deref().and_then(brain::clean_name) {
            store.set_pref("name", Some(&n)).map_err(|e| e.to_string())?;
        }
        for f in facts.iter().rev().take(50).filter_map(|f| brain::clean_fact(f)) {
            store.add_fact(&f).map_err(|e| e.to_string())?;
        }
    }
    memory(&store, &app)
}

// ---- Pip's AI brain ----

/// Asks the local AI model with what Pip knows. If the model wants to
/// remember something, Rust checks and stores it. None means "use the
/// built-in rules instead".
#[tauri::command(async)]
fn ask_pip(text: String, state: tauri::State<Store>) -> Result<Option<brain::Intent>, String> {
    let text: String = text.chars().take(500).collect();
    let (name, facts) = {
        let store = db(&state)?;
        let facts: Vec<String> = store.facts().map_err(|e| e.to_string())?.into_iter().map(|f| f.text).collect();
        (store.pref("name").map_err(|e| e.to_string())?, facts)
    };
    let intent = brain::ask_local(brain::DEFAULT_MODEL, &text, name.as_deref(), &facts);
    let store = db(&state)?;
    match &intent {
        Some(brain::Intent::Learn { fact, .. }) => {
            if let Some(f) = brain::clean_fact(fact) {
                store.add_fact(&f).map_err(|e| e.to_string())?;
            }
        }
        Some(brain::Intent::Name { name, .. }) => {
            if let Some(n) = brain::clean_name(name) {
                store.set_pref("name", Some(&n)).map_err(|e| e.to_string())?;
            }
        }
        _ => {}
    }
    Ok(intent)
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

fn db_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("tidyelp.db"))
}

fn load_settings(app: &tauri::AppHandle) -> digest::Settings {
    settings_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Writes to a temporary file first, then swaps it in, so a crash can't
/// leave a half-written settings file.
fn save_settings(app: &tauri::AppHandle, s: &digest::Settings) -> Result<(), String> {
    let p = settings_path(app).ok_or("No config folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn user_name(app: &tauri::AppHandle) -> Option<String> {
    app.state::<Store>().0.lock().ok().and_then(|d| d.pref("name").ok().flatten())
}

fn build_digest(name: Option<&str>) -> Result<digest::Digest, String> {
    let status = system::status()?;
    let (_, temp_bytes) = problems::old_temp_files(&std::env::temp_dir(), 7 * DAY);
    let found = problems::find(&status, temp_bytes);
    let waiting = downloads_dir().ok().and_then(|d| watch::list(&d).ok()).map_or(0, |v| v.len());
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
) -> Result<digest::Settings, String> {
    if digest::parse_time(&time).is_none() {
        return Err("Use a time like 08:00".into());
    }
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    s.enabled = enabled;
    s.time = time;
    save_settings(&app, &s)?;
    Ok(s.clone())
}

/// Watcher and quiet-hours settings.
#[tauri::command]
fn set_background_settings(
    app: tauri::AppHandle,
    state: tauri::State<DigestSettings>,
    watch_downloads: bool,
    quiet_enabled: bool,
    quiet_start: String,
    quiet_end: String,
) -> Result<digest::Settings, String> {
    if digest::parse_time(&quiet_start).is_none() || digest::parse_time(&quiet_end).is_none() {
        return Err("Use times like 22:00".into());
    }
    let mut s = state.0.lock().map_err(|e| e.to_string())?;
    s.watch_downloads = watch_downloads;
    s.quiet_enabled = quiet_enabled;
    s.quiet_start = quiet_start;
    s.quiet_end = quiet_end;
    save_settings(&app, &s)?;
    Ok(s.clone())
}

/// Whether Tidyelp starts when the user logs in, as the system reports it.
#[tauri::command]
fn get_autostart(app: tauri::AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    let l = app.autolaunch();
    if enabled { l.enable() } else { l.disable() }.map_err(|e| e.to_string())?;
    l.is_enabled().map_err(|e| e.to_string())
}

/// Sends the morning update right now, so the user can see what it looks like.
#[tauri::command(async)]
fn send_digest_now(app: tauri::AppHandle) -> Result<digest::Digest, String> {
    let d = build_digest(user_name(&app).as_deref())?;
    notify(&app, &d)?;
    Ok(d)
}

/// Checks once a minute whether the morning update is due. After a failure
/// (no notification permission, a scan error) it waits before trying again,
/// instead of rebuilding the update every minute.
/// Today's tidy, waiting for the user's one tap. Taken (used up) when approved.
struct TidyState(Mutex<Option<tidy::Bundle>>);

/// Scans for today's tidy, lets Pip trash old installers if the user allowed
/// it, and keeps the rest for the user's approval. Never deletes anything.
fn prepare_tidy(app: &tauri::AppHandle) -> Result<Option<tidy::Bundle>, String> {
    let downloads = downloads_dir().ok();
    let report = storage::analyze(&user_folders(), downloads.as_deref(), 30 * DAY, 1024 * 1024 * 1024);
    let (temp, temp_bytes) = problems::old_temp_files(&std::env::temp_dir(), 7 * DAY);
    let now = tidyelp_core::db::now();
    let store = app.state::<Store>();
    let d = store.0.lock().map_err(|e| e.to_string())?;
    let view = actions::register_storage(&d, &report)?;
    let mut bundle = tidy::build(&view, (temp.len(), temp_bytes), now);
    // Anything left over (daily limit) comes back in tomorrow's tidy.
    if let Some(out) = tidy::run_auto_installers(&d, &bundle, &user_folders(), now)?
        && out.moved > 0
    {
        bundle.installer_ids.clear();
        bundle.installer_bytes = 0;
    }
    let bundle = (!bundle.is_empty()).then_some(bundle);
    if let Some(b) = &bundle {
        let mut words = format!("Found {} to tidy ({} in all). Waiting for your OK.", b.words(), tidy::size(b.total_bytes()));
        if let Some(note) = space_note(&d, b.total_bytes()) {
            words.push(' ');
            words.push_str(&note);
        }
        log(&d, Activity::new(ActKind::Asked, Actor::Pip, "daily-tidy", words).at(now));
    }
    drop(d);
    if let Ok(mut t) = app.state::<TidyState>().0.lock() {
        *t = bundle.clone();
    }
    Ok(bundle)
}

#[derive(Serialize)]
struct TidyView {
    bundle: Option<tidy::Bundle>,
    words: Option<String>,
    /// Pip asks whether it may trash old installers on its own.
    installer_offer: Option<String>,
    installers_auto: bool,
    /// Free space under Pip's target, or filling fast.
    space_note: Option<String>,
}

fn tidy_view(app: &tauri::AppHandle) -> Result<TidyView, String> {
    let bundle = app.state::<TidyState>().0.lock().map_err(|e| e.to_string())?.clone();
    let store = app.state::<Store>();
    let d = store.0.lock().map_err(|e| e.to_string())?;
    let bundle_bytes = bundle.as_ref().map_or(0, |b| b.total_bytes());
    Ok(TidyView {
        words: bundle.as_ref().map(|b| format!("{} ({} in all)", b.words(), tidy::size(b.total_bytes()))),
        bundle,
        installer_offer: tidy::installer_offer(&d, policy::level(&d), tidyelp_core::db::now()),
        installers_auto: tidy::installers_auto(&d),
        space_note: space_note(&d, bundle_bytes),
    })
}

#[tauri::command(async)]
fn tidy_today(app: tauri::AppHandle) -> Result<TidyView, String> {
    tidy_view(&app)
}

/// The user asked Pip to look for things to tidy now.
#[tauri::command(async)]
fn check_tidy_now(app: tauri::AppHandle) -> Result<TidyView, String> {
    prepare_tidy(&app)?;
    tidy_view(&app)
}

#[derive(Serialize)]
struct TidyDone {
    moved: usize,
    moved_bytes: u64,
    skipped: usize,
}

/// One tap: moves exactly today's tidy list to the Trash. The list is used up,
/// so the same approval can't run twice.
#[tauri::command(async)]
fn approve_tidy(app: tauri::AppHandle) -> Result<TidyDone, String> {
    let bundle = app.state::<TidyState>().0.lock().map_err(|e| e.to_string())?.take().ok_or("There's nothing waiting to tidy. Ask Pip to check again.")?;
    let store = app.state::<Store>();
    let d = store.0.lock().map_err(|e| e.to_string())?;
    let ids: Vec<i64> = bundle.installer_ids.iter().chain(&bundle.copy_ids).copied().collect();
    let mut done = TidyDone { moved: 0, moved_bytes: 0, skipped: 0 };
    let mut batch = None;
    if !ids.is_empty() {
        let out = actions::trash_items(&d, &ids, &user_folders())?;
        done.moved += out.moved;
        done.moved_bytes += out.moved_bytes;
        done.skipped += out.skipped.len();
        batch = Some(out.batch);
    }
    if bundle.temp_files > 0 {
        let temp = std::env::temp_dir();
        let (files, _) = problems::old_temp_files(&temp, 7 * DAY);
        let out = actions::trash_paths(&d, &files, std::slice::from_ref(&temp))?;
        done.moved += out.moved;
        done.moved_bytes += out.moved_bytes;
    }
    let now = tidyelp_core::db::now();
    tidy::note_approved(&d, !bundle.installer_ids.is_empty(), now)?;
    let words = format!("You approved today's tidy: {} file{} ({}) moved to the Trash", done.moved, if done.moved == 1 { "" } else { "s" }, tidy::size(done.moved_bytes));
    log(&d, Activity::new(ActKind::Did, Actor::You, "daily-tidy", words).files(done.moved, done.moved_bytes).batch(batch).at(now));
    Ok(done)
}

/// Yes or no to letting Pip trash old installers on its own (also "stop doing it").
#[tauri::command(async)]
fn set_installers_auto(yes: bool, app: tauri::AppHandle) -> Result<TidyView, String> {
    {
        let store = app.state::<Store>();
        let d = store.0.lock().map_err(|e| e.to_string())?;
        tidy::set_installers_auto(&d, yes, tidyelp_core::db::now())?;
    }
    tidy_view(&app)
}

fn start_digest_timer(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut last_failure: Option<digest::Failure> = None;
        let mut disks_recorded = String::new();
        loop {
            let now = chrono::Local::now();
            let today = now.format("%Y-%m-%d").to_string();
            if disks_recorded != today {
                record_disks(&app);
                disks_recorded = today.clone();
            }
            let tidied = app.state::<Store>().0.lock().ok().and_then(|d| d.pref("tidy.day").ok().flatten());
            // The scan is heavy: only while the user is away, plugged in or charged, no fullscreen app.
            if tidied.as_deref() != Some(today.as_str()) && policy::good_time(conditions(), true).is_ok() {
                if let Ok(d) = app.state::<Store>().0.lock() {
                    let _ = d.set_pref("tidy.day", Some(&today));
                }
                let _ = prepare_tidy(&app);
            }
            let minutes = now.format("%H").to_string().parse::<u32>().unwrap_or(0) * 60
                + now.format("%M").to_string().parse::<u32>().unwrap_or(0);
            let due = app
                .state::<DigestSettings>()
                .0
                .lock()
                .map(|s| digest::due(&s, &today, minutes))
                .unwrap_or(false)
                && digest::may_retry(last_failure.as_ref(), &today, minutes);
            if due {
                let tidy_words = app.state::<TidyState>().0.lock().ok().and_then(|t| t.as_ref().map(|b| b.words()));
                let diary = app.state::<Store>().0.lock().ok().and_then(|d| activity::summary_since(&d, tidyelp_core::db::now() - 24 * 3600));
                let digest = build_digest(user_name(&app).as_deref()).map(|mut d| {
                    if let Some(s) = diary {
                        d.body.push(' ');
                        d.body.push_str(&s);
                    }
                    if let Some(w) = tidy_words {
                        d.body.push_str(&format!(" Today's tidy is ready: {w}. One tap in Tidyelp to approve."));
                    }
                    d
                });
                match digest.and_then(|d| notify(&app, &d)) {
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

// ---- Watching Downloads ----

/// Unix time until which new-download alerts are paused from the tray.
static PAUSED_UNTIL: AtomicI64 = AtomicI64::new(0);
/// Set once the tray icon exists, so closing the window hides it instead of quitting.
static HAS_TRAY: AtomicBool = AtomicBool::new(false);
const WATCH_EVERY: Duration = Duration::from_secs(10);

fn minutes_now() -> u32 {
    let now = chrono::Local::now();
    now.format("%H").to_string().parse::<u32>().unwrap_or(0) * 60 + now.format("%M").to_string().parse::<u32>().unwrap_or(0)
}

/// What the alert says about new downloads. Risk signals are named as such,
/// never as viruses.
fn download_alert(ready: &[PathBuf], rules: &[Rule]) -> (String, String) {
    let first = &ready[0];
    let name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let signals = tidyelp_core::guardian::signals(first);
    if let Some(sig) = signals.first() {
        return (
            format!("Check before opening: {name}"),
            format!("{}. This is a warning sign, not a confirmed virus. Open Tidyelp to check it.", sig.text),
        );
    }
    if ready.len() > 1 {
        return (format!("{} new downloads", ready.len()), "Open Tidyelp to see where Pip would file them.".into());
    }
    let s = organizer::classify(first, rules);
    (format!("New download: {name}"), format!("Pip suggests {}. Nothing moves until you say so.", s.destination))
}

/// Downloads waiting their minute before Autopilot files them.
struct AutopilotState(Mutex<autopilot::Queue>);

/// Splits new downloads into those an automatic rule will file (with where)
/// and the rest, which wait for the user as before.
fn autopilot_split(app: &tauri::AppHandle, ready: &[PathBuf]) -> (Vec<(PathBuf, String)>, Vec<PathBuf>) {
    let now = tidyelp_core::db::now();
    let (rules, gate, undone) = match app.state::<Store>().0.lock() {
        Ok(d) => (
            d.rules().unwrap_or_default(),
            autopilot::Gate::read(&d, now),
            ready.iter().map(|p| autopilot::was_undone(&d, p)).collect::<Vec<_>>(),
        ),
        Err(_) => return (Vec::new(), ready.to_vec()),
    };
    let mut auto = Vec::new();
    let mut manual = Vec::new();
    for (p, undone) in ready.iter().zip(undone) {
        let s = organizer::classify(p, &rules);
        let ok = !undone && autopilot::decide(&s, &rules, &tidyelp_core::guardian::signals(p), gate).is_ok();
        if ok {
            auto.push((p.clone(), s.destination));
        } else {
            if let Ok(d) = app.state::<Store>().0.lock() {
                let _ = trust::observe_tryout(&d, &s, &rules, &tidyelp_core::guardian::signals(p), now);
            }
            manual.push(p.clone());
        }
    }
    (auto, manual)
}

/// Files the downloads whose minute is up, each checked again first.
fn run_autopilot(app: &tauri::AppHandle, quiet: bool) {
    // Filing one file is light, but not during a game, a presentation or on a low battery.
    // Files stay in the queue and go when the moment is right.
    if policy::good_time(conditions(), false).is_err() {
        return;
    }
    let now = tidyelp_core::db::now();
    let due = app.state::<AutopilotState>().0.lock().map(|mut q| q.take_due(now)).unwrap_or_default();
    if due.is_empty() {
        return;
    }
    let (Ok(downloads), Ok(roots)) = (downloads_dir(), filing_roots()) else {
        return;
    };
    for path in due {
        let result = match app.state::<Store>().0.lock() {
            Ok(d) => autopilot::file_one(&d, &path, &downloads, &roots, now),
            Err(_) => return,
        };
        let filed = match result {
            Ok(Ok(f)) => f,
            // Left for the user (paused, rule turned off, file changed...) or failed: nothing moved.
            Ok(Err(_)) | Err(_) => continue,
        };
        if let Ok(mut t) = app.state::<TaskState>().0.lock() {
            let step = StepRef { item: filed.item, name: filed.file_name.clone() };
            if let Ok(task) =
                approved_task_from(&mut t, TaskKind::FileDownloads, Source::Autopilot, "File a download by your automatic rule", vec![step])
            {
                let _ = t.hub.progress(
                    task,
                    StepOutcome::Moved {
                        item: filed.item,
                        journal_entry: filed.done.entry_id,
                        to_folder: filed.done.to.as_deref().map(folder_of).unwrap_or_default(),
                        new_folder: filed.done.new_folder,
                    },
                );
                let _ = t.hub.finish(task, Some(filed.batch));
                t.by_batch.insert(filed.batch, task);
            }
        }
        let _ = app.emit("autopilot-filed", &filed);
        if !quiet {
            let _ = app
                .notification()
                .builder()
                .title(format!("Pip filed {}", filed.file_name))
                .body(format!("Into {} by your automatic rule. Open Tidyelp to undo it.", filed.destination))
                .show();
        }
    }
}

/// Checks Downloads every few seconds. Tells the interface and, outside quiet
/// hours, shows a notification. It moves nothing itself: only Autopilot does,
/// for rules the user set to automatic, after a minute's wait.
fn start_watcher(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut tracker = watch::Tracker::default();
        loop {
            let (watching, quiet) = app
                .state::<DigestSettings>()
                .0
                .lock()
                .map(|s| (s.watch_downloads, digest::quiet_now(&s, minutes_now())))
                .unwrap_or((false, true));
            if watching {
                if let Some(listing) = downloads_dir().ok().and_then(|d| watch::list(&d).ok()) {
                    let ready = tracker.observe(listing);
                    if !ready.is_empty() {
                        let _ = app.emit("downloads-changed", ready.len());
                        if let Ok(d) = app.state::<Store>().0.lock() {
                            let n = ready.len();
                            log(&d, Activity::new(ActKind::Noticed, Actor::Pip, "watch", format!("Noticed {n} new download{}", if n == 1 { "" } else { "s" })).files(n, 0));
                        }
                        let (auto, manual) = autopilot_split(&app, &ready);
                        if !auto.is_empty() {
                            let paths: Vec<PathBuf> = auto.iter().map(|(p, _)| p.clone()).collect();
                            if let Ok(mut q) = app.state::<AutopilotState>().0.lock() {
                                q.add(&paths, tidyelp_core::db::now());
                            }
                            let _ = app.emit("autopilot-waiting", paths.len());
                        }
                        let paused = PAUSED_UNTIL.load(Ordering::Relaxed) > tidyelp_core::db::now();
                        if !quiet && !paused {
                            if let Some((p, dest)) = auto.first() {
                                let (title, body) = if auto.len() > 1 {
                                    (format!("Pip will file {} downloads", auto.len()), "In a minute, by your automatic rules. Open Tidyelp to pause.".to_string())
                                } else {
                                    (format!("Pip will file {}", file_name_of(p)), format!("Into Documents/{dest} in a minute, by your automatic rule. Open Tidyelp to pause."))
                                };
                                let _ = app.notification().builder().title(title).body(body).show();
                            }
                            if !manual.is_empty() {
                                let rules = app.state::<Store>().0.lock().ok().and_then(|d| d.rules().ok()).unwrap_or_default();
                                let (title, body) = download_alert(&manual, &rules);
                                let _ = app.notification().builder().title(title).body(body).show();
                            }
                        }
                    }
                }
                run_autopilot(&app, quiet);
            } else {
                // Start fresh when watching is turned back on, so old files aren't announced.
                tracker = watch::Tracker::default();
                if let Ok(mut q) = app.state::<AutopilotState>().0.lock() {
                    q.clear();
                }
            }
            std::thread::sleep(WATCH_EVERY);
        }
    });
}

/// Memory samples per app, kept only in memory and lost when Tidyelp quits.
struct GrowthState(Mutex<care::Growth>);

const GROWTH_EVERY_MIN: u64 = 10;

/// Every 10 minutes, notes how much memory each app uses. Report only.
fn start_growth_sampler(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        if let Ok(apps) = system::memory_by_app()
            && let Ok(mut g) = app.state::<GrowthState>().0.lock()
        {
            g.sample(&apps);
        }
        std::thread::sleep(Duration::from_secs(GROWTH_EVERY_MIN * 60));
    });
}

#[derive(Serialize)]
struct CareReport {
    forecast: Option<Forecast>,
    /// Readings so far, so the interface can say how long until a forecast.
    disk_days: usize,
    growing: Vec<Growing>,
    startup: Vec<StartupItem>,
    crashes: Vec<CrashCount>,
    crashes_supported: bool,
    startup_settings: bool,
}

/// Read-only look ahead: storage forecast, growing apps, login items, crashes.
#[tauri::command]
fn care_report(store: tauri::State<Store>, growth: tauri::State<GrowthState>) -> Result<CareReport, String> {
    let days = db(&store)?.disk_history(30).map_err(|e| e.to_string())?;
    let mut distinct: Vec<&str> = days.iter().map(|d| d.day.as_str()).collect();
    distinct.dedup();
    let growing = growth.0.lock().map(|g| g.growing(GROWTH_EVERY_MIN)).unwrap_or_default();
    Ok(CareReport {
        forecast: care::forecast(&days),
        disk_days: distinct.len(),
        growing,
        startup: care::startup_items(),
        crashes: care::crashes(),
        crashes_supported: care::CRASHES_SUPPORTED,
        startup_settings: STARTUP_SETTINGS.is_some(),
    })
}

/// The system page where people turn login items on or off. A fixed address
/// per system; Tidyelp never changes login items itself.
#[cfg(windows)]
const STARTUP_SETTINGS: Option<&str> = Some("ms-settings:startupapps");
#[cfg(target_os = "macos")]
const STARTUP_SETTINGS: Option<&str> = Some("x-apple.systempreferences:com.apple.LoginItems-Settings.extension");
#[cfg(not(any(windows, target_os = "macos")))]
const STARTUP_SETTINGS: Option<&str> = None;

#[tauri::command]
fn open_startup_settings() -> Result<(), String> {
    let url = STARTUP_SETTINGS.ok_or("Open your desktop's startup applications settings to change these.")?;
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}

pub(crate) fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Linux tray icons need the appindicator library, and the tray code panics
/// without it. Many desktops have it; when one doesn't, Tidyelp runs without a tray.
#[cfg(target_os = "linux")]
fn tray_supported() -> bool {
    ["libayatana-appindicator3.so.1", "libappindicator3.so.1"]
        .iter()
        // SAFETY: these are the system libraries the tray code itself loads next.
        .any(|name| unsafe { libloading::Library::new(*name) }.is_ok())
}

#[cfg(not(target_os = "linux"))]
fn tray_supported() -> bool {
    true
}

/// Tray icon: open the window, pause new-download alerts for an hour, or quit.
fn build_tray(app: &tauri::App) -> Result<(), String> {
    if !tray_supported() {
        return Err("the libayatana-appindicator3 library isn't installed".into());
    }
    make_tray(app).map_err(|e| e.to_string())?;
    HAS_TRAY.store(true, Ordering::Relaxed);
    Ok(())
}

fn make_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Tidyelp", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause download alerts for 1 hour", true, None::<&str>)?;
    let pip = MenuItem::with_id(app, "pip", "Hide or show desktop Pip", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Tidyelp", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause, &pip, &quit])?;
    let pause_item = pause.clone();
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Tidyelp")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "pause" => {
                let now = tidyelp_core::db::now();
                if PAUSED_UNTIL.load(Ordering::Relaxed) > now {
                    PAUSED_UNTIL.store(0, Ordering::Relaxed);
                    let _ = pause_item.set_text("Pause download alerts for 1 hour");
                } else {
                    PAUSED_UNTIL.store(now + 3600, Ordering::Relaxed);
                    let _ = pause_item.set_text("Resume download alerts");
                }
            }
            // Hides the desktop Pip for an hour, or brings it back early.
            "pip" => {
                let hidden = app.state::<pipwin::PipWindowState>().0.lock().map(|s| s.hidden_until > tidyelp_core::db::now()).unwrap_or(false);
                let _ = if hidden { pipwin::unhide(app) } else { pipwin::hide_for(app, 3600) };
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // A second launch (say, from the Start menu while Pip runs in the tray) opens the window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .on_window_event(|window, event| {
            if window.label() == pipwin::LABEL {
                if let tauri::WindowEvent::Moved(p) = event {
                    pipwin::moved(window.app_handle(), p.x, p.y);
                }
                return;
            }
            // With a tray icon, closing the window keeps Pip running in the tray.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && HAS_TRAY.load(Ordering::Relaxed)
            {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let path = db_path(&handle).ok_or("No app data folder")?;
            let store = Db::open(&path)?;
            // Settle anything a crash left half-done before the user sees history.
            let _ = actions::recover(&store);
            let mut settings = load_settings(&handle);
            // Earlier versions kept the name in settings.json; move it to the database.
            if let Some(n) = settings.name.take() {
                if store.pref("name")?.is_none()
                    && let Some(clean) = brain::clean_name(&n)
                {
                    store.set_pref("name", Some(&clean))?;
                }
                let _ = save_settings(&handle, &settings);
            }
            app.manage(Store(Mutex::new(store)));
            app.manage(DigestSettings(Mutex::new(settings)));
            app.manage(PlanState(Mutex::new(None)));
            app.manage(TidyState(Mutex::new(None)));
            app.manage(AutopilotState(Mutex::new(autopilot::Queue::default())));
            app.manage(TaskState(Mutex::new(Tasks {
                hub: TaskHub::new(WindowSink(handle.clone())),
                by_batch: std::collections::HashMap::new(),
            })));
            app.manage(GrowthState(Mutex::new(care::Growth::default())));
            app.manage(pipwin::PipWindowState(Mutex::new(pipwin::load(&handle))));
            // Some Linux desktops have no tray; then closing the window quits as before.
            if let Err(e) = build_tray(app) {
                eprintln!("No tray icon: {e}");
            }
            // Started at login: stay in the tray. Otherwise show the window.
            let at_login = std::env::args().any(|a| a == "--hidden");
            if !(at_login && HAS_TRAY.load(Ordering::Relaxed)) {
                show_main(&handle);
            }
            // The desktop Pip, if the user turned it on. Off by default.
            let hidden_for = app.state::<pipwin::PipWindowState>().0.lock().map(|s| s.hidden_until - tidyelp_core::db::now()).unwrap_or(0);
            if hidden_for > 0 {
                let _ = pipwin::hide_for(&handle, hidden_for);
            } else if let Err(e) = pipwin::open(&handle) {
                eprintln!("Couldn't show desktop Pip: {e}");
            }
            pipwin::start_fullscreen_watch(handle.clone());
            start_digest_timer(handle.clone());
            start_growth_sampler(handle.clone());
            start_watcher(handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system_status,
            scan_downloads,
            file_item,
            trash_download,
            scan_download,
            make_plan,
            run_plan,
            cancel_plan,
            undo_plan,
            pip_context,
            list_rules,
            save_rule,
            delete_rule,
            set_rule_auto,
            activity_log,
            undo_pip_today,
            get_autonomy,
            set_autonomy_level,
            pause_pip,
            autonomy_offers,
            answer_offer,
            tidy_today,
            check_tidy_now,
            approve_tidy,
            set_installers_auto,
            autopilot_status,
            set_autopilot_paused,
            decline_rule,
            disk_history,
            care_report,
            open_startup_settings,
            set_background_settings,
            get_autostart,
            set_autostart,
            history,
            undo_entry,
            undo_last,
            storage_report,
            trash_items,
            find_problems,
            apply_fix,
            scan_for_viruses,
            get_memory,
            set_name,
            add_fact,
            update_fact,
            delete_fact,
            reset_memory,
            import_old_memory,
            get_digest_settings,
            set_digest_settings,
            send_digest_now,
            ask_pip,
            local_ai_available,
            pipwin::get_pip_window,
            pipwin::set_pip_window,
            pipwin::pip_open_main,
            pipwin::pip_hide_for_hour,
            pipwin::show_pip_now,
            pipwin::pip_move_aside,
            power::power_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
