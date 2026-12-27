<div align="center">

<img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/assets/logo.png" alt="LiteLauncher Air Logo" width="96" height="96" />

# LiteLauncher Air

**A blazing-fast, ultra-lightweight Windows desktop launcher and productivity hub built with Rust + Tauri 2 + React 19.**

<p>
  <a href="https://github.com/gongteng0215/LiteLauncher/releases/latest">
    <img src="https://img.shields.io/github/v/release/gongteng0215/LiteLauncher?label=Latest&color=9333ea&style=flat-square" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078d4?style=flat-square&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Stack-Rust%20%2B%20Tauri%202%20%2B%20React%2019-f97316?style=flat-square&logo=rust" alt="Rust + Tauri 2" />
  <img src="https://img.shields.io/badge/Installer-~5.5%20MB-10b981?style=flat-square" alt="Installer Size" />
  <a href="https://github.com/gongteng0215/LiteLauncher/stargazers">
    <img src="https://img.shields.io/github/stars/gongteng0215/LiteLauncher?style=flat-square&color=f59e0b" alt="GitHub Stars" />
  </a>
  <img src="https://img.shields.io/badge/License-ISC-64748b?style=flat-square" alt="License" />
</p>

<p>
  <strong>English</strong> · <a href="README.zh-CN.md">Chinese (README.zh-CN.md)</a> ·
  <a href="https://github.com/gongteng0215/LiteLauncher/releases/latest"><strong>Download Installer</strong></a> ·
  <a href="plugins/README.md">Plugin SDK</a> ·
  <a href="https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1">Legacy v1.x</a>
</p>

<br />

<img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-01-launcher.png" alt="LiteLauncher Air Home" width="84%" />

</div>

---

## Why LiteLauncher Air?

Rewritten from the ground up in **Rust (`windows-rs`) + Tauri 2**, **LiteLauncher Air (`v2.0+`)** delivers native Windows speed and a fraction of the memory footprint compared to the legacy Electron edition (`legacy-v1`).

| Metric | LiteLauncher Air (`v2.0+`, Rust + Tauri 2) | Legacy LiteLauncher (`v1.x`, Electron) |
| :--- | :--- | :--- |
| **Windows Installer** | **~5.5 MB** (18x smaller) | ~102 MB |
| **Native Pin Windows (`F3`)** | **Pure Win32 GDI/DWM** (zero WebView overhead) | Electron BrowserWindow per pin |
| **Offline Dictionary** | **759K ECDICT** + US/UK audio cache & TTS fallback | Offline ECDICT (no pronunciation cache) |
| **Translation Engines** | **5 Engines**: Bing & Google (free), DeepL, LLMs, Baidu | Baidu / basic translate |
| **Plugin Ecosystem** | **Open SDK v1.1** + on-demand GitHub Marketplace | Built-in monolithic panels |
| **Multi-Monitor / Mixed DPI** | Cursor-aware summon & per-monitor physical DPI math | Basic scaling |

---

## Feature Showcase

### Offline Dictionary & Multi-Engine Translation

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-02-dictionary.png" alt="Offline Dictionary Panel" />
      <p align="center"><strong>Offline ECDICT Dictionary (759K Words)</strong><br />US/UK human pronunciation with local disk cache & offline TTS fallback, Oxford 3000 / Collins stars / exam tags, POS corpus distribution, lemmatization, study notes, and Anki CSV / Markdown export.</p>
    </td>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-03-translator.png" alt="Long-Text Translator" />
      <p align="center"><strong>5-Engine Long-Text Translator</strong><br />Zero-config <strong>Microsoft Bing</strong> (default) and <strong>Google Translate</strong> out of the box, plus <strong>DeepL Free/Pro</strong>, <strong>OpenAI / DeepSeek / Gemini / OpenRouter / Ollama</strong> presets, and optional Baidu.</p>
    </td>
  </tr>
</table>

### Clipboard History Workbench & Open Plugin Marketplace

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-04-clipboard.png" alt="Clipboard History Workbench" />
      <p align="center"><strong>Clipboard History Workbench (<code>Ctrl+Shift+V</code>)</strong><br />Low-CPU background capture for text, code, URLs, colors, and images with SHA-256 deduplication, pin protection, instant search, and <code>Enter</code> paste-back (automatically suppressed during <code>F4</code> lookups).</p>
    </td>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-05-marketplace.png" alt="Open Plugin Marketplace" />
      <p align="center"><strong>On-Demand GitHub Plugin Marketplace</strong><br />Ships with zero bloat; install only what you need (Password Generator, Calendar & Desktop Schedule Widget, Hardware Inspector, Port Helper, File Hash Checker) or load local plugins via <a href="plugins/README.md">Plugin SDK v1.1</a>.</p>
    </td>
  </tr>
</table>

### Global `F4` Selection Lookup & `F1` / `F3` LiteSnap Capture Suite

<table>
  <tr>
    <td width="42%" align="center" valign="middle">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-06-selection-popup.png" alt="F4 Selection Lookup Popup" width="96%" />
    </td>
    <td width="58%" valign="top">
      <h4>Instant <code>F4</code> Selection Lookup</h4>
      <ul>
        <li>Highlight any word or sentence in a browser, PDF reader, or IDE and press <code>F4</code>.</li>
        <li>Uses Win32 clipboard sequence detection and safely restores your previous clipboard contents.</li>
        <li>Smart routing: single words hit offline ECDICT with US/UK audio pills; sentences route to Bing / Google / DeepL / LLM automatically.</li>
      </ul>
      <h4>LiteSnap Screenshot, Long Capture &amp; Native Pins</h4>
      <ul>
        <li><strong><code>F1</code> Region Capture</strong>: flicker-free instant overlay with window snapping, vector annotations (tapered arrows, auto-wrap text, mosaic, blur, eraser), bidirectional scrolling long capture, pixel loupe color picker, and local Windows WinRT OCR.</li>
        <li><strong><code>F3</code> Native Win32 Pins</strong>: custom dark context menu, live opacity slider, 8-direction aspect-ratio border resizing, multi-pin Z-order layering, and <code>Ctrl+Shift+T</code> click-through toggle &amp; recovery.</li>
      </ul>
    </td>
  </tr>
</table>

---

## Global Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt+Space` | Summon / hide LiteLauncher Air centered on active cursor monitor |
| `Ctrl+Shift+V` | Open Clipboard History Workbench (`clip`) |
| `F1` | Start LiteSnap region screenshot, OCR & screenshot translate |
| `F3` | Pin image from clipboard as a native floating window |
| `F4` | Look up / translate currently highlighted text at cursor |
| `Ctrl+Shift+T` | Toggle click-through mode on pinned desktop images |
| `Ctrl+K` | Open secondary action menu for the selected search result |
| `Ctrl+,` | Open Settings (Appearance, Search, LiteSnap, Translate, Updater) |

---

## Architecture

```mermaid
flowchart LR
  UI["React 19 + Tailwind CSS v4<br/>Main · Dictionary · Clipboard · Overlay · F4 Popup"]
  SDK["Sandboxed Plugin Host<br/>Plugin SDK v1.1 + Floating Widgets + Reminders"]
  CORE["Rust + Tauri 2 Core"]
  WIN["Native Windows Layer (windows-rs)<br/>GDI Capture · Win32 Pins · WinRT OCR · SendInput · Everything IPC"]
  DATA["Local SQLite + Offline Assets<br/>Catalog · Usage · Clipboard · 759K ECDICT + Audio Cache"]
  NET["Online Services (Optional)<br/>Bing / Google / DeepL / LLM · GitHub Marketplace · Air Updater"]

  UI <--> CORE
  SDK <--> CORE
  CORE --> WIN
  CORE --> DATA
  CORE --> NET
```

---

## Installation & Upgrading from Legacy v1.x

1. Download **`LiteLauncher.Air_x.x.x_x64-setup.exe`** from [GitHub Releases (Latest)](https://github.com/gongteng0215/LiteLauncher/releases/latest) and run the installer.
2. **Upgrading from Legacy Electron `v1.x` (Completely Optional)**:
   - LiteLauncher Air uses an isolated app ID (`com.litelauncher.air`), install directory, data folder (`%APPDATA%\com.litelauncher.air\`), and independent `air-v*` update channel.
   - Existing `v1.1.27` users can update to **`v1.1.28`** (final bridge release on [`legacy-v1`](https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1)) to get an optional one-click **Upgrade to LiteLauncher Air** button in Settings, or dismiss it permanently and keep using `v1.x` undisturbed.

---

## Development

### Prerequisites (Windows)

- Node.js + `pnpm` (`10.x`)
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools 2022 (Desktop development with C++ / MSVC)
- WebView2 Runtime (preinstalled on Windows 10/11)

### Commands

```powershell
pnpm install
pnpm run tauri:dev      # Run in development mode
pnpm run typecheck      # TypeScript type check
pnpm run build          # Production frontend build
pnpm run tauri:check    # Rust cargo check
pnpm run tauri:build    # Build Windows x64 NSIS installer
```

---

<div align="center">
  <sub>Built with Rust, Tauri 2, and React 19 · Released under the ISC License.</sub>
</div>
