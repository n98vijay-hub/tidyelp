# Pip implementation roadmap

Companion to `PIP_ARCHITECTURE.md` and `PIP_FEATURE_GAP_ANALYSIS.md`. Each milestone is one or more small PRs. Each PR must pass the existing gates before merge: `cargo test`, `cargo clippy -D warnings`, `npm test`, `npm run build`, desktop build on Windows/Mac/Linux CI, plus a desktop-harness check for anything visible.

Plan reviewed and approved by vijay on 10 December 2026.

## Where I push back on the brief

1. **"Realistic elephant" cannot come from code.** A premium character needs a 3D artist (model, sculpt, textures, rig, clips). I will write the brief and rig contract and build every controller against it, but the final look depends on commissioning that work. Until then the code-built Pip is labelled a prototype.
2. **Carrying every file would be theatre, and slow.** Real moves take milliseconds. Pip replays confirmed results for the first few files and streams the rest. The engine never waits for animation.
3. **Walking around the desktop is a distraction risk.** It covers other apps, needs constant repositioning, and adds little. Pip stays in its own small window and takes a few steps inside it.
4. **Voice and the Memory Garden are release 2.** They are nice, but neither makes Tidyelp more trustworthy. Task events, verification and the companion window do.
5. **Perception stays narrow on purpose.** No screen reading or app watching. That is a selling point for a $5–8/month privacy-first product, not a gap.

## Release plan

| Release | Milestones | What a user gets |
|---|---|---|
| **Pip 1.0** (ships with Tidyelp beta) | M1–M5, M6 core, M8 | Pip reacts to real task progress, reaches/carries/places confirmed files, honest failures, verified success, optional floating Pip window, reduced motion, battery saver. Uses the artist model if delivered, otherwise the upgraded stand-in. |
| **Pip 1.x** | M6 extras | Fullscreen awareness on Mac/Linux, click-through spike, more plan step types with their own gestures. |
| **Pip 2.0** | M7, Memory Garden | Push-to-talk, speech, lip sync, Memory Garden. |

## Milestones

### M1. Audit and architecture (this PR)

- Files: `docs/pip/PIP_ARCHITECTURE.md`, `docs/pip/PIP_FEATURE_GAP_ANALYSIS.md`, `docs/pip/PIP_IMPLEMENTATION_ROADMAP.md`.
- Exit: vijay approves or changes the plan.

### M2. Task events and verification in Rust (the foundation)

Status: done. Engine part PR 13, app part PR 14. `apply_fix` (temp-file cleanup) does not send events yet: its files have no scan IDs.

Done first because every visible feature depends on it.

- Create `core/src/tasks.rs`: `TaskId`, `TaskState`, `TaskEvent`, pure `next()` transition function, `EventSink` trait, approval IDs bound to step lists.
- Add `safefs::confirm_moved` and a trash post-check; call them in `actions::file_item_in` and `trash_items`.
- Change `run_plan`, `trash_items`, `apply_fix`, `file_item` in `src-tauri/src/lib.rs` to emit `pip://task` events per verified step. Return values stay the same so the current UI keeps working.
- Tests: every state x event pair; approval with a foreign step ID is refused; approval reuse is refused; a move whose destination vanishes is reported as `Failed`, not `Moved`; events arrive in order with the right IDs (in-memory sink).
- Risk: touches `lib.rs`, which PR 10 also changes. Start after PR 10 merges.

### M3. Behaviour director and rig interface (no new visuals yet)

Status: director, new poses on the stand-in, Calm motion setting and plan cancel are in the M3 PR. The rig interface (`PipRig`) moves to M4 with the jointed stand-in.

- Create `src/pip/director.ts` (`PipBehaviorDirector`), `src/pip/taskStore.ts`, `src/pip/settings.ts` (`PipAccessibilitySettings`), `src/pip/rig.ts` (`PipRig` joint interface).
- Subscribe to `pip://task` in `api.ts`; replace the ~12 hand-written `setMood` calls in `App.tsx` with director output.
- Tests (Vitest): no `celebrate` intent without `TaskVerified`; failure maps to `sad_small`; approval maps to `wait_ask` and does not repeat speech within 10 min; quiet mode suppresses speech; reduced motion removes carry and bounce; unknown events are ignored.
- Visible result: same Pip, but its moods are driven by real events, plus new thinking, waiting, warning and failure poses on the stand-in.

### M4. Rigged stand-in and animation controller

Status: done (prototype), PR 17. `src/pip/rig.ts` (joint names, `findRig` warns about missing joints on the artist model) and `src/pip/controllers.ts` (8-joint CCD trunk reach written for our chain instead of three.js `CCDIKSolver`, which needs a skinned mesh; clamped gaze; irregular blinks). Ears are one joint each and there are no blendshapes yet; those come with the artist model.

- Rebuild the code Pip as jointed groups matching the rig contract (8-segment trunk, 3-bone ears, eyes, lids, jaw, tail, legs) so controllers work before the artist model exists. Still labelled a prototype.
- Create `PipAnimationController`, `PipGestureLibrary`, `PipExpressionController`, `PipGazeController`, `PipBodyController`, `PipTrunkIK` (three.js `CCDIKSolver`).
- `ArtistPip` uses the same controllers through `PipRig` when `public/models/pip.glb` exists; missing bones fall back gracefully and are logged.
- Tests: IK reaches targets within tolerance and respects joint limits; blink timing never repeats on a fixed beat; gaze clamps; a GLB with missing bones still renders (fixture).
- Parallel, outside code: vijay commissions the artist using architecture §4. I can prepare the brief as a separate doc.

### M5. Trunk interaction and task visualizer

Status: done for file moves and trash, PR 18. `src/pip/visualizer.ts` (cards keyed by approved item IDs, replay queue, "done" messages held until the replay catches up), `src/pip/gestures.ts` (carry, stream, return), `src/pip/TaskBoard.tsx` (cards and folder portals over the stage). Checked in the Linux harness with a real 12-file plan. Not done yet: duplicate links and the storage meter; undo that partly fails keeps the cards where they are, because the engine reports only counts.

- Create `PipTaskVisualizer` (file cards, folder portals, duplicate links, storage meter, warning marker) keyed by backend IDs.
- Wire the choreography in architecture §5.3 for filing, plan runs, duplicates and storage cleanup, plus undo (cards carried back out).
- Tests: cards exist only for IDs from events; a `Failed` step never shows a check mark; with 200 events, at most 3 full carries and the total animation time is bounded; cancelling mid-way puts unprocessed cards back.
- Harness: run a real plan in the Linux desktop harness and capture frames to confirm order (card placed after its event).

### M6. Desktop companion window

Status: core done, PR 19. Off by default; turned on in "Pip on your desktop" settings. Every app command now needs a permission (`build.rs` app manifest), and `capabilities/pip.json` gives the Pip window only event listening, dragging, open Tidyelp, hide for an hour and read its own options (a Rust test checks this). Drag with position saved per monitor and pulled back on screen, click to open Tidyelp, hide for 1 hour (button, tray, survives restart), keep-on-top and quiet options, speech bubble from engine events. PR 20 added: stepping to the other side of the screen when the cursor rests on Pip for 2 seconds (not saved as the user's spot), hiding during fullscreen apps and presentations on Windows (`SHQueryUserNotificationState`, polled every 2 s), and a one-time "Pip on your desktop?" offer in the main window. Mac and Linux have no fullscreen detection yet; "hide for 1 hour" covers them. Transparency can't be checked in the Xvfb harness (no compositor); needs a look on real Windows and Mac.

- New `pip` window (transparent, frameless, skipTaskbar, opt-in always-on-top), `src/pipWindow.tsx`, `capabilities/pip.json` with no file commands.
- Drag, position memory per monitor, clamp on monitor change, hide/show from tray, quiet mode, focus mode, off switch (default: off until the user turns it on in onboarding).
- Move aside when the cursor lingers over Pip.
- Fullscreen/presentation awareness: Windows first (`SHQueryUserNotificationState`); Mac and Linux after a spike; manual "hide for 1 hour" everywhere.
- Tests: capability file grants no file commands (schema check); position is clamped onto a visible monitor; window is hidden when a fullscreen signal is on; the Pip window never renders while hidden.
- Known limits to verify on real hardware: Mac transparency with `macOSPrivateApi`, Linux transparency depends on the compositor, Xvfb harness cannot test transparency.

### M7. Voice (release 2)

- Push-to-talk button and hotkey, TTS where the webview supports it, local whisper.cpp STT downloaded only on opt-in, viseme mouth, interrupt on click/key.
- Tests: microphone is never opened without the button held; speech stops on interrupt; voice off means no audio API calls.
- Requires: Mac `NSMicrophoneUsageDescription`, Windows mic permission prompt, model download size disclosed.

### M8. Performance, accessibility, docs

Status: partly done, PR 21. Battery saver (automatic on Windows and Linux at 30% or less on battery; manual on Mac), keyboard access to the desktop Pip, 3D canvases hidden from screen readers so the bubble and cards are what's read, README status table. Still to do: measure idle CPU/GPU on real laptops and set budgets; test with Narrator and VoiceOver.

- Measure idle CPU/GPU for the main and Pip windows on Windows and Mac laptops; set budgets from measurements, not guesses.
- Battery saver: drop to minimal animation when on battery below a threshold (user setting).
- Keyboard access to every Pip action; screen-reader text for every speech bubble and card.
- Update README with a status table using the same five words (implemented, partial, prototype, planned, not supported).

## Feature scorecard (innovation requirement)

| Feature | Problem it solves | Why it's different | Feasible? | Needs | How to test | Release |
|---|---|---|---|---|---|---|
| Event-driven body language | Mascots that act happy regardless of what happened | Body is a live view of verified backend state | Yes | M2, M3 | Director unit tests | 1.0 |
| Trunk replays confirmed file moves | Users can't see what an AI did to their files | Physical, observable record of real actions, with undo carrying them back | Yes | M2, M4, M5 | Visualizer tests + harness frames | 1.0 |
| Visible verification step | AI tools claim success without checking | Pip holds the card at the portal until Rust confirms | Yes | M2 | Rust post-check tests | 1.0 |
| Honest failure pose | Silent failures | Pip returns the card and gives the engine's reason | Yes | M3 | Director tests | 1.0 |
| Respectful floating Pip | Desktop pets are distracting | Opt-in, small, moves aside, hides for fullscreen, quiet/focus modes | Mostly (fullscreen detection per OS) | M6 | Window tests + manual | 1.0 / 1.x |
| Uncertainty shown on plans | AI plans look equally confident | "Not sure" badge and Pip says so | Yes | planner confidence | Unit tests | 1.0 |
| Memory Garden | Preference learning is invisible | Learned rules are visible, editable objects | Yes | existing tables | UI tests | 2.0 |
| Push-to-talk voice | Typing is slow for quick asks | Local-first speech, never always-on | Yes, with size cost | M7 | Mic-gating tests | 2.0 |
| Walking around the desktop | — | — | Possible but harmful | — | — | Not planned |

## Decisions (approved by vijay, 10 December 2026)

1. Order approved: Rust task events and verification first, visuals after.
2. Commission a 3D artist now for the original Pip model. Brief: `PIP_ARTIST_BRIEF.md`.
3. The floating Pip window is **off by default** and offered during onboarding.
4. Voice and the Memory Garden are release 2.
