# 搜索后台恢复与截图缓存释放

日期：2026-10-19；本地 v1.1.23 候选修复，未发布线上。

## 已确认与修复

- 截图缓存的原有有效期为 1200ms，但过期后仍持有 NativeImage 和预览字符串引用。现在到期主动清理缓存引用；活动截图会话仍保留自己的图像。
- 取消预热、跨屏预热竞争时，迟到的结果可能重新写入或覆盖较新的缓存。现在写入前再次检查代次，只有最新且未取消的预热可以写回。
- 搜索 worker 未监听异常退出，请求可能等到 2 秒超时，后续继续使用失效线程。现在退出/错误立即结束等待，超时会清退线程；后续查询重建线程并同步状态。已有主线程备用搜索路径保留，重复故障恢复设有冷却。
- 并发查询现在共享一次状态同步，并只确认实际发送的版本，避免同步期间的新变化被误认为已发送。postMessage 抛错会立即清理请求及计时器。

## 验证与交付

- 修改前 5 个故障测试失败；修复后 8 个资源生命周期和故障测试通过。
- 完整回归 329 项通过：`artifacts/background-resources-regression.log`。
- 搜索故障恢复 E2E 通过，测试仅终止临时实例的搜索 worker，随后确认新线程健康且搜索结果一致：`artifacts/search-worker-recovery-e2e.log`。
- 截图直接贴图 E2E 通过，显示尺寸差在既有 2 DIP 容差内：`artifacts/background-resources-capture-e2e.log`。
- 已备份用户数据库，静默覆盖到 `D:\Program Files\LiteLauncher`，安装退出码 0；安装后的 app.asar 与构建 SHA256 一致。
- 安装后搜索故障恢复 E2E 再次通过，并已启动常规用户实例：`artifacts/search-worker-recovery-installed-e2e.log`、`artifacts/background-resources-local-install.json`。

释放缓存引用不等同于操作系统立即回收工作集；未据此宣称具体内存降幅。测试覆盖这些故障路径，不代表用户原有的所有偶发卡顿均已复现。
