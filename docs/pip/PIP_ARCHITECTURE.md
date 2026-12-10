# Pip architecture: an embodied desktop AI

Status: **proposal for review**. No code in this document exists yet unless it says "exists today". See `PIP_FEATURE_GAP_ANALYSIS.md` for the audit and `PIP_IMPLEMENTATION_ROADMAP.md` for the order of work.

## 1. The one rule

**The Rust engine is the only source of truth. Pip's body only shows what the engine has reported.**

- Pip never moves, places or celebrates a file before the engine says that file moved and was verified.
- Nothing in the 3D scene can start an operation. Clicking a file card can open the approval panel; only the approval panel calls a command.
- The AI (local or cloud) chooses *words* and *plans*. It never chooses an operation directly and never chooses an animation that claims a result.

Everything below is built to keep that rule true.

## 2. The four systems and how they connect

```
             ┌──────────────── Rust (truth) ────────────────┐
 user ──▶ UI │ commands ──▶ core: safefs / actions / planner │
 approves    │                    │                         │
             │                    ▼                         │
             │            TaskHub (new): task IDs,          │
             │            states, typed TaskEvents          │
             └────────────────────┬─────────────────────────┘
                                  │ app.emit("pip://task", TaskEvent)
                                  ▼
             ┌──────────── Frontend (presentation) ──────────┐
             │ taskStore (mirror of backend tasks)           │
             │      │                                        │
             │      ▼                                        │
             │ PipBehaviorDirector (pure function)           │
             │   events + settings + time ──▶ PipIntent      │
             │      │                    │                   │
             │      ▼                    ▼                   │
             │ PipAnimationController   PipTaskVisualizer    │
             │ (body, face, gaze, trunk) (file cards, portals)│
             └───────────────────────────────────────────────┘
```

| System | Lives in | Owns |
|---|---|---|
| **Brain** | `core/brain.rs`, `core/planner.rs` (exist today), `src/brain.ts` (exists today) | Understanding requests, making plans that Rust validates, choosing what Pip says. |
| **Action ("hands")** | `core/safefs.rs`, `core/actions.rs` (exist today) + new `core/tasks.rs` | Doing approved work, journaling, verifying, undo. |
| **Perception** | new `core/tasks.rs` events, `watch.rs` (exists today), new desktop-awareness module in `src-tauri` | Knowing task state, approvals, new downloads, user interaction, fullscreen apps. Nothing else. |
| **Body** | new `src/pip/` modules | Showing all of the above as body language. |

## 3. Task model (Rust, new `core/src/tasks.rs`)

### 3.1 States

```
IDLE ─▶ OBSERVING ─▶ UNDERSTANDING ─▶ PLANNING ─▶ AWAITING_APPROVAL
                                                     │   │
                                     APPROVAL_REJECTED   APPROVAL_GRANTED
                                                     ▼   ▼
                                               CANCELLED  WORKING ─▶ VERIFYING ─▶ SUCCEEDED
                                                             │            │
                                                             ▼            ▼
                                                           FAILED ◀───────┘
                                                             │
                                                             ▼
                                                        RECOVERING (undo / put back) ─▶ IDLE
```

`IDLE`, `OBSERVING`, `UNDERSTANDING`, `PLANNING`, `AWAITING_APPROVAL`, `WORKING`, `VERIFYING`, `SUCCEEDED`, `FAILED`, `CANCELLED`, `RECOVERING`.

The transition function is a pure Rust function `next(state, event) -> Result<state, InvalidTransition>`. Invalid transitions are rejected and logged, never silently accepted. That function is unit-tested exhaustively (every state x every event).

### 3.2 Events

```rust
pub enum TaskEvent {
    TaskDiscovered   { task: TaskId, kind: TaskKind, source: Source },     // watcher, user, schedule
    TaskUnderstood   { task: TaskId, summary: String },
    TaskPlanned      { task: TaskId, steps: Vec<StepRef> },                 // StepRef = real scan item ID
    ApprovalRequired { task: TaskId, approval: ApprovalId, steps: Vec<StepRef> },
    ApprovalGranted  { task: TaskId, approval: ApprovalId, steps: Vec<StepRef> },
    ApprovalRejected { task: TaskId, approval: ApprovalId },
    TaskStarted      { task: TaskId, total: u32 },
    TaskProgress     { task: TaskId, step: StepRef, outcome: StepOutcome, done: u32, total: u32 },
    TaskVerified     { task: TaskId, verified: u32, failed: u32 },
    TaskSucceeded    { task: TaskId, journal_batch: Option<i64> },
    TaskFailed       { task: TaskId, reason: String },
    TaskCancelled    { task: TaskId },
    UndoStarted      { task: TaskId, journal_batch: i64 },
    UndoSucceeded    { task: TaskId, restored: u32, failed: u32 },
    SystemWarning    { id: String, severity: Severity, message: String },
    UserInteraction  { kind: InteractionKind },   // frontend → backend, presentation only
    PipIdle,
}

pub enum StepOutcome {
    Moved { item: i64, journal_entry: i64, to_folder: String },  // after verify
    Trashed { item: i64, journal_entry: i64 },
    Skipped { item: i64, reason: String },
    Failed  { item: i64, reason: String },
}
```

Every event carries real IDs: task ID, scan item ID, journal entry ID, journal batch. The frontend cannot invent any of these.

`core` stays free of Tauri: `tasks.rs` takes an `EventSink` trait; `src-tauri` implements it with `app.emit("pip://task", ...)`. Tests use an in-memory sink.

### 3.3 Approval tokens

`ApprovalRequired` hands out an `ApprovalId` bound to an exact list of step IDs (this already half-exists: `PlanState` keeps the last plan and `run_plan` only runs IDs from it). Commands that act take the approval ID and a subset of its steps. Anything else is refused. The approval ID is single use.

### 3.4 Verification (`VERIFYING`)

New `safefs::confirm_moved(from, to, expected)` runs after every move:

- destination is a regular file inside the allowed roots,
- its size matches the fingerprint (and SHA-256 when it was a cross-drive copy, already done today),
- the source path no longer exists.

For trash: the source no longer exists (and on Windows/Linux the item is listed in the Trash where we can check). Only then does Rust send `Moved`/`Trashed`. A step that moved but fails verification is journaled as failed with the reason, and Pip shows the failure.

### 3.5 Batches don't wait for Pip

`run_plan` and `trash_items` become loops that emit `TaskProgress` after each verified step. Rust never waits for animation. If 200 files move in one second, the frontend gets 200 events and the visualizer decides how much to show (§5.3).

## 4. Pip's body: the asset

### 4.1 Honest position

A premium, original elephant must be modelled, sculpted, textured and rigged by a 3D artist in Blender. Code cannot produce it, and the current sphere Pip is a prototype. Until the model arrives, the code-built Pip is upgraded to expose the **same joint names** as the final rig (§4.3), so every controller is built and tested against the real interface and the swap is a file drop.

### 4.2 Art direction (brief for the artist)

- Original character. Not based on any existing film, game or toy elephant.
- Stylized realism: believable elephant anatomy and proportions (slightly enlarged head and eyes for warmth), soft skin with fine wrinkle normal detail, not plastic, not cartoon-flat.
- Palette continuous with today's Pip (cool blue-grey skin, warm pink inner ears) so the brand carries over.
- Readable at 160 px tall (companion window) and at 500 px (main window).

### 4.3 Rig contract (names the code depends on)

| Group | Bones | Notes |
|---|---|---|
| Root / body | `root`, `hips`, `spine_01..03`, `chest` | Breathing via spine scale/rotation. |
| Head | `neck`, `head`, `jaw` | |
| Trunk | `trunk_01..trunk_08`, `trunk_tip` | 8 segments minimum for IK reach and curl. Tip has a "grip" pose. |
| Ears | `ear_L_01..03`, `ear_R_01..03` | Independent. |
| Eyes | `eye_L`, `eye_R` | Rotation-driven gaze. |
| Lids | blendshapes `blink_L`, `blink_R`, `squint_L/R` | |
| Legs | `leg_FL_01..03`, `leg_FR_..`, `leg_BL_..`, `leg_BR_..` | Stepping and weight shift. |
| Tail | `tail_01..04` | |
| Face blendshapes | `smile`, `worry`, `surprise`, `brow_up_L/R`, `brow_down_L/R`, visemes `AA`, `EE`, `OH`, `MM`, `FV` | Visemes needed only for voice (release 2). |

Clips (authored in Blender, root motion off): `Idle_Breathe`, `Idle_WeightShift`, `Think`, `Work_Focus`, `Reach`, `Grip`, `Carry`, `Place`, `Celebrate`, `Alert`, `Wait_Ask`, `Sad_Small` (failure), `Wave`, `Step_L`, `Step_R`.

Budgets: ≤ 30k triangles, ≤ 70 bones, textures 2048² base colour + normal + roughness (1024² in battery saver), GLB ≤ 8 MB. Exported without Draco/Meshopt, or with the decoder files bundled in the app (CSP only allows `'self'`).

## 5. Pip's body: the code (`src/pip/`)

### 5.1 Modules

| Module | Job | Pure / testable? |
|---|---|---|
| `PipBehaviorDirector` | `(taskEvents, settings, now) → PipIntent`. Decides posture, gesture, gaze target, expression, and whether to speak. Enforces "no celebration without `TaskVerified`". Rate-limits interruptions. | Pure reducer, Vitest. |
| `PipAnimationController` | Plays base clips with cross-fades and layers the procedural controllers on top. | Thin; tested through the director. |
| `PipGestureLibrary` | Named gestures (reach, point, hold, place, celebrate, shrug) as sequences of clip + IK targets + durations. | Data + small tests. |
| `PipExpressionController` | Blendshape weights for blink, smile, worry; randomised blink timing. | Pure timing functions tested. |
| `PipGazeController` | Eye and head look-at with limits; saccades; looks at the user (camera) when asking. | Math tested. |
| `PipBodyController` | Breathing, weight shift, ear sway, tail. Low-cost procedural layer. | |
| `PipTrunkIK` | CCD IK over the `trunk_*` chain (three.js `CCDIKSolver` already exists) so the tip reaches a world point: a file card, a portal, a warning. | Reach targets tested. |
| `PipTaskVisualizer` | File cards, folder portals, duplicate links, storage meter, warnings. Each object keyed by a real backend ID. | Layout logic tested. |
| `PipInteractionController` | Click, hover, drag on Pip; sends `UserInteraction` for presentation only. | |
| `PipAccessibilitySettings` | Animation level, reduced motion, size, sound, voice, floating mode. Reads `prefers-reduced-motion` as the default. | Tested. |
| `PipRig` adapter | Maps both the artist GLB and the code-built stand-in to the same joint interface. | |

### 5.2 Behaviour mapping (director rules, abridged)

| Backend state | Body | Face / gaze | Speaks? |
|---|---|---|---|
| `IDLE` | breathe, weight shift, ear sway, small trunk sway | blink, occasional glance around | no |
| `OBSERVING` (new download) | ears forward, small head turn toward the card that appeared | look at card | only if quiet mode off and not in focus mode |
| `UNDERSTANDING` / `PLANNING` | head tilt, trunk to chin | eyes up | "Let me think…" once, not repeated |
| `AWAITING_APPROVAL` | `Wait_Ask` pose, trunk open toward the panel | look at user | one short line; no nagging; no repeat for 10 min |
| `WORKING` | `Work_Focus`; reach/carry only for steps with events | look at current card | no |
| `VERIFYING` | holds the card above the portal | look at portal | no |
| `SUCCEEDED` (after `TaskVerified`) | `Celebrate` (scaled by animation level) | smile | "Done. I checked every file." |
| `FAILED` | `Sad_Small`, puts card back | worry | plain reason from Rust |
| `CANCELLED` | puts cards back, neutral | | no |
| `RECOVERING` | carries cards back out of portals | focused | "Putting things back." |
| `SystemWarning` | `Alert`, head turns toward the warning, ears out; never a jump-scare | concerned, not afraid | the warning text |

### 5.3 The trunk interaction engine

For a file-into-folder step:

1. `ApprovalGranted` → cards for approved items line up; portals for their target folders appear.
2. `TaskStarted` → Pip looks at the first card.
3. `TaskProgress { outcome: Moved }` for item N → Pip reaches (IK), grips, carries card N to its portal and places it. The card shows a check mark only now, because the event already includes verification.
4. `TaskProgress { outcome: Failed }` → Pip returns the card to the line, card shows the reason.
5. `TaskVerified` + `TaskSucceeded` → celebrate.

Honesty rules:

- Animation **follows** events; it is a replay of confirmed results, typically 0.2–2 s behind real time. It never runs ahead.
- At most the first 3 steps get a full carry; the rest move as a quick stream into the portals, then a "+47 more" counter. A 200-file plan never takes longer because of Pip.
- Reduced motion: cards fade from list to folder, no carrying.

Duplicates: two cards side by side, Pip's eyes go between them, a line connects them, the copy the engine recommends keeping gets a "keep" badge. Pip does not choose which copy to remove; the user does, as today.

Storage: a meter shows *measured* reclaimable bytes from the scan; after trash, it shows bytes moved to Trash and says the space returns when Trash is emptied (today's honest wording).

## 6. Desktop presence

### 6.1 Two windows

- `main`: today's app window, unchanged in role. All approvals happen here.
- `pip` (new, opt-in): small transparent, frameless, `skipTaskbar`, optional always-on-top window that shows Pip and a speech bubble. Clicking Pip opens `main`.

### 6.2 Security of the Pip window

New capability file `src-tauri/capabilities/pip.json` for window `pip` only, with **no file or system commands**: it may listen to `pip://task` events, call `show_main`, `save_pip_position`, and read Pip settings. The main window keeps its current capability. Tested by asserting the command list in the generated schema.

### 6.3 Behaviour

| Feature | Approach | Release |
|---|---|---|
| Transparent, frameless, always-on-top | Tauri window options; Mac needs `macOSPrivateApi: true` (blocks the Mac App Store, fine for direct download) | 1 |
| Drag, remember position per monitor, clamp to visible screen | `data-tauri-drag-region` + store position in the existing settings file | 1 |
| Hide/show, quiet mode, focus mode, off switch | tray menu + settings; quiet = no speech, no motion beyond breathing | 1 |
| Pause when Tidyelp is idle and Pip window hidden | existing `frameloop="never"` logic | 1 |
| Move aside on hover (so it never covers what you need) | when cursor enters Pip's rect while user is dragging something or for >1.5 s, slide to nearest corner | 1 |
| Hide during fullscreen apps and presentations | Windows: `SHQueryUserNotificationState`. Mac/Linux: needs a spike; until then, a manual "hide for 1 hour" | 1 (Windows), 2 (others) |
| Click-through on transparent pixels | Tauri only supports whole-window ignore; per-pixel needs a plugin and is fragile. v1 keeps the window tight around Pip instead. | 2 (spike) |
| Walking around the desktop | Not planned. Pip may take a few steps within its own window. | Not in scope |

## 7. Perception and privacy

Pip perceives only:

- Tidyelp's own task events,
- the Downloads watcher (file names, sizes, completion; contents only through the existing local extractors, never stored),
- the user's direct interaction with Pip,
- one boolean per OS: "a fullscreen app or presentation is active".

Pip does **not** read other apps' windows, screen pixels, keystrokes, clipboard or browser history. This is written into the settings screen in plain words.

## 8. Brain integration

The existing boundary stays: the model returns typed JSON (`brain::Intent`, `planner::RawPlan`), Rust validates it, unknown or unsafe items are dropped. New for Pip:

- The model may suggest an **animation intent** only from a closed list (`think`, `explain`, `point_at_panel`), and only for speech. Animations that imply results (celebrate, place) come exclusively from task events.
- Uncertainty: plan steps from the model carry Rust-side confidence (does it match a rule? a known category?). Low-confidence steps are shown with a "not sure" badge and Pip says so.

## 9. Voice (release 2)

- Push-to-talk only; no background listening; mic indicator on while held.
- TTS: Web Speech `speechSynthesis` where the webview supports it (to verify on WebView2, WKWebView, WebKitGTK); otherwise text only.
- STT: local whisper.cpp model, downloaded only when the user turns voice on; cloud STT only if the user chose cloud AI and agreed.
- Mouth: viseme blendshapes from word timing (`boundary` events); simple open/close fallback.
- Interruptible: any click or key stops speech.

## 10. Memory Garden (release 2)

A view over data that already exists (`facts`, `rules` tables): each rule is a plant labelled in words ("PDF invoices → Bills"). Tap to edit or delete through the existing commands. No new data is collected; document contents are never stored as memories (already enforced by `brain::safe_to_remember`).

## 11. Performance and accessibility

- Frame budget: render only when visible; 30 fps while working, 12 fps resting (exists), pause entirely when hidden or in battery saver with no task.
- Animation levels: `full`, `reduced` (no carrying, no bouncing, fades), `minimal` (static pose + blink). Default follows `prefers-reduced-motion`.
- Size slider for the Pip window; sound off; voice off; floating mode off.
- Targets to measure, not claims: idle Pip window < 2% CPU and no discrete GPU wake on a mid-range laptop. Measured in M8.

## 12. What we reuse vs replace

| Keep as is | Change | New |
|---|---|---|
| `core/*` engine, journal, undo, planner validation, CSP, tray, R3F stage, power saving, memory UI | `run_plan` / `trash_items` / `apply_fix` emit per-step events; `App.tsx` stops calling `setMood` directly; `Pip.tsx` split into modules | `core/tasks.rs`, `safefs::confirm_moved`, `src/pip/*` controllers, `pip` window + capability, artist GLB |
