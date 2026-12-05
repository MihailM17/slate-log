<div align="center">
  <img src="src/icon.png" alt="Slate Log icon" width="84" height="84" />
  <h1>SLATE LOG</h1>
  <p><strong>Offline-first scene &amp; take tracker for film sets.</strong></p>
  <p>Built with Rust &amp; Tauri v2 — ~5 MB installed, zero accounts, local SQLite.</p>

  <p>
    <a href="https://mihailm17.github.io/slate-log"><strong>Website &amp; Downloads</strong></a> ·
    <a href="https://github.com/MihailM17/slate-log/releases/latest"><strong>Latest Release</strong></a> ·
    <a href="CHANGELOG.md"><strong>Changelog</strong></a> ·
    <a href="https://github.com/MihailM17/slate-log/issues"><strong>Report a Bug</strong></a>
  </p>

  <p>
    <a href="https://github.com/MihailM17/slate-log/releases/latest"><img src="https://img.shields.io/github/v/release/MihailM17/slate-log?style=flat-square&color=b03f2e&label=release" alt="Latest release" /></a>
    <a href="https://github.com/MihailM17/slate-log/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/MihailM17/slate-log/build.yml?style=flat-square&label=build" alt="Build status" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/MihailM17/slate-log?style=flat-square&color=5c7d41" alt="MIT License" /></a>
    <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-2d2a26?style=flat-square" alt="Platforms" />
  </p>
</div>

<p align="center">
  <img src="docs/screenshots/02-logging.png" alt="Slate Log take logging workspace" width="100%" />
</p>

---

## Why Slate Log

Most script-supervisor tools are bloated web apps, iPad-only subscriptions, or spreadsheets that break on day three of a shoot. **Slate Log** runs natively off a local SQLite database on your laptop, logs takes in one tap or keystroke, syncs continuity stills from any crew phone over local WiFi, and exports clean deliverables straight to the edit.

## Features

- **Fast take logging:** One-tap `Bad` / `Maybe` / `Good` ratings, setups per scene, camera, lens presets (+ custom), `INT`/`EXT`, shoot day stepper, live or manual timecode, built-in stopwatch, camera + audio filenames with auto-increment (`C0004 → C0005`), quick-note chips, and freeform notes.
- **Background Set Mode (phone link):** Scan a QR once on set WiFi (or a phone's Personal Hotspot — no internet needed) to push continuity stills and quick takes live from any phone. Supports Add-to-Home-Screen PWA mode, auto-upload on snap, batch gallery uploads, live laptop ↔ phone scene sync, persistent shoot tokens, and multi-network IP switching.
- **Screenplay PDF & CSV import:** Point at a screenplay PDF (uses native macOS `PDFKit` + cross-platform fallbacks, supporting both English `INT./EXT.` and Cyrillic `ИНТ./ЕКСТ.` slugs & dayparts) or a CSV to auto-populate scenes and setups, with a paste/review fallback.
- **Continuity stills & wrap progress:** Per-scene thumbnail grid, lightbox with captions, contact sheet embedded in daily reports, and a per-day Wrap Progress board (`Not shot` / `Partial` / `Complete`).
- **Post-ready exports:** Multi-sheet **Excel** workbook (`All Takes`, `Good Selects`, `Days` stats), **EDL selects timeline** (DaVinci Resolve / Premiere / Avid), and printable **PDF daily reports** with contact sheets.
- **Customizable workspace:** Switch between **Compact** (2-column cockpit) and **Classic** (stacked) take-logger layouts, toggle between **Slate** and **Material 3** design systems, pick **Carbon / Daylight / Midnight / OLED** themes, and set custom accent colors.
- **Offline-first & safe:** Local SQLite database + persistent trash folder (`Ctrl/Cmd+Z` undo for deleted scenes and projects) + signed in-app auto-updater with release notes and download progress.

## Screenshots

| Project picker | Logged takes |
|---|---|
| ![Project picker](docs/screenshots/03-home.png) | ![Takes table](docs/screenshots/05-table.png) |

| Daily report (print / PDF) | Excel export |
|---|---|
| ![Daily report](docs/screenshots/01-report.png) | ![Excel sheets](docs/screenshots/06-excel.png) |

## Download

Grab the latest installers from **[GitHub Releases](https://github.com/MihailM17/slate-log/releases/latest)** or the **[website](https://mihailm17.github.io/slate-log)**:

| Platform | Installer |
|---|---|
| macOS (Apple Silicon — M1/M2/M3/M4) | `Slate.Log_X.Y.Z_aarch64.dmg` |
| macOS (Intel) | `Slate.Log_X.Y.Z_x64.dmg` |
| Windows 10/11 (x64) | `Slate.Log_X.Y.Z_x64-setup.exe` |
| Linux (Debian / Ubuntu / etc.) | `slate-log_X.Y.Z_amd64.AppImage` or `.deb` |

> **First launch on macOS:** Slate Log is not Apple-notarized yet. Right-click the app → **Open** → **Open** once; after that it launches normally with a double-click.
>
> **First run on Windows:** If SmartScreen appears, click **More info → Run anyway**, and allow Slate Log through the Windows Firewall prompt so phones on set WiFi can reach Set Mode.

## Keyboard Shortcuts

Every shortcut is remappable in **Settings → Shortcuts**:

| Key | Action |
|---|---|
| `Space` | Log take |
| `G` / `M` / `B` | Set rating to Good / Maybe / Bad |
| `↑` / `↓` | Previous / next scene |
| `N` | New scene |
| `Ctrl/Cmd + Z` | Undo last deleted scene or project |
| `Enter` / `Esc` | Submit / close active dialog |

## Development

Requires **Node.js 22+**, **Rust (stable)**, and **Python 3** (for the no-cache local dev server).

```zsh
# Install JS dependencies
npm install

# Launch the desktop app in dev mode (with live no-cache reload)
npm run tauri dev

# Run frontend unit tests (185 tests)
npm test

# Run Rust backend unit tests (18 tests)
cd src-tauri && cargo test

# Build release installers for your platform
npm run tauri build
```

### Project layout

```text
slate-log/
├── src/                    # Vanilla HTML/CSS/ES-module frontend (no bundler)
│   ├── features/           # Modular features (projects, scenes, takes, photos, setMode, settings, report, scriptImport, progress)
│   ├── fonts/              # Self-hosted Barlow Condensed, IBM Plex Sans & IBM Plex Mono
│   └── tests/              # Node test runner suite (185 unit & contract tests)
├── src-tauri/src/          # Rust backend (Tauri v2)
│   ├── db.rs               # SQLite schema, CRUD, persistent trash/undo, continuity stills
│   ├── export.rs           # Excel (.xlsx), PDF daily log, and EDL selects writers
│   ├── net.rs              # LAN Axum server + PWA phone companion for Set Mode
│   ├── script.rs           # Screenplay slug & shot parser + raw PDF stream fallback
│   └── lib.rs              # Tauri command handlers, PDFKit extraction, auto-updater
├── scripts/dev-server.py   # No-cache HTTP dev server for WKWebView
├── website/                # Astro landing page deployed to GitHub Pages
└── docs/screenshots/       # App screenshots
```

## License

[MIT](LICENSE) © Mihail Mihaylov
