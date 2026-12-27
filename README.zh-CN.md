# LiteLauncher

[English](README.md) | [简体中文](README.zh-CN.md)

> **全新推荐：** 欢迎体验 [`rust-rewrite`](https://github.com/gongteng0215/LiteLauncher/tree/rust-rewrite) 分支上的 **[LiteLauncher Air v2.0.0](https://github.com/gongteng0215/LiteLauncher/releases/tag/air-v2.0.0)** —— 基于 Rust + Tauri 2 重写的轻量桌面效率中枢（安装包仅 ~5.5 MB），内置 LiteSnap 截图贴图、离线英汉词典与美英发音、Bing/Google/DeepL/大模型 5 引擎翻译、剪贴板历史工作台及开放插件市场，与旧版完全隔离共存。

LiteLauncher（`main` 分支，`v1.x`）是一个基于 **Electron + TypeScript + SQLite** 的轻量桌面启动器，目标是把高频操作压缩成一条动作链：

**唤起 → 输入 → 搜索 → 执行**

默认全局唤起：`Alt+Space`

---

## 界面预览

- **首页 Command Center**：![Home](docs/screenshots/01-home.png)
- **即时搜索**：![Search](docs/screenshots/02-search.png)
- **外观设置**：![Settings theme](docs/screenshots/03-settings-theme.png)
- **插件管理**：![Settings plugins](docs/screenshots/04-settings-plugins.png)
- **密码生成**：![Password tool](docs/screenshots/05-plugin-password.png)
- **剪贴板工作台**：![Clipboard workbench](docs/screenshots/06-plugin-clipboard.png)

---

## 主要能力

- 全局快捷键唤起（默认 `Alt+Space`，冲突时自动回退）
- 统一搜索应用、文件、文件夹、网页动作、命令和插件
- Command Center 首页：快捷能力、搜索框、系统入口、插件网格
- 搜索范围前缀：`app:`、`cmd:`、`web:`、`plugin:`
- 中文搜索增强：首字母、拼音片段、别名映射
- 结果右键：置顶 / 管理员运行 / 打开所在位置
- 设置中心：外观主题（预设 + 自定义主色）、搜索展示、索引扫描、自定义置顶、插件可见性、系统与更新、错误日志
- 不重启重建索引与统一错误日志采集
- 内置插件：剪贴板工作台、LiteSnap 截图贴图、离线词典与划词翻译、硬件检测、文件哈希、端口助手、图片提示词、CodeAgent Switch 以及多款 WebTools 工具面板

## 常用命令

| 命令 | 作用 |
| --- | --- |
| `calc 1+2*3` | 快速计算并复制 |
| `g 关键词` | 网页搜索 |
| `clip` | 剪贴板工作台 |
| `settings` | 打开设置 |
| `hardware` / `hw` | 硬件检测 |
| `wt-json` / `wt-hash` / `wt-port` | JSON / 哈希 / 端口工具 |
| `wt-prompt` / `提示词` | 图片提示词 |
| `codex` / `codeagent` | CodeAgent Switch |
| `exit` | 退出应用 |

## 开发与打包

```bash
pnpm install
pnpm run build
pnpm start
```

回归测试：

```bash
pnpm run test:regression
pnpm run test:e2e:smoke
pnpm run test:regression:full
```

Windows 打包：

```powershell
pnpm.cmd run dist:win
pnpm.cmd run dist:win:portable
```
