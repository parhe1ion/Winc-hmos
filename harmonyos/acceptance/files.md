# OH-07、OH-08 文件选择与保存验证

2026-12-29 在 MateBook Pro 2in1 模拟器（HarmonyOS 7.0.0.130，API 26，ARM64）验证。独立调试包 `dev.winc.filesprobe` 使用 [Files.ets](../entry/src/main/ets/platform/Files.ets)、系统文档选择器和原生文件操作。DevEco CLI 构建、安装、启动通过，`bm dump` 确认已声明 `ohos.permission.FILE_ACCESS_PERSIST`。以下结果覆盖文件接口，编辑器的编码转换和冲突处理需另行验收。

## 复测步骤与结果

在「文档」下新建独立测试目录，准备 `文档 #1.txt` 和 `测试/src/文档 #1.txt`。只对这些副本执行写入和替换。

| 操作 | 模拟器结果 |
| --- | --- |
| 分别选择单文件和「测试」目录 | `FileUri.path` 还原中文、空格和 `#`，得到 `/storage/Users/currentUser/Documents/` 下的路径。原生层可用 `opendir` 打开目录，用 `open(O_RDWR)` 访问下级文件 |
| 依次取消选择文件、选择目录和另存为 | 三次均返回 `undefined`，之前记录的目录仍可恢复 |
| 保存原始 URI，强制停止应用并重启，调用 `restoreGrant` | 单文件和目录均能重新打开。把文件移走后，恢复返回 `undefined` |
| 调用 `revokeGrant`，清除本地记录后重新选择同一目录 | 撤销调用成功，重新选择后能读取 `src/文档 #1.txt` |
| 另存为 `Winc另存为 #1.txt`，再选择同名文件并确认替换 | 即使设置 `autoCreateEmptyFile = false`，新目标也已是零字节文件。选择已有文件时，系统确认替换后仍可读到写入前的原文 |

## 保存与授权限制

单文件和目录中的文件都能创建、同步及清理同级临时文件。直接用 `rename` 替换已有目标返回 `EACCES`（13）。用原文件句柄写入、调整长度并执行 `fsync` 后，重启读回的内容为 `保存2`，共 7 字节。原位覆盖无法保证原子性，保存失败时应保留未保存的编辑内容，允许用户另存。

本次模拟器对从未选择过的独立对照文件也允许读写。`checkPersistentPermission` 在持久化和撤销后均返回 `false`。应用只应恢复已保存的选择器 URI，撤销时还需清除对应会话记录。系统能否在撤销后拒绝访问，以及重启设备后的授权行为，留待真机验证。

接口依据见华为的[用户文件 URI 介绍](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/user-file-uri-intro)、[授权持久化](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/file-persistpermission)和[保存用户文件](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/save-user-file)。
