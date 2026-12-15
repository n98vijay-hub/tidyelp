//! Tasks: what Pip is doing, as the engine sees it.
//!
//! Every piece of real work (filing a file, running a plan, cleaning up space)
//! is a task with an ID and a state. The engine reports each change as a typed
//! event. Pip's body only reacts to these events, so it can never show
//! something the engine didn't report.
//!
//! Rules this module enforces:
//! - A task only moves between states along the allowed paths in [`next`].
//!   Anything else is refused and nothing is sent.
//! - Work needs an approval. An approval covers an exact list of steps, can be
//!   used once, and only for steps on that list.
//! - A task can only be reported as succeeded after its results were verified.
//!
//! This module has no UI code: events go to an [`EventSink`], which the desktop
//! app turns into window events and tests collect in memory.

use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub type TaskId = u64;
pub type ApprovalId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskState {
    Idle,
    Observing,
    Understanding,
    Planning,
    AwaitingApproval,
    Working,
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
    Recovering,
}

impl TaskState {
    pub const ALL: [TaskState; 11] = [
        TaskState::Idle,
        TaskState::Observing,
        TaskState::Understanding,
        TaskState::Planning,
        TaskState::AwaitingApproval,
        TaskState::Working,
        TaskState::Verifying,
        TaskState::Succeeded,
        TaskState::Failed,
        TaskState::Cancelled,
        TaskState::Recovering,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    FileDownloads,
    RunPlan,
    FreeSpace,
    FixProblem,
    Undo,
}

/// Who started a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The user asked (a button or a message).
    User,
    /// The Downloads watcher noticed something.
    Watcher,
    /// A timer, like the morning update.
    Schedule,
    /// A rule the user allowed to file on its own.
    Autopilot,
}

/// One step of a task, named by the scan item it acts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepRef {
    pub item: i64,
    pub name: String,
}

/// What happened to one step. Only sent after the engine checked the result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepOutcome {
    Moved {
        item: i64,
        journal_entry: i64,
        to_folder: String,
        /// The engine made this folder for the file (Pip may show it being made).
        #[serde(default)]
        new_folder: bool,
    },
    Trashed { item: i64, journal_entry: i64 },
    Skipped { item: i64, reason: String },
    Failed { item: i64, reason: String },
}

impl StepOutcome {
    pub fn item(&self) -> i64 {
        match self {
            StepOutcome::Moved { item, .. }
            | StepOutcome::Trashed { item, .. }
            | StepOutcome::Skipped { item, .. }
            | StepOutcome::Failed { item, .. } => *item,
        }
    }
    fn ok(&self) -> bool {
        matches!(self, StepOutcome::Moved { .. } | StepOutcome::Trashed { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    Clicked,
    Dragged,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskEvent {
    TaskDiscovered { kind: TaskKind, source: Source },
    TaskUnderstood { summary: String },
    TaskPlanned { steps: Vec<StepRef> },
    ApprovalRequired { approval: ApprovalId, steps: Vec<StepRef> },
    ApprovalGranted { approval: ApprovalId, steps: Vec<StepRef> },
    ApprovalRejected { approval: ApprovalId },
    TaskStarted { total: u32 },
    TaskProgress { outcome: StepOutcome, done: u32, total: u32 },
    TaskVerified { verified: u32, failed: u32 },
    TaskSucceeded { journal_batch: Option<i64> },
    TaskFailed { reason: String },
    TaskCancelled,
    UndoStarted { journal_batch: i64 },
    UndoSucceeded { restored: u32, failed: u32 },
    // Not about one task: Pip may react, but no task state changes.
    SystemWarning { id: String, severity: Severity, message: String },
    UserInteraction { kind: InteractionKind },
    PipIdle,
}

impl TaskEvent {
    /// Events that aren't about one task.
    pub fn is_ambient(&self) -> bool {
        matches!(self, TaskEvent::SystemWarning { .. } | TaskEvent::UserInteraction { .. } | TaskEvent::PipIdle)
    }
}

/// What the engine sends out: the event, and for task events the task and its new state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskMessage {
    pub task: Option<TaskId>,
    pub state: Option<TaskState>,
    pub event: TaskEvent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTransition {
    pub from: TaskState,
    pub event: &'static str,
}

impl std::fmt::Display for InvalidTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} can't happen while a task is {:?}", self.event, self.from)
    }
}

fn event_name(e: &TaskEvent) -> &'static str {
    match e {
        TaskEvent::TaskDiscovered { .. } => "TASK_DISCOVERED",
        TaskEvent::TaskUnderstood { .. } => "TASK_UNDERSTOOD",
        TaskEvent::TaskPlanned { .. } => "TASK_PLANNED",
        TaskEvent::ApprovalRequired { .. } => "APPROVAL_REQUIRED",
        TaskEvent::ApprovalGranted { .. } => "APPROVAL_GRANTED",
        TaskEvent::ApprovalRejected { .. } => "APPROVAL_REJECTED",
        TaskEvent::TaskStarted { .. } => "TASK_STARTED",
        TaskEvent::TaskProgress { .. } => "TASK_PROGRESS",
        TaskEvent::TaskVerified { .. } => "TASK_VERIFIED",
        TaskEvent::TaskSucceeded { .. } => "TASK_SUCCEEDED",
        TaskEvent::TaskFailed { .. } => "TASK_FAILED",
        TaskEvent::TaskCancelled => "TASK_CANCELLED",
        TaskEvent::UndoStarted { .. } => "UNDO_STARTED",
        TaskEvent::UndoSucceeded { .. } => "UNDO_SUCCEEDED",
        TaskEvent::SystemWarning { .. } => "SYSTEM_WARNING",
        TaskEvent::UserInteraction { .. } => "USER_INTERACTION",
        TaskEvent::PipIdle => "PIP_IDLE",
    }
}

/// The allowed paths between states. Pure, so it can be tested for every pair.
/// `verified` says whether the task's results were already verified, which
/// success requires.
pub fn next(from: TaskState, event: &TaskEvent, verified: bool) -> Result<TaskState, InvalidTransition> {
    use TaskEvent as E;
    use TaskState as S;
    let to = match (from, event) {
        (S::Idle, E::TaskDiscovered { source: Source::Watcher, .. }) => Some(S::Observing),
        (S::Idle, E::TaskDiscovered { .. }) => Some(S::Understanding),
        (S::Observing | S::Understanding, E::TaskUnderstood { .. }) => Some(S::Planning),
        (S::Planning, E::TaskPlanned { .. }) => Some(S::Planning),
        (S::Planning, E::ApprovalRequired { .. }) => Some(S::AwaitingApproval),
        (S::AwaitingApproval, E::ApprovalGranted { .. }) => Some(S::Working),
        (S::AwaitingApproval, E::ApprovalRejected { .. }) => Some(S::Cancelled),
        (S::Working, E::TaskStarted { .. }) => Some(S::Working),
        (S::Working, E::TaskProgress { done, total, .. }) if done <= total => {
            Some(if done == total { S::Verifying } else { S::Working })
        }
        (S::Verifying, E::TaskVerified { .. }) => Some(S::Verifying),
        (S::Verifying, E::TaskSucceeded { .. }) if verified => Some(S::Succeeded),
        // A finished task may be put back, whether it fully worked or not.
        (S::Succeeded | S::Failed | S::Cancelled, E::UndoStarted { .. }) => Some(S::Recovering),
        (S::Recovering, E::UndoSucceeded { .. }) => Some(S::Idle),
        (
            S::Understanding | S::Planning | S::Working | S::Verifying | S::Recovering,
            E::TaskFailed { .. },
        ) => Some(S::Failed),
        (
            S::Observing | S::Understanding | S::Planning | S::AwaitingApproval | S::Working,
            E::TaskCancelled,
        ) => Some(S::Cancelled),
        _ => None,
    };
    to.ok_or(InvalidTransition { from, event: event_name(event) })
}

/// Where task messages go: window events in the app, a list in tests.
pub trait EventSink {
    fn send(&self, message: &TaskMessage);
}

#[derive(Debug)]
struct Task {
    state: TaskState,
    verified: bool,
    total: u32,
    done: u32,
    verified_count: u32,
    failed_count: u32,
    /// Steps the user approved, by item.
    approved: HashSet<i64>,
    /// Steps already reported.
    seen: HashSet<i64>,
}

#[derive(Debug)]
struct Approval {
    task: TaskId,
    steps: Vec<StepRef>,
}

/// Keeps every task's state and the open approvals, and sends events.
pub struct TaskHub<S: EventSink> {
    sink: S,
    tasks: HashMap<TaskId, Task>,
    approvals: HashMap<ApprovalId, Approval>,
    next_id: u64,
}

pub type HubResult<T> = Result<T, String>;

impl<S: EventSink> TaskHub<S> {
    pub fn new(sink: S) -> Self {
        TaskHub { sink, tasks: HashMap::new(), approvals: HashMap::new(), next_id: 1 }
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn state(&self, task: TaskId) -> Option<TaskState> {
        self.tasks.get(&task).map(|t| t.state)
    }

    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn apply(&mut self, task: TaskId, event: TaskEvent) -> HubResult<TaskState> {
        let t = self.tasks.get_mut(&task).ok_or("That task doesn't exist")?;
        let to = next(t.state, &event, t.verified).map_err(|e| e.to_string())?;
        t.state = to;
        self.sink.send(&TaskMessage { task: Some(task), state: Some(to), event });
        Ok(to)
    }

    /// Starts a new task and reports it.
    pub fn discover(&mut self, kind: TaskKind, source: Source) -> TaskId {
        let id = self.id();
        let task = Task {
            state: TaskState::Idle,
            verified: false,
            total: 0,
            done: 0,
            verified_count: 0,
            failed_count: 0,
            approved: HashSet::new(),
            seen: HashSet::new(),
        };
        self.tasks.insert(id, task);
        // Idle always accepts a discovery.
        let _ = self.apply(id, TaskEvent::TaskDiscovered { kind, source });
        id
    }

    pub fn understood(&mut self, task: TaskId, summary: &str) -> HubResult<()> {
        self.apply(task, TaskEvent::TaskUnderstood { summary: summary.to_string() }).map(|_| ())
    }

    pub fn planned(&mut self, task: TaskId, steps: Vec<StepRef>) -> HubResult<()> {
        self.apply(task, TaskEvent::TaskPlanned { steps }).map(|_| ())
    }

    /// Asks the user to approve exactly these steps. Returns the approval to pass back.
    pub fn request_approval(&mut self, task: TaskId, steps: Vec<StepRef>) -> HubResult<ApprovalId> {
        if steps.is_empty() {
            return Err("There's nothing to approve".into());
        }
        let approval = self.id();
        self.apply(task, TaskEvent::ApprovalRequired { approval, steps: steps.clone() })?;
        self.approvals.insert(approval, Approval { task, steps });
        Ok(approval)
    }

    /// The user approved some or all of the steps. Returns the steps to run.
    /// Refuses unknown or used approvals and steps that weren't offered.
    pub fn grant(&mut self, approval: ApprovalId, items: &[i64]) -> HubResult<(TaskId, Vec<StepRef>)> {
        let a = self.approvals.get(&approval).ok_or("That approval was already used or doesn't exist")?;
        let offered: HashSet<i64> = a.steps.iter().map(|s| s.item).collect();
        if let Some(bad) = items.iter().find(|i| !offered.contains(i)) {
            return Err(format!("Step {bad} wasn't part of what you approved"));
        }
        let chosen: HashSet<i64> = items.iter().copied().collect();
        if chosen.is_empty() {
            return Err("Pick at least one step".into());
        }
        let steps: Vec<StepRef> = a.steps.iter().filter(|s| chosen.contains(&s.item)).cloned().collect();
        let task = a.task;
        self.apply(task, TaskEvent::ApprovalGranted { approval, steps: steps.clone() })?;
        self.approvals.remove(&approval);
        if let Some(t) = self.tasks.get_mut(&task) {
            t.total = steps.len() as u32;
            t.approved = chosen;
            t.seen = HashSet::new();
        }
        Ok((task, steps))
    }

    pub fn reject(&mut self, approval: ApprovalId) -> HubResult<()> {
        let a = self.approvals.remove(&approval).ok_or("That approval was already used or doesn't exist")?;
        self.apply(a.task, TaskEvent::ApprovalRejected { approval }).map(|_| ())
    }

    pub fn started(&mut self, task: TaskId) -> HubResult<()> {
        let total = self.tasks.get(&task).ok_or("That task doesn't exist")?.total;
        self.apply(task, TaskEvent::TaskStarted { total }).map(|_| ())
    }

    /// Reports one checked step. Each approved step can be reported once.
    pub fn progress(&mut self, task: TaskId, outcome: StepOutcome) -> HubResult<TaskState> {
        let t = self.tasks.get_mut(&task).ok_or("That task doesn't exist")?;
        if t.state != TaskState::Working {
            return Err(format!("Progress can't happen while a task is {:?}", t.state));
        }
        if !t.approved.contains(&outcome.item()) {
            return Err("That step wasn't approved".into());
        }
        if !t.seen.insert(outcome.item()) {
            return Err("That step was already reported".into());
        }
        t.done += 1;
        if outcome.ok() {
            t.verified_count += 1;
        } else {
            t.failed_count += 1;
        }
        let (done, total) = (t.done, t.total);
        self.apply(task, TaskEvent::TaskProgress { outcome, done, total })
    }

    /// Ends a task after all steps were reported: verified, then succeeded if
    /// at least one step worked, failed otherwise.
    pub fn finish(&mut self, task: TaskId, journal_batch: Option<i64>) -> HubResult<TaskState> {
        let t = self.tasks.get_mut(&task).ok_or("That task doesn't exist")?;
        let (verified, failed) = (t.verified_count, t.failed_count);
        self.apply(task, TaskEvent::TaskVerified { verified, failed })?;
        if let Some(t) = self.tasks.get_mut(&task) {
            t.verified = true;
        }
        if verified == 0 && failed > 0 {
            return self.apply(task, TaskEvent::TaskFailed { reason: "None of the steps worked".into() });
        }
        self.apply(task, TaskEvent::TaskSucceeded { journal_batch })
    }

    pub fn fail(&mut self, task: TaskId, reason: &str) -> HubResult<()> {
        self.apply(task, TaskEvent::TaskFailed { reason: reason.to_string() }).map(|_| ())
    }

    pub fn cancel(&mut self, task: TaskId) -> HubResult<()> {
        self.approvals.retain(|_, a| a.task != task);
        self.apply(task, TaskEvent::TaskCancelled).map(|_| ())
    }

    pub fn undo_started(&mut self, task: TaskId, journal_batch: i64) -> HubResult<()> {
        self.apply(task, TaskEvent::UndoStarted { journal_batch }).map(|_| ())
    }

    pub fn undo_succeeded(&mut self, task: TaskId, restored: u32, failed: u32) -> HubResult<()> {
        self.apply(task, TaskEvent::UndoSucceeded { restored, failed }).map(|_| ())
    }

    /// Sends an event that isn't about one task (a warning, a click on Pip).
    pub fn ambient(&self, event: TaskEvent) -> HubResult<()> {
        if !event.is_ambient() {
            return Err("Task events need a task".into());
        }
        self.sink.send(&TaskMessage { task: None, state: None, event });
        Ok(())
    }
}

/// Collects messages in memory, for tests.
#[derive(Default)]
pub struct MemorySink(pub std::sync::Mutex<Vec<TaskMessage>>);

impl EventSink for MemorySink {
    fn send(&self, message: &TaskMessage) {
        if let Ok(mut v) = self.0.lock() {
            v.push(message.clone());
        }
    }
}

impl MemorySink {
    pub fn messages(&self) -> Vec<TaskMessage> {
        self.0.lock().map(|v| v.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TaskEvent as E;
    use TaskState as S;

    fn step(item: i64) -> StepRef {
        StepRef { item, name: format!("file{item}.pdf") }
    }

    fn moved(item: i64) -> StepOutcome {
        StepOutcome::Moved { item, journal_entry: item * 10, to_folder: "Bills".into(), new_folder: false }
    }

    /// One example of every event, for the full table.
    fn every_event() -> Vec<TaskEvent> {
        vec![
            E::TaskDiscovered { kind: TaskKind::RunPlan, source: Source::User },
            E::TaskDiscovered { kind: TaskKind::FileDownloads, source: Source::Watcher },
            E::TaskUnderstood { summary: "x".into() },
            E::TaskPlanned { steps: vec![step(1)] },
            E::ApprovalRequired { approval: 1, steps: vec![step(1)] },
            E::ApprovalGranted { approval: 1, steps: vec![step(1)] },
            E::ApprovalRejected { approval: 1 },
            E::TaskStarted { total: 2 },
            E::TaskProgress { outcome: moved(1), done: 1, total: 2 },
            E::TaskProgress { outcome: moved(2), done: 2, total: 2 },
            E::TaskVerified { verified: 2, failed: 0 },
            E::TaskSucceeded { journal_batch: Some(1) },
            E::TaskFailed { reason: "x".into() },
            E::TaskCancelled,
            E::UndoStarted { journal_batch: 1 },
            E::UndoSucceeded { restored: 1, failed: 0 },
            E::SystemWarning { id: "disk".into(), severity: Severity::Warning, message: "x".into() },
            E::UserInteraction { kind: InteractionKind::Clicked },
            E::PipIdle,
        ]
    }

    /// The whole table, written out once. Any change to `next` must change this too.
    fn expected(from: S, e: &TaskEvent) -> Option<S> {
        match (from, event_name(e)) {
            (S::Idle, "TASK_DISCOVERED") => Some(match e {
                E::TaskDiscovered { source: Source::Watcher, .. } => S::Observing,
                _ => S::Understanding,
            }),
            (S::Observing | S::Understanding, "TASK_UNDERSTOOD") => Some(S::Planning),
            (S::Planning, "TASK_PLANNED") => Some(S::Planning),
            (S::Planning, "APPROVAL_REQUIRED") => Some(S::AwaitingApproval),
            (S::AwaitingApproval, "APPROVAL_GRANTED") => Some(S::Working),
            (S::AwaitingApproval, "APPROVAL_REJECTED") => Some(S::Cancelled),
            (S::Working, "TASK_STARTED") => Some(S::Working),
            (S::Working, "TASK_PROGRESS") => Some(match e {
                E::TaskProgress { done, total, .. } if done == total => S::Verifying,
                _ => S::Working,
            }),
            (S::Verifying, "TASK_VERIFIED") => Some(S::Verifying),
            (S::Succeeded | S::Failed | S::Cancelled, "UNDO_STARTED") => Some(S::Recovering),
            (S::Recovering, "UNDO_SUCCEEDED") => Some(S::Idle),
            (S::Understanding | S::Planning | S::Working | S::Verifying | S::Recovering, "TASK_FAILED") => Some(S::Failed),
            (S::Observing | S::Understanding | S::Planning | S::AwaitingApproval | S::Working, "TASK_CANCELLED") => {
                Some(S::Cancelled)
            }
            _ => None,
        }
    }

    #[test]
    fn every_state_and_event_pair() {
        for from in S::ALL {
            for e in every_event() {
                // Success is tested separately, because it depends on verification.
                if matches!(e, E::TaskSucceeded { .. }) {
                    continue;
                }
                for verified in [false, true] {
                    assert_eq!(next(from, &e, verified).ok(), expected(from, &e), "{from:?} + {} (verified {verified})", event_name(&e));
                }
            }
        }
    }

    #[test]
    fn success_needs_verification() {
        let e = E::TaskSucceeded { journal_batch: None };
        for from in S::ALL {
            assert!(next(from, &e, false).is_err(), "{from:?} succeeded without verification");
            assert_eq!(next(from, &e, true).ok(), (from == S::Verifying).then_some(S::Succeeded));
        }
    }

    #[test]
    fn ambient_events_never_change_a_task() {
        for e in every_event().into_iter().filter(|e| e.is_ambient()) {
            for from in S::ALL {
                assert!(next(from, &e, true).is_err());
            }
        }
    }

    #[test]
    fn progress_past_total_is_refused() {
        let e = E::TaskProgress { outcome: moved(1), done: 3, total: 2 };
        assert!(next(S::Working, &e, false).is_err());
    }

    fn run_to_approval(hub: &mut TaskHub<MemorySink>) -> (TaskId, ApprovalId) {
        let t = hub.discover(TaskKind::RunPlan, Source::User);
        hub.understood(t, "File my downloads").unwrap();
        hub.planned(t, vec![step(1), step(2), step(3)]).unwrap();
        let a = hub.request_approval(t, vec![step(1), step(2), step(3)]).unwrap();
        (t, a)
    }

    #[test]
    fn full_run_sends_events_in_order_with_real_ids() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        let (_, steps) = hub.grant(a, &[1, 3]).unwrap();
        assert_eq!(steps, vec![step(1), step(3)]);
        hub.started(t).unwrap();
        assert_eq!(hub.progress(t, moved(1)).unwrap(), S::Working);
        assert_eq!(hub.progress(t, StepOutcome::Failed { item: 3, reason: "changed".into() }).unwrap(), S::Verifying);
        assert_eq!(hub.finish(t, Some(7)).unwrap(), S::Succeeded);

        let msgs = hub.sink().messages();
        let names: Vec<_> = msgs.iter().map(|m| event_name(&m.event)).collect();
        assert_eq!(
            names,
            [
                "TASK_DISCOVERED", "TASK_UNDERSTOOD", "TASK_PLANNED", "APPROVAL_REQUIRED", "APPROVAL_GRANTED",
                "TASK_STARTED", "TASK_PROGRESS", "TASK_PROGRESS", "TASK_VERIFIED", "TASK_SUCCEEDED"
            ]
        );
        assert!(msgs.iter().all(|m| m.task == Some(t)));
        assert_eq!(msgs[5].event, E::TaskStarted { total: 2 });
        assert_eq!(msgs[8].event, E::TaskVerified { verified: 1, failed: 1 });
        assert_eq!(msgs[9].event, E::TaskSucceeded { journal_batch: Some(7) });
        // The JSON the window gets.
        let json = serde_json::to_value(&msgs[6]).unwrap();
        assert_eq!(json["event"]["type"], "TASK_PROGRESS");
        assert_eq!(json["event"]["outcome"]["kind"], "moved");
        assert_eq!(json["event"]["outcome"]["journal_entry"], 10);
        assert_eq!(json["state"], "WORKING");
    }

    #[test]
    fn all_steps_failing_is_a_failure_not_a_success() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        hub.grant(a, &[2]).unwrap();
        hub.started(t).unwrap();
        hub.progress(t, StepOutcome::Failed { item: 2, reason: "gone".into() }).unwrap();
        assert_eq!(hub.finish(t, None).unwrap(), S::Failed);
        assert!(!hub.sink().messages().iter().any(|m| matches!(m.event, E::TaskSucceeded { .. })));
    }

    #[test]
    fn approval_refuses_steps_that_were_not_offered() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        assert!(hub.grant(a, &[1, 99]).is_err());
        assert!(hub.grant(a, &[]).is_err());
        assert_eq!(hub.state(t), Some(S::AwaitingApproval));
    }

    #[test]
    fn approval_is_single_use() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (_, a) = run_to_approval(&mut hub);
        hub.grant(a, &[1]).unwrap();
        assert!(hub.grant(a, &[1]).is_err());
        assert!(hub.reject(a).is_err());
    }

    #[test]
    fn approval_from_another_task_cannot_be_guessed() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (_, a) = run_to_approval(&mut hub);
        assert!(hub.grant(a + 1000, &[1]).is_err());
    }

    #[test]
    fn rejecting_cancels_and_cancelling_drops_approvals() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        hub.reject(a).unwrap();
        assert_eq!(hub.state(t), Some(S::Cancelled));

        let (t2, a2) = run_to_approval(&mut hub);
        hub.cancel(t2).unwrap();
        assert_eq!(hub.state(t2), Some(S::Cancelled));
        assert!(hub.grant(a2, &[1]).is_err());
    }

    #[test]
    fn a_step_is_reported_once_and_only_while_working() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        assert!(hub.progress(t, moved(1)).is_err(), "progress before approval");
        hub.grant(a, &[1, 2]).unwrap();
        hub.started(t).unwrap();
        hub.progress(t, moved(1)).unwrap();
        assert!(hub.progress(t, moved(1)).is_err());
        assert!(hub.progress(t, moved(3)).is_err(), "step 3 was offered but not approved");
    }

    #[test]
    fn cannot_succeed_before_all_steps_are_reported() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        hub.grant(a, &[1, 2]).unwrap();
        hub.started(t).unwrap();
        hub.progress(t, moved(1)).unwrap();
        assert!(hub.finish(t, None).is_err());
        assert_eq!(hub.state(t), Some(S::Working));
    }

    #[test]
    fn undo_after_success_returns_to_idle() {
        let mut hub = TaskHub::new(MemorySink::default());
        let (t, a) = run_to_approval(&mut hub);
        hub.grant(a, &[1]).unwrap();
        hub.started(t).unwrap();
        hub.progress(t, moved(1)).unwrap();
        hub.finish(t, Some(3)).unwrap();
        hub.undo_started(t, 3).unwrap();
        assert_eq!(hub.state(t), Some(S::Recovering));
        hub.undo_succeeded(t, 1, 0).unwrap();
        assert_eq!(hub.state(t), Some(S::Idle));
    }

    #[test]
    fn invalid_transitions_send_nothing() {
        let mut hub = TaskHub::new(MemorySink::default());
        let t = hub.discover(TaskKind::FreeSpace, Source::User);
        let before = hub.sink().messages().len();
        assert!(hub.started(t).is_err());
        assert!(hub.undo_started(t, 1).is_err());
        assert_eq!(hub.sink().messages().len(), before);
    }

    #[test]
    fn ambient_events_have_no_task() {
        let hub = TaskHub::new(MemorySink::default());
        hub.ambient(E::PipIdle).unwrap();
        assert!(hub.ambient(E::TaskCancelled).is_err());
        let m = &hub.sink().messages()[0];
        assert_eq!((m.task, m.state), (None, None));
    }
}
