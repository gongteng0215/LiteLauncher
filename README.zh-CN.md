<div align="center">

<img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/assets/logo.png" alt="LiteLauncher Air Logo" width="96" height="96" />

# LiteLauncher Air

**基于 Rust + Tauri 2 + React 19 全新重写的极速、超轻量级 Windows 桌面启动器与效率中枢。**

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
  <a href="README.md">English</a> · <strong>简体中文</strong> ·
  <a href="https://github.com/gongteng0215/LiteLauncher/releases/latest"><strong>下载最新版安装包</strong></a> ·
  <a href="plugins/README.md">插件 SDK 文档</a> ·
  <a href="https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1">旧版 Electron (legacy-v1)</a>
</p>

<br />

<img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-01-launcher.png" alt="LiteLauncher Air 主界面" width="84%" />

</div>

---

## 为什么选择 LiteLauncher Air？

**LiteLauncher Air (`v2.0+`)** 使用 **Rust (`windows-rs`) + Tauri 2** 从零重写，在保留完整效率能力的同时大幅缩减体积与内存占用；旧版 Electron 代码完整归档在 [`legacy-v1`](https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1) 分支。

| 对比维度 | LiteLauncher Air (`v2.0+`, Rust + Tauri 2) | 旧版 LiteLauncher (`v1.x`, Electron) |
| :--- | :--- | :--- |
| **Windows 安装包体积** | **约 5.5 MB**（缩小 18 倍） | 约 102 MB |
| **桌面贴图窗口 (`F3`)** | **纯 Win32 GDI/DWM 原生窗口**（零 WebView 开销） | 每张贴图独立 Electron 窗口 |
| **离线英汉词典** | **75.9 万词 ECDICT** + 美/英真人发音缓存与离线朗读 | 离线查词（无发音缓存） |
| **翻译引擎** | **5 大引擎**：Bing / Google（免 Key）、DeepL、大模型、百度 | 百度翻译为主 |
| **插件生态** | **开放插件 SDK v1.1** + 按需安装的 GitHub 插件市场 | 内置单体面板 |
| **多屏与混合 DPI** | 鼠标所在屏居中唤起 + 物理坐标精准缩放 | 基础缩放适配 |

---

## 核心功能一览

### 离线英汉词典 & 国际 5 引擎长文翻译

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-02-dictionary.png" alt="离线英汉词典面板" />
      <p align="center"><strong>离线 ECDICT 词典（75.9 万词完整库）</strong><br />支持美/英真人发音本地缓存与断网朗读、牛津 3000 / 柯林斯星级 / 考纲标签、词性分布条、词形还原、个人学习笔记及 Anki CSV / Markdown 生词本导出。</p>
    </td>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-03-translator.png" alt="长文翻译工作台" />
      <p align="center"><strong>5 引擎长文翻译工作台</strong><br />默认内置免 Key 免费的 <strong>Microsoft Bing</strong> 与 <strong>Google 翻译</strong>，同时支持 <strong>DeepL (Free/Pro 自动识别)</strong>、<strong>OpenAI / DeepSeek / Gemini / OpenRouter / Ollama</strong> 快捷预设与百度翻译。</p>
    </td>
  </tr>
</table>

### 剪贴板历史工作台 & 开放 GitHub 插件市场

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-04-clipboard.png" alt="剪贴板历史工作台" />
      <p align="center"><strong>剪贴板历史工作台（<code>Ctrl+Shift+V</code>）</strong><br />低占用后台自动采集文本、代码、链接、色值与图片，SHA-256 去重、星标置顶保护、实时检索、<code>Enter</code> 一键回填粘贴（并与 <code>F4</code> 划词互斥防污染）。</p>
    </td>
    <td width="50%" valign="top">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-05-marketplace.png" alt="开放 GitHub 插件市场" />
      <p align="center"><strong>按需安装的 GitHub 插件市场</strong><br />默认零预装不臃肿，按需一键安装密码生成器、二次元四季昼夜桌面日历与 DDL 提醒、硬件检测、端口助手、文件哈希校验，也支持通过 <a href="plugins/README.md">SDK v1.1</a> 开发并导入本地插件。</p>
    </td>
  </tr>
</table>

### 全局 `F4` 划词查词 & `F1` / `F3` LiteSnap 原生截图贴图

<table>
  <tr>
    <td width="42%" align="center" valign="middle">
      <img src="https://cdn.jsdelivr.net/gh/gongteng0215/LiteLauncher@main/docs/screenshots/air-06-selection-popup.png" alt="F4 全局划词词典浮窗" width="96%" />
    </td>
    <td width="58%" valign="top">
      <h4>全局 <code>F4</code> 划词查词与翻译</h4>
      <ul>
        <li>在浏览器、论文 PDF 或 IDE 里划选任意单词或句子按 <code>F4</code> 即可在光标旁弹出卡片。</li>
        <li>基于 Win32 剪贴板序列号无痕取词，自动备份并还原原有剪贴板内容。</li>
        <li>智能路由：单词优先走离线 ECDICT 展示音标与发音胶囊，整句自动走 Bing / Google / DeepL / 大模型翻译。</li>
      </ul>
      <h4>LiteSnap 截图、长截图与原生 Win32 贴图</h4>
      <ul>
        <li><strong><code>F1</code> 区域截图</strong>：无闪烁瞬时遮罩、窗口自动吸附、完整标注工具（渐变箭头、自动换行文字、马赛克、模糊、橡皮擦）、双向滚动长截图拼接、像素取色与本机 Windows WinRT OCR。</li>
        <li><strong><code>F3</code> 原生贴图</strong>：自定义深色右键菜单、实时透明度滑条、8 方向边框等比缩放、多图 Z 轴层级管理与 <code>Ctrl+Shift+T</code> 点击穿透一键恢复。</li>
      </ul>
    </td>
  </tr>
</table>

---

## 全局快捷键速查

| 快捷键 | 功能说明 |
| :--- | :--- |
| `Alt+Space` | 跟随鼠标所在显示器居中唤起 / 隐藏启动器 |
| `Ctrl+Shift+V` | 打开剪贴板历史工作台（也可输入 `clip`） |
| `F1` | 启动 LiteSnap 区域截图、OCR 识别与截图翻译 |
| `F3` | 将剪贴板图片钉在桌面成为原生贴图窗口 |
| `F4` | 对当前划选的单词或句子进行离线查词 / 翻译 |
| `Ctrl+Shift+T` | 切换桌面贴图点击穿透状态（再次按下恢复） |
| `Ctrl+K` | 打开当前选中搜索结果的二级动作面板 |
| `Ctrl+,` | 打开设置中心（外观、搜索、截图、翻译引擎、自动更新） |

---

## 系统架构

```mermaid
flowchart LR
  UI["React 19 + Tailwind CSS v4<br/>主启动器 · 词典/翻译 · 剪贴板 · 截图遮罩 · F4 浮窗"]
  SDK["沙箱插件宿主<br/>Plugin SDK v1.1 + 桌面悬浮窗 + 后台提醒"]
  CORE["Rust + Tauri 2 核心引擎"]
  WIN["Windows 原生能力层 (windows-rs)<br/>GDI 截屏 · Win32 贴图 · WinRT OCR · SendInput · Everything IPC"]
  DATA["本地 SQLite 与离线资产<br/>应用索引 · 频次 · 剪贴板 · 75.9 万词 ECDICT + 发音缓存"]
  NET["可选在线能力<br/>Bing / Google / DeepL / LLM · GitHub 插件市场 · 独立更新器"]

  UI <--> CORE
  SDK <--> CORE
  CORE --> WIN
  CORE --> DATA
  CORE --> NET
```

---

## 安装与从旧版 v1.x 升级说明（完全可选）

1. 前往 [GitHub Releases 最新版](https://github.com/gongteng0215/LiteLauncher/releases/latest) 下载 **`LiteLauncher.Air_x.x.x_x64-setup.exe`** 安装即可。
2. **旧版 Electron `v1.x` 用户平滑过渡**：
   - LiteLauncher Air 采用独立标识（`com.litelauncher.air`）、独立安装目录、独立数据目录（`%APPDATA%\com.litelauncher.air\`）与独立 `air-v*` 自动更新通道，与旧版完全并行共存。
   - 旧版 `v1.1.27` 用户会收到最终过渡版 **`v1.1.28`**（源码保留在 [`legacy-v1`](https://github.com/gongteng0215/LiteLauncher/tree/legacy-v1)），在 **设置 → 系统** 中会提供可选的 **「升级到 LiteLauncher Air (v2.0+)」** 按钮；不想升级点「不再提示」即可一直安心继续使用旧版。

---

## 本地开发

### 环境依赖（Windows）

- Node.js + `pnpm` (`10.x`)
- Rust (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools 2022（使用 C++ 的桌面开发 / MSVC）
- WebView2 Runtime（Windows 10/11 系统自带）

### 常用命令

```powershell
pnpm install
pnpm run tauri:dev      # 启动开发调试
pnpm run typecheck      # TypeScript 类型检查
pnpm run build          # 前端生产构建
pnpm run tauri:check    # Rust 编译检查
pnpm run tauri:build    # 构建 Windows x64 NSIS 安装包
```

---

<div align="center">
  <sub>基于 Rust、Tauri 2 与 React 19 构建 · ISC 开源协议。</sub>
</div>
