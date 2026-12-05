# Changelog

All notable changes to Slate Log are documented here.

## [0.9.0] - 2026-12-05

### Added
- **Appearance settings:** Switch between **Slate** and **Material 3** design systems, **Compact (new)** and **Classic (old)** take-logger layouts, 4 color themes (**Carbon**, **Daylight**, **Midnight**, **OLED**), and custom accent colors with automatic contrast ink.
- **Redesigned Settings modal:** Left-rail navigation, inline keyboard shortcut remapping, confirmation before restoring defaults, and a Home-screen Settings button.
- **Upgraded auto-updater:** Persistent update banner, Settings update dot indicator, release notes preview, current version display, and a live download progress bar via Tauri events.
- **Zero-friction Set Mode:** Background mode (`Keep running & Hide` + topbar `Set mode live` pill), real-time Tauri desktop updates on phone activity, persistent pairing token with one-click reset, PWA Add-to-Home-Screen manifest, auto-upload on snap with post-upload captioning, batch photo uploads, live laptop-to-phone scene sync, and smart LAN IP interface switching.
- **Takes table filter:** Filter logged takes by `All`, `This scene`, or `Good` directly above the table.

### Fixed
- **PDF screenplay import:** Replaced broken macOS `textutil` call with native macOS `PDFKit` extraction plus a multi-extractor scoring fallback (`pdftotext`, panic-guarded `pdf-extract`, raw stream scraper). Added support for spaced `INT. / EXT.`, Cyrillic slugs/dayparts (`ИНТ.`, `ЕКСТ.`, `НОЩ`, `ВЕЧЕР`, `ПРИВЕЧЕР`, `ЗОРА`), full alphanumeric scene numbers (`2B`, `12C`), trailing right-margin scene numbers, and UTF-8-safe slicing.
- **UI & contrast:** Fixed semantic rating colors (`Good` = green, `Maybe` = amber, `Bad` = slate), raised dark-mode helper contrast above WCAG AA 4.5:1, replaced mixed Unicode/emoji icons with uniform inline SVGs, fixed the broken Set camera SVG path, fixed horizontal scrolling on `.table-wrap`, and added a no-cache dev server (`scripts/dev-server.py`) for macOS WKWebView.

## [0.8.6] - 2026-10-01
- Added Intel Mac (`x86_64-apple-darwin`) cross-compiled installer to CI releases.

## [0.8.5] - 2026-09-30
- Suppressed Windows console window, added Intel Mac & Linux builds, and improved Set Mode firewall guidance.

## [0.8.4] - 2026-09-29
- Launched Astro landing page with OS-aware direct downloads.
