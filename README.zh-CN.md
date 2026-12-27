# LiteLauncher Air

[English](README.md) | [简体中文](README.zh-CN.md)

基于 **Rust + Tauri 2 + React 19 + Tailwind CSS** 全新重写的轻量级 Windows 桌面启动器与效率中枢，安装包仅约 **5.5 MB**。

> **`main` 主分支** 当前为 **LiteLauncher Air (`v2.0.0+`)**；
> 旧版 Electron 版本（`v1.x`）完整归档在 [`legacy-v1`](https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1) 分支。

## 从旧版 v1.x 升级说明（完全可选）

- **并行共存安装**：LiteLauncher Air 使用独立应用标识（`com.litelauncher.air`）、独立安装目录、独立数据目录（`%APPDATA%\com.litelauncher.air\`）与独立 `air-v*` 更新通道。
- **不升级也可继续使用旧版**：已安装的 `v1.1.27` 不会被强制升级或覆盖，可继续正常使用。
- **随时按需升级**：前往 [GitHub Releases 最新版](https://github.com/gongteng0215/LiteLauncher/releases/latest) 下载 `LiteLauncher Air` 安装包，与旧版并行体验后再按需决定是否卸载旧版。

## 核心功能

### 1. 极速启动器与全局搜索 (`Alt+Space`)
- 支持多显示器与混合 DPI 环境，自动跟随鼠标所在屏幕居中唤起。
- 支持中文拼音/首字母匹配、英文 1 字符容错搜索，以及 `app:` / `file:` / `win:` / `cmd:` / `web:` 范围过滤。
- 支持 Everything IPC 毫秒级全盘文件检索。
- 自动扫描开始菜单、桌面、注册表已安装应用、`Program Files` 绿色便携软件与自定义应用目录。
- 内置窗口快速切换、即时计算器、快捷网页搜索（`g` / `bd` / `bing` / `gh`）、置顶网格与历史频次排序。

### 2. LiteSnap 原生截图、长截图与贴图 (`F1` / `F3`)
- 无闪烁瞬时截图与窗口区域自动吸附。
- 完整标注工具：矩形、椭圆、直线、渐变箭头、画笔、荧光笔、自动换行文字、序号、马赛克、模糊、橡皮擦、撤销/重做与拖拽缩放。
- 支持双向滚动长截图拼接、屏幕取色器、本机 Windows WinRT OCR 识别、截图历史与大图预览。
- 纯 Win32 原生贴图窗口（`F3`）：自定义右键菜单、实时透明度滑条、8 方向边框等比缩放、多图层级管理、`Ctrl+Shift+T` 点击穿透与一键恢复。

### 3. 离线英汉词典、美/英发音与国际 5 引擎翻译 (`F4`)
- 内置 7,110 词核心离线 ECDICT 词库，支持词典内一键下载 **75.9 万词完整离线库 (`ecdict-fts.db`)**。
- 支持词形自动还原、前缀联想、FTS5 中文反查、牛津 3000 / 柯林斯星级 / 考纲标签、词性分色排版、个人笔记与 CSV (Anki) / Markdown 生词本导出。
- 美式 / 英式真人发音本地缓存，断网自动降级本机朗读。
- **5 大翻译引擎**覆盖 `F4` 全局划词弹窗、`F1` 截图翻译与内置「长文翻译」工作台：
  - **Microsoft Bing 翻译**（默认，免 Key 免费，国内直连与海外均稳定）
  - **Google 翻译**（免 Key 免费）
  - **DeepL 官方 API**（自动识别 Free `:fx` 与 Pro 端点）
  - **OpenAI 兼容大模型**（内置 OpenAI / DeepSeek / Gemini / OpenRouter / Ollama 快捷预设）
  - **百度翻译**（可选）

### 4. 剪贴板历史工作台 (`Ctrl+Shift+V` / `clip`)
- 低占用后台自动采集复制过的文本、代码、链接、色值与图片（SHA-256 自动去重）。
- `F4` 划词取词期间自动抑制采集，绝不污染剪贴板历史。
- 支持实时搜索、分类筛选、置顶保护、暂停/恢复采集，以及 `Enter` / 双击一键粘贴回原窗口。

### 5. 开放插件生态与独立自动更新
- 默认零预装工具插件，可通过内置 GitHub 插件市场按需安装（支持已安装优先、镜像竞速与本地目录加载）。
- 插件开发规范详见 [plugins/README.md](plugins/README.md)。
- 在 **设置 → 系统** 中提供独立的 `air-v*` 通道更新检测与一键安装。

## 本地开发环境（Windows）

- Node.js + `pnpm` (`10.x`)
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools 2022（使用 C++ 的桌面开发 / MSVC）
- WebView2 Runtime（Windows 10/11 系统自带）

## 常用命令

```powershell
pnpm install
pnpm run tauri:dev
pnpm run typecheck
pnpm run build
pnpm run tauri:check
pnpm run tauri:build
```
