# LiteLauncher Air

[English](README.md) | [Chinese](README.zh-CN.md)

A lightweight, high-performance Windows desktop launcher and productivity hub built with **Rust + Tauri 2 + React 19 + Tailwind CSS** (~5.5 MB installer).

> **`main` branch** hosts **LiteLauncher Air (`v2.0.0+`)**.
> The legacy Electron edition (`v1.x`) is preserved on the [`legacy-v1`](https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1) branch.

## Upgrading from Legacy v1.x (Optional)

- **Side-by-side install**: LiteLauncher Air uses an isolated app ID (`com.litelauncher.air`), install folder, data directory (`%APPDATA%\com.litelauncher.air\`), and independent `air-v*` update channel.
- **Stay on v1.x if you prefer**: Existing `v1.1.27` installations are never forced to upgrade and will continue working normally.
- **Upgrade anytime**: Download the latest `LiteLauncher Air` installer from [GitHub Releases](https://github.com/gongteng0215/LiteLauncher/releases/latest) to run alongside `v1.x` (and uninstall `v1.x` whenever you are ready).

## Key Features

### 1. Fast Launcher & Unified Search (`Alt+Space`)
- Summons centered on the active cursor monitor across multi-monitor and mixed-DPI setups.
- Fuzzy search, Chinese pinyin/initial matching, 1-character ASCII typo tolerance, and scope prefixes (`app:`, `file:`, `win:`, `cmd:`, `web:`).
- Optional Everything IPC integration for instant local file search.
- Automatic discovery of Start Menu shortcuts, Desktop apps, Windows Uninstall/App Paths registry entries, portable `Program Files` apps, and custom scan folders.
- Window switcher, inline calculator, quick web search (`g`, `bd`, `bing`, `gh`), pinned grid, and recency/frequency ranking.

### 2. LiteSnap Screenshot, Long Capture & Native Pins (`F1` / `F3`)
- Flicker-free instant region capture with automatic window snapping.
- Built-in annotations: rectangle, ellipse, line, tapered arrow, freehand pen, highlighter, auto-wrapping text, step numbers, mosaic, blur, eraser, undo/redo, and selection drag/resize.
- Bidirectional scrolling long-screenshot stitching, pixel loupe color picker, local Windows WinRT OCR, and screenshot history with lightbox preview.
- Native Win32 pinned image windows (`F3`) with custom right-click menu, live opacity slider, 8-direction aspect-ratio border resizing, multi-pin Z-order layering, and `Ctrl+Shift+T` click-through toggle & recovery.

### 3. Offline Dictionary, US/UK Pronunciation & Multi-Engine Translation (`F4`)
- Bundled core ECDICT database (7,110 words) with one-click in-app download of the full **759K-word offline pack (`ecdict-fts.db`)**.
- Automatic lemmatization, prefix suggestions, FTS5 Chinese reverse lookup, Oxford 3000 / Collins star / exam tags, color-coded POS definitions, personal study notes, and CSV (Anki) / Markdown wordbook export.
- Real human US & UK pronunciation with local disk caching and automatic offline TTS fallback.
- **5 Translation Engines** across `F4` global selection lookup, `F1` screenshot translate, and the built-in Long-Text Translator tab:
  - **Microsoft Bing Translate** (default, free & zero-config)
  - **Google Translate** (free & zero-config)
  - **DeepL API** (auto-detects Free `:fx` and Pro endpoints)
  - **OpenAI-compatible LLMs** (presets for OpenAI, DeepSeek, Gemini, OpenRouter, and Ollama)
  - **Baidu Translate** (optional)

### 4. Clipboard History Workbench (`Ctrl+Shift+V` / `clip`)
- Low-CPU background capture for text, code snippets, URLs, hex/RGB colors, and images with SHA-256 deduplication.
- Automatically pauses during `F4` selection capture so dictionary lookups never pollute clipboard history.
- Instant search, category filtering, pin protection, pause/resume toggle, and `Enter` / double-click paste-back into the previous window.

### 5. Open Plugin SDK & Marketplace
- Ships with zero pre-installed tool plugins; install on demand from the built-in GitHub Plugin Marketplace (with parallel mirror racing and local folder loading).
- See [plugins/README.md](plugins/README.md) for the Plugin SDK v1 specification.
- Independent `air-v*` in-app update checker under **Settings -> System**.

## Prerequisites (Windows)

- Node.js + `pnpm` (`10.x`)
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools 2022 (Desktop development with C++ / MSVC)
- WebView2 Runtime (preinstalled on Windows 10/11)

## Development Commands

```powershell
pnpm install
pnpm run tauri:dev
pnpm run typecheck
pnpm run build
pnpm run tauri:check
pnpm run tauri:build
```
