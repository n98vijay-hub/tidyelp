# Tidyelp

Tidyelp is a desktop app for Windows and Mac with a friendly 3D elephant named **Pip**. Pip keeps your computer tidy, fast and safe, talks with you, and learns how you like things done.

![Pip in the first build](docs/pip-preview.png)

## What works in this first build

- **Tidy my downloads:** Pip looks at every file in Downloads and suggests a folder inside Documents. Nothing moves until you click Approve. If Documents syncs to OneDrive, iCloud, Dropbox or Google Drive, Pip says so, and files that look private go to a `Tidyelp Private` folder in your home folder instead.
- **Private documents:** files that look like they hold a Social Security number or mention an ID document are flagged. Only plain-text files are read; PDFs and images are judged by name.
- **Check my computer:** disk space, memory and processor use, the heaviest apps, and a health score.
- **Free up space:** finds exact duplicate files, installers older than 30 days in Downloads, and the biggest files. You tick each file and pick which copy of a duplicate to keep; Pip never trashes the last copy. Cloud files that aren't downloaded are skipped, so checking doesn't download them. Cleanup goes to the system Trash, so the space comes back when you empty it.
- **History and undo:** every move and trash is saved in a local database and listed under "What Pip did", even after a restart. Undo puts a moved file back. Undo of a trashed file restores it on Windows and Linux; on a Mac, Pip tells you to use Put Back in the Trash.
- **Fix problems:** spots a nearly full disk, memory pressure and piles of old temporary files, and fixes what it can after you say yes.
- **Scan for viruses:** checks this week's downloads with Microsoft Defender (Windows) or ClamAV (Mac, Linux). Pip reports, it never deletes.
- **Morning update:** a desktop notification each morning (8:00 by default, changeable) with files to sort, free space and anything to look at, while the app is open. If the computer was asleep, it arrives when it wakes up.
- **Pip's AI:** if [Ollama](https://ollama.com) is installed (`ollama pull llama3.2`), Pip chats with a local AI model: nothing leaves the computer, answers are limited to Pip's own jobs, and identity numbers are never remembered. Without it, Pip uses built-in rules.
- **Talk to Pip:** simple commands like "my laptop is slow" or "call me Sam".
- **What Pip knows:** your name and the preferences Pip learned are listed, editable and deletable, with a "Forget everything" button. Pip refuses to remember numbers, emails and passwords.
- **3D Pip:** breathing, blinking, ear flaps, trunk moves, and different motion while working, talking and celebrating. A **Battery saver** graphics mode is included, and Pip stops drawing when the window is hidden.

Coming next: a background helper with quiet hours, a download safety guard, PDF and Word reading, and editable sorting rules. Later: Pip planning bigger cleanups for you to approve, and system fixes with a restore point.

## The HD Pip model

The Pip you see now is a stand-in built in code. The plan is a high-definition model made by a 3D artist. Put it at `public/models/pip.glb` with animation clips named `Idle`, `Work`, `Happy` and `Talk`, and the app uses it automatically. Export it without Draco or Meshopt compression: the app blocks the decoders those need from the internet.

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
