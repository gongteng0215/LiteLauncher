# 应用启动与窗口响应修复验证

用户反馈：普通打开和管理员运行均偶发无反馈，启动器停留在前台，Esc 仍能关闭；此前需退出重开才能恢复。

## 已确认的问题

- `prepareLauncherHomeBeforeHide` 在等待有 80ms 期限的 IPC 确认前，先等待了无期限的 `executeJavaScript`。后者挂起时，隐藏与再次显示会共用一个无法结束的等待。
- AppsFolder 启动及 PATH 别名解析在主线程使用同步 PowerShell 调用，期间无法处理其他主进程事件。
- 普通系统打开请求无超时，长时间不返回时也没有进度或等待日志。
- 本机错误日志确认管理员取消处理使用了无效的 `????????` 正则，并导致错误信息乱码。已按 Windows 取消码 1223 检查异常链，PowerShell 输出改为 UTF-8。

## 修复

- 界面复位的整个等待由 80ms 确认/期限控制，迟到的 JavaScript 复位失效，超时记录诊断。
- AppsFolder 和 PATH PowerShell 工作异步执行，保留原有命令、参数及启动行为。
- 普通系统打开等待最多 8 秒；超时保留启动器并提示用户，迟到结果不触发成功处理。系统请求本身无法撤销，目标仍可能稍后启动。
- 显示正在打开/等待管理员授权；同一目标等待时不叠加点击，其他目标继续可用；失败弹出提示。
- 超过 2 秒的执行记录阶段、条目标识及耗时；窗口无响应事件也记录诊断。启动成功后先开始隐藏，再处理最近访问记录。

## 验证

- 修复前故障注入重现无期限复位、无期限系统打开和同步 PowerShell 问题；修复后源级测试 7 项通过，包含迟到复位、去重后重试及真实 PowerShell 取消分支（不启动 UAC）。
- 完整回归在初版修复后 316 项通过；随后补充了迟到复位保护和失败提示，并重新通过相关源级测试、构建与响应 E2E。
- Electron E2E 2 项通过：复位 JavaScript 永不返回时仍能隐藏/呼出；模拟一个系统打开请求永不返回时，另一个请求成功、主事件循环持续运行、超时及诊断可读。
- 右键目标绑定 E2E 1 项与窗口置顶源级检查 2 项通过。
- 日志：`artifacts/launcher-responsiveness-regression.log`、`artifacts/launcher-responsiveness-e2e.log`、`artifacts/context-menu-e2e.log`。

本机原始偶发场景尚未直接捕获；故障注入验证了上述路径，不能据此认定所有卡顿均已消除。真实系统打开的内部任务无法由超时取消。当前是本地 v1.1.23 候选修复，未发布到线上。

## 本地交付

- 静默覆盖到 `D:\Program Files\LiteLauncher`，安装退出码 0；安装前使用 SQLite 在线备份保留用户数据库快照。
- 安装后的 `app.asar` 与构建产物 SHA256 一致：`5fb8dd4b668f5548b7f7f4b7c00552e048945fdb2f44a6924a28a735efbe1ff0`。
- 使用已安装程序和临时用户目录再次运行响应 E2E，两项通过；测试结束后重新启动常规用户实例。
- 安装记录：`artifacts/launcher-responsiveness-local-install.json`；安装后验证：`artifacts/launcher-responsiveness-installed-e2e.log`。
