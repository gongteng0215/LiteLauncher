# LiteLauncher (Rust Rewrite · Windows)

> Branch: `rust-rewrite` — Tauri 2 + Rust (`windows-rs`) + React + TypeScript + Tailwind CSS.
> The previous Electron edition remains preserved on `main`.

See [docs/rust-rewrite-prd.md](docs/rust-rewrite-prd.md) for the confirmed scope and M1/M2/M3 roadmap.

## Prerequisites (Windows)

- Node.js + `pnpm` (`10.x`)
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools 2022 (C++ Desktop Development / MSVC)
- WebView2 Runtime (preinstalled on Windows 10/11)

## Commands

```powershell
pnpm install
pnpm run tauri:dev
pnpm run typecheck
pnpm run build
pnpm run tauri:check
```
