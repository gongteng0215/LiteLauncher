# 回滚后重复拼接标题和表单

用户确认：截图中途有向上回滚。实际输出重复了标题和表单；诊断最后一次匹配为向上 726px，而此次未记录输入方向切换。不能只检查输出变长。

修复：

- 没有新的滚轮方向依据时，每次重新比较上下两个方向，不把上一次匹配方向当作限制。方向依据按观测消费，静止帧也清除旧依据。
- 始终把零位移作为候选，避免远程重新编码后将静止画面误判成大幅移动。
- 匹配特征排除两侧边框和滚动条，导出的原始图像边缘不变。
- 为已经采集的位置保留最多 8 份紧凑特征，包含最初位置。回到已知位置只更新当前位置，不再追加图片；当前已知位置的编码波动也不增加帧数。缓存不持有历史全屏位图，内存估算包含这些特征。

验证：

- 新增远程静止重编码回归，修复前失败；新增带固定滚动条的往返测试，正确返回原坐标且不扩大已采集范围。
- 隔离浏览器经过缩放、JPEG 压缩，向下到底→向上回到开头→再向下到底，60 次移动、0 拒绝；图片高度等于选区加单次最大滚动距离，固定标题的颜色标记只出现一次。
- 实际 UU 帧以 150% 缩放回放，六次上下位置变化后，物理高度保持 1265px，只有 3 个输出片段，4 次复用已采集位置；额外同位置 JPEG 重编码后仍能复制。最终剪贴板为 1160×843。
- 缓存边界验证：100 个位置最多保留 8 份特征，签名不保留原始位图。

证据：artifacts/long-revisit-before.log、artifacts/long-revisit-stitch.log、artifacts/long-revisit-coordinator.log、artifacts/long-revisit-actual-pipeline.json、artifacts/long-revisit-e2e.log。

本轮仍是 v1.1.24 本地测试构建，未发布线上。实时 UU 原生采样需覆盖后由用户复测；回放和隔离网页测试不能代替该验收。

最终检查：347 项回归检查通过，构建成功。打包程序的往返滚动和无法匹配时安全退出两项针对性流程通过；实际 UU 帧的双向回放也通过。安装包内 11 份运行文件与构建产物逐字节一致。

打包证据：artifacts/long-revisit-regression.log、artifacts/long-revisit-final-e2e.log、artifacts/long-revisit-package-verification.json、artifacts/long-revisit-packaged-e2e.log、artifacts/long-revisit-actual-packaged-pipeline.log。安装包 SHA256：6c7c258261893b12c3eb4f206403e8c14f5047c32f4d1868e401ad984b34f6fa。

本机覆盖安装完成：安装器退出码 0，D:\Program Files\LiteLauncher\resources\app.asar 与本轮已测试包哈希一致（029C5A4DD898CD0DE762E266E3C74FC70CF9B0EB2B1D868FE9472BCCE871BE68），4 个解包文件校验通过。已重启，主进程 PID 18100，响应正常。数据库安装前备份通过完整性检查；记录见 artifacts/long-revisit-local-install.json。
