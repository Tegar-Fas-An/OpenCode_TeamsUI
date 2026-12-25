# OpenCode TeamsUI

Desktop UI for monitoring and controlling OpenCode sessions and agent teams. Built with **Tauri 2 (Rust)** backend + **React + Vite + TypeScript** frontend.

## What it does

V1 scope — simple connectivity test between OpenCode desktop and this app:

- List OpenCode sessions in a left sidebar
- Select a session to view it
- Send messages/prompts to a selected session via `POST /api/session/{id}/prompt`
- Shows connection status and errors on screen

## Tech stack

| Layer | Tool |
|-------|------|
| Backend | Rust + Tauri 2 |
| Frontend | React + Vite + TypeScript |
| Styling | Plain CSS |
| HTTP client (Rust) | reqwest |
| IPC | Tauri `invoke` |

## Prerequisites

- OpenCode desktop service running locally on `http://127.0.0.1:28894`
- Node.js + npm installed
- Rust toolchain installed (`stable-x86_64-pc-windows-gnu` + `rust-lld.exe`)
- Tauri CLI installed (`cargo install tauri-cli --version 2.0.0`)

## Setup

```powershell
# 1. Install npm dependencies
npm install

# 2. Run in dev mode (Vite dev server + Tauri Rust backend)
# The RUSTFLAGS env var is needed for the MinGW linker on Windows
$env:RUSTFLAGS="-Clinker=rust-lld.exe -Clink-arg=-LD:\AI_Tech\workspace\OpenCode_TeamsUI\OpenCode_TeamsUI\mingw-libs"
cargo tauri dev
```

## Project structure

```
OpenCode_TeamsUI/
├── index.html              # Vite entry HTML (root)
├── package.json            # Frontend scripts & deps
├── vite.config.ts          # Vite config
├── src/
│   ├── main.tsx            # React entry point
│   ├── App.tsx             # Main UI (sidebar + send box)
│   ├── style.css           # Custom CSS
│   └── tsconfig.json       # TypeScript config
├── src-tauri/
│   ├── Cargo.toml          # Rust dependencies
│   ├── build.rs            # Tauri build script
│   ├── tauri.conf.json     # Tauri config
│   ├── icons/icon.ico      # App icon
│   └── src/main.rs         # Tauri commands (get_sessions, send_prompt)
├── mingw-libs/             # Local MinGW import libs for linker fix (not committed)
├── .gitignore
└── README.md
```

## Auth

Connects to OpenCode with **HTTP Basic auth**: username `opencode`, password from `C:\Users\<you>\.local\state\opencode\service.json`.

Currently hardcoded in `App.tsx` — move it to Rust (read from `service.json`) in a later version.

## License

MIT
