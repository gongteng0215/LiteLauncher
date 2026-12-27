# LiteLauncher

[English](README.md) | [Chinese](README.zh-CN.md)

> **New Release:** Check out **[LiteLauncher Air v2.0.0](https://github.com/gongteng0215/LiteLauncher/releases/tag/air-v2.0.0)** on the [`rust-rewrite`](https://github.com/gongteng0215/LiteLauncher/tree/rust-rewrite) branch — a ~5.5 MB native Rust + Tauri 2 rewrite with LiteSnap capture/pin, offline ECDICT dictionary with US/UK audio, 5 international translation engines, clipboard history workbench, and an open GitHub plugin marketplace.

LiteLauncher (`main` branch, `v1.x`) is a lightweight Windows desktop launcher built with **Electron + TypeScript + SQLite**.
One fast loop: **invoke -> search -> run**.

Default global hotkey: `Alt+Space`

---

## Screenshots

### Command Center

![Home](docs/screenshots/01-home.png)

Home view with quick actions, unified search, system entries, and plugin grid.

### Search

![Search](docs/screenshots/02-search.png)

Instant fuzzy search across applications, commands, and plugins.

### Settings - Appearance

![Settings theme](docs/screenshots/03-settings-theme.png)

Theme presets and custom accent color with live preview and persistence.

### Settings - Plugins

![Settings plugins](docs/screenshots/04-settings-plugins.png)

Manage plugin visibility and pinning by category.

### Plugin - Password

![Password tool](docs/screenshots/05-plugin-password.png)

Built-in password generator with presets, strength summary, and batch generation.

### Plugin - Clipboard

![Clipboard workbench](docs/screenshots/06-plugin-clipboard.png)

Clipboard workbench with automatic capture, category filters, and detail preview.

---

## Highlights

- Global invoke shortcut with automatic fallback registration (`Alt+Space`)
- Unified search for apps, files, folders, web actions, commands, and plugins
- Command Center home: quick actions, search, system entries, plugin grid
- Search scopes: `app:`, `cmd:`, `web:`, `plugin:`
- Chinese pinyin initials, fuzzy fragments, and alias matching
- Context actions: pin / unpin, run as administrator, open file location
- Settings groups: Appearance theme, Search display, Index scan, Custom pins, Plugin visibility, System & updates, Error logs
- Rebuild index without restart and unified error log capture
- Built-in tools: Clipboard workbench, LiteSnap, Hardware Inspector, File Hash, Port Helper, Offline Dictionary & Selection Translate, Image Prompt, CodeAgent Switch, and WebTools panels

## Common Commands

| Command | Action |
| --- | --- |
| `calc 1+2*3` | Evaluate expression and copy result |
| `g <query>` | Web search |
| `clip` | Open Clipboard Workbench |
| `settings` | Open Settings |
| `hardware` / `hw` | Hardware Inspector |
| `wt-json` / `wt-hash` / `wt-port` | JSON / Hash / Port tools |
| `codex` / `codeagent` | CodeAgent Switch |
| `exit` | Quit LiteLauncher |

## Development

```bash
pnpm install
pnpm run build
pnpm start
```

Watch mode:

```bash
pnpm dev
```

Regression checks:

```bash
pnpm run test:regression
pnpm run test:e2e:smoke
pnpm run test:regression:full
```

## Packaging

Windows:

```powershell
pnpm.cmd run dist:win
pnpm.cmd run dist:win:portable
```

macOS:

```bash
pnpm run dist:mac
pnpm run dist:mac:arm64
pnpm run dist:mac:x64
```

Outputs are written to `release/`.
