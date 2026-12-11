# Tidyelp

Tidyelp is a desktop app for Windows and Mac with a friendly 3D elephant named **Pip**. Pip keeps your computer tidy, fast and safe, talks with you, and learns how you like things done.

![Pip in the first build](docs/pip-preview.png)

## What works in this first build

- **Tidy my downloads:** Pip looks at every file in Downloads and suggests a folder inside Documents. Nothing moves until you click Approve, and "Change folder" lets you pick another folder inside Documents. If Documents syncs to OneDrive, iCloud, Dropbox or Google Drive, Pip says so, and files that look private go to a `Tidyelp Private` folder in your home folder instead.
- **Reading documents:** Pip reads the text of plain-text, Word (.docx) and PDF files on this computer to tell what they are (a W-2 named `scan0001.pdf` goes to Finance/Taxes). The text is used once and never stored or sent. Files over 25 MB, PDFs past page 5, and anything that takes over 5 seconds are skipped, and a broken file can't crash the app.
- **Private documents:** files that look like they hold a Social Security number or mention an ID document are flagged and always go to a private folder, whatever your rules say. Images are judged by name.
- **Your filing rules:** rules like ".stl files go to Documents/Hobbies/3D" or "names with invoice go to Bills", which you can add and delete. When you pick the same folder twice for one type of file, Pip offers to make a rule; it only exists if you say yes.
- **New downloads:** while Tidyelp runs, Pip notices finished downloads every 10 seconds and tells you where it would file them. It never moves them on its own. Alerts pause during quiet hours (10 PM to 8 AM by default) and can be paused for an hour from the tray.
- **Download Guardian:** warns about a new download named like a document but actually a program (`invoice.pdf.exe`), a program with a document's name (a `.pdf` that starts like a Windows program), hidden characters that disguise a name, programs and installers, and Office files that can carry macros. These are warning signs, not virus detections; "Check with antivirus" asks Defender or ClamAV about that file.
- **Tray and start at login:** closing the window keeps Pip in the tray or menu bar (Quit is in its menu). Start at login is off until you turn it on. On Linux desktops without the appindicator library, there's no tray and closing the window quits.
- **Free space over time:** Pip records free space once a day on this computer and shows the trend.
- **Looking ahead:** read-only. With at least 7 daily readings and a steady drop, Pip estimates when the main disk could fill up (and says it's an estimate). While Tidyelp runs it notes each app's memory every 10 minutes, in memory only, and after an hour names apps whose memory keeps climbing. It lists what starts at login (Windows Run keys and Startup folder, Mac launch agents, Linux autostart) with a button to the system settings page; Pip never turns these on or off. On Windows and Mac it counts which apps crashed this week, from report names and dates only, never their contents.
- **Check my computer:** disk space, memory and processor use, the heaviest apps, and a health score.
- **Free up space:** finds exact duplicate files, installers older than 30 days in Downloads, and the biggest files. You tick each file and pick which copy of a duplicate to keep; Pip never trashes the last copy. Cloud files that aren't downloaded are skipped, so checking doesn't download them. Cleanup goes to the system Trash, so the space comes back when you empty it.
- **History and undo:** every move and trash is saved in a local database and listed under "What Pip did", even after a restart. Undo puts a moved file back. Undo of a trashed file restores it on Windows and Linux; on a Mac, Pip tells you to use Put Back in the Trash.
- **Fix problems:** spots a nearly full disk, memory pressure and piles of old temporary files, and fixes what it can after you say yes.
- **Scan for viruses:** checks this week's downloads with Microsoft Defender (Windows) or ClamAV (Mac, Linux). Pip reports, it never deletes.
- **Morning update:** a desktop notification each morning (8:00 by default, changeable) with files to sort, free space and anything to look at, while the app is open. If the computer was asleep, it arrives when it wakes up.
- **Make a plan:** Pip proposes a plan for everything in Downloads, from its own suggestions or, with Ollama, from a goal in your words ("put everything from my Goa trip together"). The AI sees only file names, types and Pip's suggested folders, never contents, and private files are left out completely. The only thing a plan can do is file a file into a folder inside Documents; steps naming unknown files or unsafe folders are dropped and listed. You see every step grouped by folder, untick what you don't want, and the rest runs with the same checks and journal as single filings. "Undo the whole plan" puts it all back. Plans don't teach Pip filing rules.
- **Pip knows what's going on:** Pip's greeting uses real measurements only, such as how much was downloaded this week and how free space changed since last week. With no data, Pip says nothing about it.
- **Pip's AI:** if [Ollama](https://ollama.com) is installed (`ollama pull llama3.2`), Pip chats with a local AI model: nothing leaves the computer, answers are limited to Pip's own jobs, and identity numbers are never remembered. Without it, Pip uses built-in rules.
- **Talk to Pip:** simple commands like "my laptop is slow" or "call me Sam".
- **What Pip knows:** your name and the preferences Pip learned are listed, editable and deletable, with a "Forget everything" button. Pip refuses to remember numbers, emails and passwords.
- **3D Pip:** breathing, blinking, ear flaps, trunk moves, and different motion while working, talking and celebrating. Graphics are automatic by default (Pip slows down on a low battery where the computer reports it), Pip slows to 12 frames a second after 20 seconds of resting, and stops drawing when the window is hidden.

Coming next: a background helper with quiet hours, a download safety guard, PDF and Word reading, and editable sorting rules. Later: Pip planning bigger cleanups for you to approve, and system fixes with a restore point.

## Pip's body and desktop presence

Status words: **Implemented** (built and tested), **Partially implemented** (works, with gaps listed), **Prototype** (works but not the final quality), **Planned**, **Not supported**.

| Feature | Status | Notes |
|---|---|---|
| Task events from the engine (`pip://task`) | Implemented | Filing, plans, cleanup and undo report each step after it's checked on disk. Temp-file cleanup doesn't report steps yet. |
| Poses that follow real events | Implemented | No celebration until the engine has verified the result. |
| Pip's 3D body | Prototype | Built in code with the same joint names as the artist rig. The final model comes from a 3D artist ([brief](docs/pip/PIP_ARTIST_BRIEF.md)). |
| Natural blinks, eye gaze, trunk reach | Implemented | On the stand-in; the artist model plugs into the same joints. |
| File cards carried into folders | Partially implemented | Moves and trash. Duplicate links and a storage meter are planned. |
| Desk scene | Implemented | Inbox, shelf of the real destination folders, paper carried by the trunk on a spring. A folder appears as "new" only when the engine made it. |
| Autopilot | Implemented | Off unless you tick "Let Pip do this automatically" on a rule. Waits a minute, never moves private files, programs or files with warning signs, at most 50 moves a day, pause switch, Undo. A file you undo is never re-filed. |
| Desktop Pip window | Partially implemented | Off by default. No file permissions, drag, click to open, hide for 1 hour, steps aside, hides for fullscreen apps on Windows. Mac and Linux have no fullscreen detection yet. Transparency needs checking on real Windows and Mac. |
| Calm motion | Implemented | Follows the system's reduced-motion setting until you choose. |
| Battery saver | Partially implemented | "Automatic" slows Pip on battery at 30% or less on Windows and Linux. On a Mac, pick "Battery saver" yourself. |
| Keyboard and screen readers | Partially implemented | Every action is a button; speech bubbles and file cards are read out. Not yet tested with a screen reader on Windows or Mac. |
| Idle CPU and GPU budgets | Planned | Needs measuring on real Windows and Mac laptops. |
| Voice (push to talk) | Planned | Release 2. |
| Memory Garden | Planned | Release 2. |
| Walking around the desktop | Not supported | By design: Pip stays in its window. |

### The artist model

Put the artist's model at `public/models/pip.glb` and the app uses it automatically. It must use the joint names and animation clips in [the artist brief](docs/pip/PIP_ARTIST_BRIEF.md); the app lists any missing joints in the developer console. Export it without Draco or Meshopt compression: the app blocks the decoders those need from the internet.

## How the code is laid out

| Folder | What it is |
|---|---|
| `core/` | Tidyelp's engine in Rust: file sorting, private data detection, computer health. No UI code, fully tested. |
| `src-tauri/` | The desktop app shell (Tauri 2). Exposes the engine to the UI. |
| `src/` | The interface in React, and Pip in 3D (`src/pip/`, three.js). |
| `site/` | The Tidyelp website, deployed on Vercel (`npm run build:site`). |

## Running it

You need [Node.js](https://nodejs.org) 20+ and [Rust](https://rustup.rs). On Linux, also the [Tauri system packages](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev     # the desktop app
npm run dev           # the interface in a browser, with sample data
cargo test --manifest-path core/Cargo.toml   # engine tests
```

## Releasing

Pushing a version tag such as `v0.2.0` builds installers for Windows, Mac and Linux into a draft GitHub release. See [docs/RELEASING.md](docs/RELEASING.md), including the signing secrets.

## Safety rules

All file changes go through `core/src/safefs.rs` and `core/src/actions.rs`:

- Pip only moves files out of Downloads, and only after you approve.
- The app acts only on items its own scan found (by ID), never on paths sent from the window, and re-checks each file's size and modified time first. Duplicates are re-hashed before trashing.
- Files are never overwritten. A name clash becomes `name (2).ext`; the move refuses to replace a file even if one appears at the last moment.
- Moves to another drive copy, check the copy's SHA-256, and only then remove the original.
- Links, folders and Windows reparse points are left alone.
- Every action is written to the journal before it happens and completed after, so a crash is cleaned up on the next start.
- Filed items only go into folders inside Documents, or `Tidyelp Private` for private files when Documents syncs to the cloud.

The database (`tidyelp.db` in the app's data folder) stores file paths, sizes and Pip's memory. It never stores what's inside your files.

## Website waitlist

`api/waitlist.ts` saves signups to a private Vercel Blob store. It slows down repeat signups from one visitor in code, but that limit lives in one server's memory. For a hard limit, add a Vercel Firewall rule: path `/api/waitlist`, rate limit 5 requests per 10 minutes per IP, then deny.
