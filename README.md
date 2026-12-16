# ExtWheel

Fast, 100% offline Windows radial drag-and-drop file utility built with Rust, Tauri v2, and React.

Drag files in Windows File Explorer or on the Desktop and tap `Shift`—or press `Ctrl + Alt + Space` on a selection—to open a compact radial wheel directly under your cursor for local conversions, image/PDF tools, offline OCR, renaming, and quick actions without stealing window focus.

> **Note:** ExtWheel is a **vibecoded** project built iteratively with AI assistance and verified with TypeScript strict checks and automated Rust unit/integration tests.

## Core Workflows

- **Drag + Tap `Shift`:** Begin dragging one or more files in File Explorer or on the Desktop, tap `Shift` to spawn the wheel at your cursor, tap `Shift` again to cycle modes (`Convert` → `Tools` → `Actions`), and release over any slice or sub-option.
- **Global Shortcut (`Ctrl + Alt + Space`):** Trigger the wheel in click mode for the active Explorer/Desktop selection, copied files on the clipboard (`CF_HDROP`), or a clipboard image/screenshot (exported to Desktop).
- **Non-Destructive Outputs & Smart Undo:** Original files are never overwritten. Outputs are saved alongside the source file with auto-incremented names (`_1`, `_2`, ...). Completed actions show a compact bottom-right toast with size delta, **Undo** (recycles created files, restores renamed filenames, or ungroups created folders), and **Show in Folder**.

## Context-Aware Radial Modes

ExtWheel automatically filters slices based on your selected file type(s) and count:

- **Images** (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.ico`, `.tiff`):
  - **Convert:** `PNG`, `JPG`, `WebP`, `ICO` (256×256), `PDF` (excluding the source file's own format when uniform)
  - **Tools:** `Compress` (parallel batch processing for 1 or many images: `Under 1 MB`, `Under 500 KB`, `Balanced 80%`), `Resize` (`50%`, `1080p`, `720p`, `Square 1024px`), `Rotate` (`90° CW`, `90° CCW`, `Flip H`), `Strip Metadata`
  - **Actions:** `Copy Text (OCR)` (offline Windows WinRT OCR for single images), `Zip`, `Copy Path` (single item), `Copy Image`, `Rename` (inline custom name prompt with live preview + `Date Prefix` / `Lowercase / Slug` presets), `Group into New Folder` (2+ items), `Set as Wallpaper`
- **Word Documents** (`.docx`, `.doc`, `.rtf`):
  - **Convert:** `PDF` (via Microsoft Word COM or LibreOffice headless), `TXT` (pure-Rust `.docx` extraction + Office fallback)
  - **Actions:** `Zip`, `Copy Path` (single item), `Rename`, `Group into New Folder` (2+ items)
- **PDFs** (`.pdf`):
  - **Convert:** `Merge PDFs` (when 2+ PDFs are selected), `Extract Pages` (into `<name>_pages/`)
  - **Actions:** `Zip`, `Copy Path` (single item), `Rename`, `Group into New Folder` (2+ items)
- **Other Files, Folders & Mixed Selections:**
  - Opens directly in **Actions** (`Zip`, `Copy Path` when 1 item, `Rename`, `Group into New Folder` when 2+ items)

## Shortcuts & Controls

| Trigger / Key | Action |
| :--- | :--- |
| `Drag + Tap Shift` | Open wheel at cursor in drag-release mode |
| `Ctrl + Alt + Space` | Open wheel for selected/copied files or clipboard image (rebindable in Settings) |
| `Shift` (while wheel open) | Cycle available wheel modes (`Convert` → `Tools` → `Actions`) |
| `Esc` / Right-click / Click outside / Center hub | Dismiss wheel without running an action |

Configuration is saved locally to `%APPDATA%\ExtWheel\config.json` and can be edited through the System Tray → **Open Settings** (`General`, `Shortcuts`, `Wheel`, and `Practice`).

## Security & Offline Privacy

- **100% Offline Execution:** Zero telemetry, zero outbound HTTP requests, zero update pings, and zero external web fonts or remote assets. Every conversion, OCR pass, archive, and rename runs strictly on your machine.
- **Strict Content Security Policy:** WebView2 windows enforce `default-src 'self'` restricted to bundled local assets and Tauri local IPC (`ipc:` / `http://ipc.localhost`).
- **Hardened Local Automation:** Word COM PDF/TXT fallback disables all document macros (`AutomationSecurity = 3`), opens documents read-only without adding to Recent Files, and passes paths via environment variables rather than string interpolation.
- **Per-User Install & Path Validation:** The NSIS installer runs in `currentUser` mode (no administrator privileges required), and `Show in Folder` canonicalizes and validates paths before launching Explorer.

## Installation

Download from [Releases](https://github.com/mmos1afa/ExtWheel/releases):
- **Installer (`ExtWheel_<version>_x64-setup.exe`):** Per-user NSIS installer (no administrator privileges required).
- **Portable (`ExtWheel-<version>-windows-x64-portable.zip`):** Extract and run `ExtWheel.exe` directly.
- Verify downloads against `SHA256SUMS.txt`.

## Build From Source

### Prerequisites
- Windows 10 or Windows 11 (x64)
- [Node.js](https://nodejs.org/) 20+
- [Rust](https://rustup.rs/) (stable MSVC toolchain `x86_64-pc-windows-msvc`)
- Visual Studio Build Tools (C++ workload & Windows 10/11 SDK)

### Commands

```powershell
# Install frontend dependencies
npm install

# Run in development mode
npm run tauri dev

# Run frontend typecheck/build and Rust unit tests
npm run build
cd src-tauri
cargo test
cd ..

# Build release binary + per-user NSIS installer
npx tauri build --bundles nsis
```

Outputs are generated at:
- Portable binary: `src-tauri/target/release/extwheel.exe`
- NSIS installer: `src-tauri/target/release/bundle/nsis/`

## License

Copyright © 2026 Mostafa Atef. Licensed under the **GNU General Public License v3.0 (GPL-3.0-or-later)** — see [LICENSE](LICENSE). Because ExtWheel uses copyleft licensing, modified or redistributed versions must remain open source under GPLv3.
