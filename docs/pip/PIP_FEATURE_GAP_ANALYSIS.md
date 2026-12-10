# Pip feature gap analysis

Audit of `main` at `c6989ae` (Phase 3 merged), 10 December 2026. Nothing in this document is a promise; it describes what the code does today and what is missing for the "Embodied Desktop AI" goal.

Status words, used strictly:

- **Implemented**: in `main`, covered by tests or checked in the desktop harness.
- **Partial**: some of it is in `main`, the rest is missing.
- **Prototype**: exists, but is a stand-in that should not ship as the final thing.
- **Planned**: designed in `PIP_ARCHITECTURE.md`, no code yet.
- **Not supported**: we will not build it, or the platform does not allow it safely.

## 1. What exists today

### 1.1 The engine (Rust, `core/`)

This is the strongest part of Tidyelp and it is the foundation Pip's "hands" must use. Nothing here should be rewritten.

| Area | File | Status | Notes |
|---|---|---|---|
| Safe moves (no replace, fingerprint check, cross-drive copy + SHA-256) | `safefs.rs` | Implemented | Tested on Windows, Mac and Linux CI runners. |
| Action journal, undo, crash recovery, batch undo | `actions.rs`, `db.rs` | Implemented | Every move/trash is journaled before it happens. |
| Downloads scan and folder suggestions | `organizer.rs`, `extract.rs`, `sensitive.rs` | Implemented | Private files routed to `Tidyelp Private`. |
| Duplicates, old installers, big files | `storage.rs`, `actions.rs` | Implemented | Never trashes the last copy. |
| Problems and fixes | `problems.rs` | Partial | Temp-file cleanup only; other fixes are advice. |
| Virus check (Defender / ClamAV) | `antivirus.rs` | Implemented | Reports only. |
| Download Guardian risk signals | `guardian.rs` | Implemented | "Risk signal", never "threat". |
| New-download watcher (10 s poll) | `watch.rs` + `src-tauri` | Implemented | Emits `downloads-changed`, the only backend-to-UI event today. |
| Filing rules learned with consent | `rules.rs` | Implemented | Offered after two same choices, stored only on accept. |
| Bounded local AI (Ollama) | `brain.rs`, `planner.rs` | Implemented | AI can only return typed intents and "file item X into folder Y" steps, validated against scan IDs. Private files never reach the model. |
| Pip's greeting from measured data | `context.rs` | Implemented | No invented numbers. |

### 1.2 The app shell (`src-tauri/src/lib.rs`)

| Area | Status | Notes |
|---|---|---|
| One main window, 1200x800, normal frame | Implemented | No companion window exists. |
| Tray, start at login (off by default), single instance | Implemented | Linux tray only with appindicator. |
| Commands are request/response | Implemented | `run_plan` files every step in one call and returns a summary. There is no per-step progress, no task ID and no event stream. |
| Capability file | Implemented | Only `main` window; `core:default`, `opener`, `notification`. |
| Strict CSP, no remote scripts | Implemented | Draco/Meshopt decoders blocked (would need to be bundled locally). |

### 1.3 Pip (`src/pip/Pip.tsx`, `src/App.tsx`, `src/brain.ts`)

| Area | Status | Notes |
|---|---|---|
| 3D stage (React Three Fiber, studio lights, contact shadow) | Implemented | Good base; keep. |
| Loader for an artist model at `public/models/pip.glb` | Partial | Plays 4 clips (`Idle`, `Work`, `Happy`, `Talk`) with cross-fade. No bones are driven by code, so no gaze, trunk reach or layered gestures. No model exists (`public/models/` is empty). |
| Code-built Pip (spheres and capsules) | Prototype | Animated with sine waves. No skeleton, no eyelids, trunk is 5 rigid spheres. Must not be presented as the finished character. |
| Moods | Partial | Only `idle`, `work`, `happy`, `talk`. No thinking, warning, waiting, failed or verifying. |
| How moods are chosen | Partial | `App.tsx` calls `setMood` by hand in ~12 places and resets to idle on a timer. "Happy" is only set after the backend call returns OK, which is honest, but there is no single place that maps real task state to body language, and errors show "talk", not a failure pose. |
| Power saving | Implemented | Stops drawing when hidden; 12 fps after 20 s idle; `hd` / `low` quality. |
| Reduced motion | Not present | `prefers-reduced-motion` is ignored; no setting. |
| Speech | Partial | Text speech bubble only. No voice. |
| Rule-based intent matching | Implemented | `brain.ts`, with tests. |
| Memory (name, facts) viewable/editable/deletable | Implemented | Stored in SQLite; numbers/emails refused. |
| Pip tests | Not present | No tests touch `Pip.tsx` or mood logic. |

## 2. Gaps against the vision

### A. Brain

| Capability asked for | Today | Gap | Status |
|---|---|---|---|
| Understand requests | Rules + optional local model returning typed intents | Good enough for v1. Cloud model choice not built. | Partial |
| Understand current computer tasks | Knows only Tidyelp's own jobs and new downloads | By design. We will not read other apps' windows or keystrokes. | Partial (intended) |
| Plan multi-step workflows | File-into-folder plans only | Extend plan step types one at a time (trash duplicate, trash installer), each validated in Rust. | Partial |
| Remember approved preferences | Facts + filing rules | Already transparent and editable. | Implemented |
| Explain decisions | Plan shows reason per step | Pip should say "why" for each warning and suggestion consistently. | Partial |
| Understand progress and outcomes | Only end-of-call summaries | Needs task IDs and progress events from Rust. | Planned |

### B. Body

| Capability | Gap | Status |
|---|---|---|
| Premium original elephant model | None exists. Needs a 3D artist working from the spec in `PIP_ARCHITECTURE.md` §4. Cannot honestly be produced in code. | Planned (asset spec) |
| Rig: trunk chain, ears, eyes, lids, jaw, tail, legs | No skeleton anywhere. | Planned |
| Blendshapes (blink, smile, worry, visemes) | None. | Planned |
| Animation controller with layers (base clip + gaze + trunk IK + face) | Single clip cross-fade. | Planned |
| Thinking, warning, waiting, failure poses | Missing. | Planned |
| Walking | Not present. See pushback in roadmap: small steps inside Pip's own area only. | Planned (limited) |

### C. Perception

| Capability | Gap | Status |
|---|---|---|
| Know when a Tidyelp task starts, progresses, finishes | No task model or events. | Planned |
| Know when approval is needed | Implicit in UI panels only. | Planned |
| Respond to user interaction (click, hover, drag Pip) | Not present. | Planned |
| Notice fullscreen apps / presentations | Not present; needs per-OS code (Windows has an API; Mac and Linux need a spike). | Planned (needs spike) |
| Watch screen contents, other apps, keystrokes | Will not build. Privacy rule. | Not supported |

### D. Action

| Capability | Gap | Status |
|---|---|---|
| Organize, duplicates, downloads, storage, issues | Engine does these. | Implemented |
| Execute approved operations | Yes, through validated commands. | Implemented |
| Verify results | Moves succeed only if the OS rename/copy succeeds (copy is SHA-256 checked), but there is no explicit after-the-fact check that the destination exists and the source is gone. Trash has no post-check. | Partial |
| Report verification to Pip | Not present. | Planned |

### E. Desktop presence

| Capability | Gap | Status |
|---|---|---|
| Separate transparent, frameless Pip window | Not present. Tauri 2 supports `transparent`, `decorations: false`, `alwaysOnTop`, `skipTaskbar`. Mac needs `macOSPrivateApi: true` (fine for direct download, blocks Mac App Store). | Planned |
| Dragging, position memory, multi-monitor | Not present. `tauri-plugin-window-state` or own code. | Planned |
| Click-through | Tauri's `set_ignore_cursor_events` is whole-window only. Per-pixel click-through needs a plugin or polling the cursor; risky. v1 keeps the window small instead. | Planned (limited) |
| Quiet mode, focus mode, hide | Quiet hours exist for alerts only. | Partial |

### F. Voice

| Capability | Gap | Status |
|---|---|---|
| Text-to-speech | Not present. Web Speech `speechSynthesis` exists in WebView2 and WKWebView; WebKitGTK support is unreliable. Needs a check on each OS. | Planned (release 2) |
| Push-to-talk speech-to-text | Not present. Webview speech recognition is not dependable in Tauri; a local model (whisper.cpp) is the private option and adds tens of MB. | Planned (release 2) |
| Lip sync | No mouth rig. | Planned (release 2) |
| Always-listening microphone | Will not build. | Not supported |

### G. Memory Garden

The data already exists (facts and rules tables, with edit and delete). The garden is a new view over that data, not new collection. **Planned, release 2.**

## 3. Risks found during the audit

1. **Animation could become a second source of truth.** Today `App.tsx` sets moods by hand, so it is easy to show "happy" in the wrong place later. Fix: one director that maps backend events to body language (architecture §3).
2. **Batch actions have no progress.** `run_plan` and `trash_items` do all the work in one call. Pip cannot honestly "carry" file 3 of 10 because the UI does not know when file 3 moved. Fix: Rust emits per-step events with real IDs.
3. **A companion window widens the attack surface.** A second webview with the same permissions as the main window could call file commands. Fix: its own capability file with no file commands (architecture §6).
4. **Theatre slowing real work.** If animations wait for each file, a 200-file plan would take minutes. Fix: the backend never waits for animation; Pip animates the first few confirmed results and summarises the rest.
5. **Model files and CSP.** Draco/KTX2 decoders must be bundled under `'self'` or the model must be exported uncompressed. Size budget matters for the installer.
6. **Parallel work.** Phase 4 (PR 10) is changing `App.tsx`, `api.ts` and `src-tauri/src/lib.rs`. Pip milestones that touch those files should land after PR 10 merges.
