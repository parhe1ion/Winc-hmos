# OH-13、OH-14 模拟器独立工具验证

版本 10 主包接入外部 Git 和 OpenSSH，版本 11 接入桌面语言服务器。当前结果见 [Git 与 SSH 验收](git-ssh.md)和 [LSP 验收](lsp.md)。下文记录早期独立测试包。

2026-12-29 使用 macOS ARM64 做对照，在 MateBook Pro 2in1 模拟器（HarmonyOS 7.0、API 26、ARM64）运行独立调试包 `dev.winc.probes`。验证范围是工具进程、协议和 Winc 内核。

**独立包的技术路线**　保留 Winc 的编辑、进程管理和消息协议。随包工具使用绝对路径。Git 状态和差异用进程内库，SSH 把加密通道接到现有远程文件协议。模拟器应用按名称启动 `git`、`ssh`、`sh` 均返回 `ENOENT`，直接启动 `/bin/sh` 可用。macOS 对照环境四者都可启动。

## 在 Mac 上查看 Git

本机安装的 Winc 0.4.0 包含 `winc`、`winc-pty`，通过 [`git.path` 或 `PATH`](../../crates/winc-editor/src/git/locate.rs) 查找 Git。此次使用的是 Apple Git 2.54.0。先在「设置 → 模块」启用 Git，再打开真实仓库。使用 [VS Code 键位](../../crates/winc-keymap/src/presets.rs)时，按 `Control+Shift+G` 打开 Git 侧栏。默认 IDEA 键位下，`⌘0` 聚焦改动列表，`⌘9` 显示日志。

[工作区对照](project.md)使用 `git archive` 导出的快照，目录不含 `.git`。在真实仓库中验证时，[Mac Git 侧栏](images/mac-git.png)能看到 `feature/harmonyos-pc` 和任务卡提交历史。下表记录独立测试包的结果。

## 开发与验收结果

从空目录构建的 HAP 全新安装后，连续五次冷启动均通过[十项检查](../probes/src/lib.rs)。每次都从界面和日志读回 `END PASS`，未发现残留子进程。日志从 `BEGIN` 到 `END PASS` 用时 1.19～1.64 秒，包含故意等待超时的时间。复测后已卸载探针。

| 任务 | 工具来源与验证内容 | 超时和清理 |
| --- | --- | --- |
| OH-13 格式化 | [随包工具](../probes/src/helper.rs) 调用 Winc 的 `JsonStreamFormatter`。经 `Formatter::run` 和 `Document::apply_formatted` 保留中文、键顺序和大整数，拒绝过期结果，撤销恢复原文 | 正常上限 4 秒。故意挂起 10 秒的进程触发 600 毫秒超时，实测 629～688 毫秒后按 PID 确认进程已回收 |
| OH-13 Git | 主机 Git 创建隔离仓库。应用用 `gix 0.91.0` 读取 HEAD、索引与工作区，识别一个修改文件、一个未跟踪文件，与 `git status --porcelain` 一致。`winc_core::diff` 判定仅第二行有替换 | 预先取消后无结果，重新查询成功。4 秒触发协作取消，无外部进程。未测大型仓库和提交、推送 |
| OH-13 LSP | Winc `Client` 启动随包 JSON 测试服务，发送 `tru`，收到解析错误诊断与预设候选 `true`。真实第三方语言服务器需单独移植 | 补全上限 2 秒。悬停请求故意不应答，150 毫秒后客户端报告超时，服务端核对取消通知。关闭握手后退出码 0 |
| OH-14 终端 | [原版 winc-pty](../../crates/winc-pty/src/main.rs) 启动随包程序，从[终端画面](../probes/src/tty.rs)读回两次输入和尺寸 80×24、123×41。另开 `/bin/sh`，执行 `echo` 并读回结果 | 每轮上限 4 秒。Ctrl+C 触发 SIGINT，另一个 shell 执行 `exit 0`，均收到辅助进程关闭通知 |
| OH-14 SSH | [russh 0.67.1](../probes/src/ssh.rs) 通过内存流和本机 TCP 回环各跑一次。使用临时密钥验证双方身份，经 `Connection::over` 和 `remote::serve` 打开并保存文件，再编辑并由服务端断开 | 每轮上限 8 秒。断线后保存报错，磁盘保留上次保存内容，未保存修改仍可撤销。释放连接与运行时。未连接外部主机 |
| OH-14 插件 | 通过 Winc `Peer` 两次启动同一个随包协议测试程序，分别核对 `winc/initialize` 和 `winc/notify` 的本轮标记。未验证插件安装、界面和第三方代码执行 | 消息与退出各限 4 秒。关闭输入后两次退出码均为 0，进程已回收 |

测试包未申请额外权限。临时目录位于应用沙箱，使用完自动删除。两个 ELF 通过 `executableBinaryPaths` 声明，由系统解压。华为从 API 24 开放 [PC/2in1 随包二进制](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/hap-bin)。[NDK 使用限制](https://developer.huawei.com/consumer/cn/doc/harmonyos-references/guidance-on-ndk-libc-interfaces-affected-by-permissions) 列出可能受 SELinux 管控的 `openpty`，真机需重测。访问外网还需声明 [ohos.permission.INTERNET](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/permissions-for-all#ohospermissioninternet)，本地回环结果不能推断公网可用性。

接入 SSH 时，`russh` 的 `ChannelStream` 由 Tokio 任务持有和释放。Winc 的同步文件线程通过内存管道和 `SyncIoBridge` 收发数据，避免在缺少 Tokio 运行时的线程上执行通道析构。

## 复测

在仓库根目录运行[构建脚本](../probes/run.sh)。使用 Git、Python 3、仓库指定的 Rust 工具链和 `aarch64-unknown-linux-ohos` 目标、DevEco CLI 1.3.14-alpha、SDK 26.0.1。非默认 SDK 可将 `OHOS_SDK_ROOT` 指向含 `native/llvm` 的目录。只测主机时将 `build` 改为 `host`，脚本结束时会自动清理。

```sh
bash harmonyos/probes/run.sh build
# 进入脚本末尾打印的临时工程 /tmp/winc-tools-XXXXXX/hap
devecocli run --device "MateBook Pro" --skip-build
devecocli ui find 'text*=END PASS' --device "MateBook Pro" --timeout 12000
devecocli device app uninstall --device "MateBook Pro" --bundle dev.winc.probes
```

首次运行如弹出桌面图标提示，选择「不添加」。[测试页](../probes/Index.ets) 和 `WincTools` 日志均显示各项结果，四行 `CLI` 仅记录应用环境。复测后可删除本次脚本生成的临时工程。
