# LiteLauncher Rust 改写产品规格与路线图（Windows）

- **日期**：2026-12-18
- **分支**：`rust-rewrite`（基线 `main` @ `77bcb28`，`v1.1.27`；Electron 旧版完整保留在 `main` 分支）
- **并行工作目录**：`d:\AI\LiteLauncher-rust`（通过 `git worktree` 与 `main` 隔离）
- **目标平台**：Windows 10 / 11（x64 优先，仅聚焦 Windows）
- **界面语言**：简体中文（`zh-CN`）+ English（`en-US`），从 M1 起内置双语支持

---

## 1. 产品定位与核心目标

**原生轻量的中文/双语 Windows 桌面效率总控台**。

以 **启动器 + 剪贴板 + 划词/词典 + 截图贴图** 为四大高频核心，用一套统一键盘体验替代「传统启动器 + 剪贴板工具 + 划词词典 + Snipaste/PixPin」多个常驻软件；低频开发工具以插件/按需加载方式提供，避免拖慢主干。

### 核心工程目标
1. **极致响应与低占用**：告别 Electron 运行时开销；主窗口预热隐藏实现瞬时唤起，减少后台常驻内存与安装包体积。
2. **纯原生 Windows 集成**：通过 Rust + `windows-rs` 直接调用 Win32 / WinRT / COM API，彻底移除 PowerShell 胶水脚本与 `node-gyp` C++ N-API 插件。
3. **双语一等公民**：默认跟随 Windows 系统语言，支持在设置中即时切换 `zh-CN` / `en-US` 无需重启；搜索同时索引中英文名称、别名及拼音/首字母。
4. **本地优先与可靠性**：SQLite 持久化、离线可用、`.lnk` 快捷方式原始身份保留、无会员墙。

---

## 2. 技术栈与混合架构

| 层级 | 选型 | 说明 |
| --- | --- | --- |
| **后端与系统层** | Rust + `windows-rs` | 全局热键、Shell 图标提取、`IFileOpenDialog`（`FOS_NODEREFERENCELINKS`）、剪贴板监听（`AddClipboardFormatListener`）、Windows Graphics Capture 截屏、WinRT OCR、窗口枚举、UI Automation |
| **数据存储** | SQLite（`rusqlite` + FTS5） | 索引缓存、使用频次、置顶项、设置、剪贴板历史、错误日志、ECDICT 离线词典 |
| **主窗口与面板 UI** | Tauri 2（WebView2）+ Vite + React + TypeScript + Tailwind CSS | 复用 Windows 10/11 系统 WebView2；模块化与路由懒加载，告别单文件巨型 CSS 与手写 DOM |
| **特殊高频窗口** | 纯 Win32 原生窗口（关键场景） | F3 桌面贴图窗口、长截图虚线选区/遮罩框优先使用纯 Win32 原生窗口，避免 WebView 内存叠加与 DPI 拖动残影 |
| **国际化（i18n）** | 共享 `zh-CN.json` / `en-US.json` | 后端返回稳定 i18n key / 错误码与参数；托盘菜单、原生窗口标题与对话框文案同步跟随语言切换 |
| **插件架构** | M1 内部 `CommandProvider` Trait → V2 外部扩展 | M1 起内置插件统一走同一接口（支持开关与前端懒加载）；V2 升级为可动态安装的外部插件机制 |

---

## 3. 已确认功能清单与排期（共 76 项 + 双语底座）

> 说明：标记为「暂缓」的 12 项**并非永久删除**，只是先不做；后续可随时按需排入迭代，原有 Electron 实现也保留在 `main` 分支。

### 3.1 V1 首版（39 项 + 双语底座 + M1 顺带 2 项轻量内置插件）

V1 内部拆分为 **M1 → M2 → M3** 三个可独立验收、可日用的里程碑：

#### M1：核心启动器可日用（22 项 + 双语底座 + 2 项轻量内置插件）
- **底座与双语**
  - [ ] 中英文双语支持（`zh-CN` / `en-US`，跟随系统、实时切换、托盘/原生提示同步）
  - [ ] 内部 `CommandProvider` 插件接口（支持开关与前端懒加载）
- **核心启动器与搜索（10）**
  - [ ] 全局快捷键唤起与回退（默认 `Alt+Space`）
  - [ ] 应用与目录扫描索引（开始菜单 / Program Files / 自定义 / 排除 / 文件变更监听）
  - [ ] 中文拼音 / 首字母 / 别名 / 双语模糊匹配
  - [ ] 使用频次与最近使用排序
  - [ ] 搜索范围前缀（`app:` / `cmd:` / `web:` / `plugin:`）
  - [ ] 搜索历史记录与回填
  - [ ] 搜索实时取消 & 异步图标加载
  - [ ] 快捷执行与右键动作（`.exe` / `.lnk` / UWP / 文件夹 / URL、管理员运行、打开所在位置）
  - [ ] 自定义置顶（通过 `IFileOpenDialog` + `FOS_NODEREFERENCELINKS` 保留 `.lnk` 原始身份、参数与图标，重建索引不丢失）
  - [ ] Windows 原生图标提取与缓存（`.lnk` / Squirrel / Shell API）
- **窗口、首页与系统底座（9）**
  - [ ] Command Center 首页（搜索栏、最近使用、固定项、插件入口网格）
  - [ ] 失焦自动隐藏与防误隐藏（弹窗/文件选择期间暂停，隐藏清空输入）
  - [ ] 始终置顶 & 多屏 / 多 DPI 适配
  - [ ] 单实例与 `--replace-instance` 接管
  - [ ] 系统托盘（左键切换显隐、右键菜单）
  - [ ] 开机自动启动
  - [ ] 外观主题预设 + 自定义主色
  - [ ] 设置中心（搜索上限、索引规则、插件可见性、快捷键、语言、系统开关）
  - [ ] 统一错误日志（SQLite 持久化，界面查看/复制/清空）
- **竞品新增（3）**
  - [ ] `Ctrl+K` 二级动作面板（统一键盘操作菜单）
  - [ ] 全盘极速文件搜索：**优先对接 Everything IPC**，未运行/未安装时无缝回退至自有目录索引
  - [ ] 窗口 / 进程快速切换
- **随 M1 默认自带的轻量内置插件（2，源自插件列表，可关闭）**
  - [ ] 内置即时计算器
  - [ ] 内置网页搜索（自定义搜索引擎前缀）

#### M2：高频信息流闭环（9 项）
- **剪贴板（3）**
  - [ ] 剪贴板后台监听（文本，SQLite 持久化）
  - [ ] 剪贴板图片采集与磁盘存储
  - [ ] 剪贴板工作台（搜索、分类筛选、预览、复制/粘贴、删除/清空）
- **划词、词典与翻译（6）**
  - [ ] 划词取词（全局热键如 `F4` 捕获选中文字并恢复剪贴板）
  - [ ] 划词智能路由（单词/短语 → 离线词典；长文本 → 在线/大模型翻译；目标语言默认随界面语言联动）
  - [ ] 划词光标锚定浮窗（多屏边缘翻转、点击外部关闭）
  - [ ] 离线英汉词典（ECDICT + FTS5 全文搜索，精简内置 + 完整包按需下载）
  - [ ] 词典进阶功能（候选提示、词形变化、历史、收藏笔记、CSV 导出、TTS 朗读）
  - [ ] 在线文本翻译（百度标准翻译 / 大模型 LLM 翻译，可配置凭证）

#### M3：LiteSnap 截图贴图套件（8 项）
- **基础截图与贴图**
  - [ ] 区域框选截图（快捷键触发、保存磁盘/剪贴板）
  - [ ] 截图标注编辑（8 工具独立粗细、箭头、文字、拖拽缩放与重编辑）
  - [ ] 桌面贴图（`F3` 置顶、等比缩放、显隐切换、点击穿透、关闭全部）
  - [ ] 屏幕取色器（拾取任意像素颜色并复制色值）
- **进阶采集与识别**
  - [ ] 手动 / 自动双向长截图（选区原生采集、滚轮驱动、拼接导出）
  - [ ] 截图 OCR 文字识别（WinRT 原生 OCR，中英文及语言包安装提示）
  - [ ] 截图翻译（OCR + 在线翻译流水线）
  - [ ] 截图历史与二次编辑

---

### 3.2 V2 后续迭代（6 项）
- [ ] 应用自动更新（检查更新、下载进度、失败重试、安装重启）
- [ ] 文件对话框路径联动（`Ctrl+G`，在系统打开/保存窗口快速跳转）
- [ ] Snippets 文本片段与快捷展开
- [ ] 自然语言计算增强（日期差、时区、汇率、单位换算直出结果）
- [ ] 外部插件 / 扩展机制（支持按需安装、加载外部脚本或独立面板包）
- [ ] 截图窗口 UI 元素自动吸附（UI Automation）

---

### 3.3 插件 / 按需加载（19 项）

> 其中「内置即时计算器」「内置网页搜索」随 M1 作为默认开启的内置插件交付；其余 17 项均作为按需懒加载模块逐步迁入（或待 V2 外部化）。

**轻量内置（随 M1，2 项）**
- 内置即时计算器
- 内置网页搜索

**系统与开发者特色（5 项）**
- CodeAgent Switch（Codex / Claude Code / Gemini CLI 配置切换）
- 硬件检测（`hardware-inspector`）
- 端口助手（`webtools-port-helper`）
- 文件哈希（`webtools-file-hash`）
- 图片提示词（`webtools-image-prompt`）

**高频 WebTools（12 项）**
- JSON 工具（`webtools-json`）
- 时间戳工具（`webtools-timestamp`）
- 字符串工具（`webtools-strings`）
- 正则工具（`webtools-regex`）
- 文本对比（`webtools-diff`）
- 密码生成（`webtools-password`）
- 加密工具（`webtools-crypto`）
- JWT 工具（`webtools-jwt`）
- URL 解析（`webtools-url-parse`）
- Cron 生成器（`webtools-cron`）
- 颜色工具（`webtools-colors`）
- 配置转换（`webtools-config-convert`）

---

### 3.4 暂缓 / 先不做（12 项）

> 仅暂缓排期，不代表永久删除。

- 单位换算（`webtools-unit-convert`）
- 二维码生成（`webtools-qrcode`）
- SQL 格式化（`webtools-sql-format`）
- Markdown 预览（`webtools-markdown`）
- 图片 Base64（`webtools-image-base64`）
- JSON Schema 校验
- 文本脱敏 / 假数据
- UA 解析（`webtools-ua`）
- HTTP Mock Server
- API 调试（`webtools-api-client`）
- 富爸爸现金流桌游（`cashflow-game`）
- AI Quick Chat / 快捷问答

---

## 4. 下一步启动清单（进入 M1 前）

1. 在本机安装 Rust 工具链（`rustup`，默认 `x86_64-pc-windows-msvc`）。
2. 在 `rust-rewrite` 分支决定目录清理方式：直接清空旧 Electron 根目录并初始化 Tauri 2（`src/` + `src-tauri/` + `locales/`），或先在独立子目录试跑后再切换根目录。
3. 初始化 Tauri 2 + React + TS + Tailwind + i18n 骨架，并跑通首个空壳启动（`Alt+Space` 唤起/隐藏 + 托盘 + 双语切换）。
