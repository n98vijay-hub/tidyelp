# Tidyelp

Tidyelp is a desktop app for Windows and Mac with a friendly 3D elephant named **Pip**. Pip keeps your computer tidy, fast and safe, talks with you, and learns how you like things done.

![Pip in the first build](docs/pip-preview.png)

## What works in this first build

- **Tidy my downloads:** Pip looks at every file in Downloads and suggests a folder inside Documents. Nothing moves until you click Approve, and **Undo** puts a file back.
- **Private documents:** files that look like they hold a Social Security number or an ID document are flagged and kept on this computer.
- **Check my computer:** disk space, memory and processor use, the heaviest apps, and a health score.
- **Free up space:** finds exact duplicate files, installers older than 30 days in Downloads, and the biggest files. Cleanup goes to the system Trash.
- **Fix problems:** spots a nearly full disk, memory pressure and piles of old temporary files, and fixes what it can after you say yes.
- **Scan for viruses:** checks this week's downloads with Microsoft Defender (Windows) or ClamAV (Mac, Linux). Pip reports, it never deletes.
- **Morning update:** a desktop notification each morning (8:00 by default, changeable) with files to sort, free space and anything to look at. If the computer was asleep, it arrives when it wakes up.
- **Pip's AI:** if [Ollama](https://ollama.com) is installed (`ollama pull llama3.2`), Pip chats with a local AI model: nothing leaves the computer, answers are limited to Pip's own jobs, and identity numbers are never remembered. Without it, Pip uses built-in rules.
- **Talk to Pip:** simple commands like "my laptop is slow" or "call me Sam". Pip remembers your preferences on this computer.
- **3D Pip:** breathing, blinking, ear flaps, trunk moves, and different motion while working, talking and celebrating. A **Battery saver** graphics mode is included, and Pip stops drawing when the window is hidden.

Coming next: system-level fixes with a restore point, and cloud AI through a Tidyelp account for people who turn it on.

## The HD Pip model

The Pip you see now is a stand-in built in code. The plan is a high-definition model made by a 3D artist. Put it at `public/models/pip.glb` with animation clips named `Idle`, `Work`, `Happy` and `Talk`, and the app uses it automatically.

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

- Pip only moves files out of Downloads, and only after you approve.
- Files are never overwritten. A name clash becomes `name (2).ext`.
- Filed items only go into folders inside Documents.
