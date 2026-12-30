# OH-07、OH-08 文件授权与保存

## 需要哪些权限

Winc 在 PC 上从系统选择器获取用户选定的本机文件或目录。版本 10 的[主包](../entry/src/main/module.json5)同时声明了选择器持久授权和 PC 开发工具使用的受限权限。工程的最低兼容版本为 API 26。

| 使用场景 | 当前处理 | 申请要求 |
| --- | --- | --- |
| 打开文件、打开目录、指定另存位置 | `DocumentViewPicker` 返回临时读写授权。只接受 `file://docs/` 本机 URI，路径由 `FileUri.path` 解析 | 用户在选择器确认。取消不改变当前文档 |
| 退出后恢复 | [清单](../entry/src/main/module.json5)声明 `ohos.permission.FILE_ACCESS_PERSIST`，选择后调用 `persistPermission`，重启时用原始 URI 调用 `activatePermission` 并检查可读性 | 仅适配 API 12 及以上的应用在本地调试时可以直接声明。上架前仍须申请 ACL 权限 |
| 通过命令行工具直接操作用户目录、创建软链接等 | 主包声明 `ohos.permission.READ_WRITE_USER_FILE`、`ohos.permission.CUSTOM_SANDBOX`，远程连接使用 `ohos.permission.INTERNET` | 受限权限须由对应的签名 Profile 支持。已在 HAD-W32 调试包验证，发行申请和审核另行处理 |

依据为华为[文件授权持久化](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/file-persistpermission)、[受限开放权限](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/restricted-permissions)、[保存用户文件](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/save-user-file)与 [fileShare 接口](https://developer.huawei.com/consumer/cn/doc/harmonyos-references/js-apis-fileshare)。本次没有提交权限申请。

[选择器](../entry/src/main/ets/platform/Files.ets)无法持久化时会提示本次会话有效。[恢复流程](../../crates/winc-app/src/ohos/recovery.rs)复核 URI、路径和文件类型。授权失效时跳过原文件，已保存的草稿以未命名文档打开。按 `Ctrl+Shift+Alt+Backspace` 并确认后，应用关闭已保存文件、清除工作区授权，保留未命名草稿。仍有修改的已命名文件须先保存或明确放弃。系统撤销失败的 URI 只用于重试，直至确认成功、系统报告未持久化，或用户再次选择它。

## Git、SSH 和终端

本地克隆前在系统选择器选择目标父目录。打开关联工作树时，应用还会检查 `.git` 文件指向的工作树元数据和 `commondir`，目录不在授权范围内时拒绝操作。显式选择的 SSH 私钥在使用前复核路径，撤销访问时清除该选择并取消相关连接。远程工作区通过已认证的远端服务访问。

撤销前需要关闭本机终端。切换本地项目时，已有终端按桌面流程处理，有运行中任务时按设置确认。应用对文件树、Git 目标和所选密钥的检查只约束这些入口。外部 Git、Hook、SSH 配置和用户在终端输入的命令仍按操作系统实际授予的权限运行。撤销选择器记录不会移除签名权限，也不会终止已经独立运行的外部命令。

## 启动和撤销实测

- 在版本 6 上[取消撤销](images/hmos-grant-cancel.png)保留当前项目。确认撤销并重启后，[文件树和已保存文件均关闭](images/hmos-revoked.png)，保留两份未命名草稿及原型自带的示例。重新选择同一目录后可以再次打开文件。
- 通过通用设置[关闭「恢复上次的会话」](images/hmos-restore-off.png)后，下一次启动不再重新激活文件或目录，[只恢复未保存的草稿](images/hmos-no-restore.png)。未激活的 URI 保留在私有目录，供手动撤销。
- 在 IDEA 键位方案下，使用 [Winc 命令面板](images/hmos-open-palette.png)中的「打开」「打开目录」「另存为」会唤起各自的系统选择器。

## 对照实测

使用本机 Winc 0.4.0 和 MateBook Pro 2in1 模拟器。两端分别打开测试副本，原文为 `第一行，中文\r\n第二行\r\n`，在文件头插入 `Winc42` 后保存。按字节读回，三组 SHA-256 在两端均相同。带 BOM 的文件以 BOM 开头，三个样例均保留 CRLF。

| 文件 | 字节数 | 两端相同的 SHA-256 |
| --- | ---: | --- |
| UTF-8 | 37 | `b169b0c3e5c7d2aa0005a537aa76cb0288a525583ba8a5985cc7c74b1fa4d981` |
| UTF-8 BOM | 40 | `f29f4eb2abc985b26d95f1ce76252b3dfa85e207f652f0b71be4f8213513a4ea` |
| GBK | 28 | `cdc95a9e5ce27459b73fe211000f540ed15174d243099bbd04ec7b247a22d4cc` |

- 两端状态栏均显示 GB18030。外部工具将 `6-conflict.txt` 改为 `external copy changed\n` 后，两端保存都要求确认。选择比较后左侧为磁盘版本，右侧保留编辑中的内容，差异均为增加一行、删除一行，磁盘保持外部版本。见[两端截图](project.md)。
- 选择包含空格、中文和 `#` 的目录可展开并打开子文件。单独选择目录外的 `single #1.txt`，保存后强制停止应用，重新打开再编辑并[另存为](images/hmos-saveas.png) `winc-copy.txt`。原件与副本均为 39 字节，SHA-256 为 `ed697b59733a286cc42772511010093f5d39a0e71ea7ac295bc64a7188792d83`。
- 独立接口测试中，取消文件、目录、另存为均保留先前选择。移动文件后重新激活未能恢复原路径。撤销后可以重新选择同一目录。`autoCreateEmptyFile = false` 时系统仍可能预建空文件。选择已有文件并确认替换后，应用写入前仍能读到原文。

## 写入失败与恢复

模拟器的公共文档目录允许创建同级临时文件，`rename` 替换原文件返回 `EACCES`。因此[文档保存](../../crates/winc-backend/src/fs/save/document.rs)先在私有目录同步新内容和已有原文，核对文件身份、版本和链接数，再用原文件句柄写入、按需截短并同步。新建文件要求目标不存在。写入失败会尝试回滚，无法回滚时保留副本。**原位写入不保证断电时的原子性。** 使用测试副本验收，重要文件另保留备份。

重启时[恢复副本](../../crates/winc-app/src/ohos/recovery/copies.rs)将完整、可无损解码且不超过 16 MiB 的副本导入为可另存的未命名草稿。原文与新内容分开命名。未完成、异常或过大的副本留在私有目录并提示。主机测试覆盖回滚失败、截短、只读文件、外部替换、重复导入、GBK 与 BOM、分栏草稿和部分撤销失败。

```sh
cargo test --locked -p winc-backend --lib fs::save
cargo test --locked -p winc-app --features embedded --lib ohos::
```

## 真机验收范围

HAD-W32 上通过系统选择器新建并授权克隆父目录，在子目录内完成写入。同版本覆盖后恢复了仓库、标签和文件内容。清理时，本机终端能删除测试子目录，删除所选的父目录返回 `Operation not permitted`，系统文件选择器可以删除这个空目录。此行为只代表本次系统与签名组合。

独立测试包在模拟器中还可以访问从未选择的对照文件，`checkPersistentPermission` 在持久化和撤销后均返回 `false`。现有测试能验证应用限制访问路径和恢复记录的行为。真机仍需分别检查未选择路径、授权子目录、撤销后重新打开、设备重启及卸载重装，并复测目标文件系统的替换与断电恢复。
