# Winc 鸿蒙 PC 适配方案

**整套工作区共用桌面 UI，鸿蒙只接系统接口。** 主包 `dev.winc.cpui` 0.4.0（11）支持单窗口编辑、外部 Git、终端、SSH 工作区和外部语言服务器。HAD-W32 真机已从版本 10 [覆盖升级到版本 11](acceptance/lsp.md#主包覆盖升级)。主包与完成 LSP 验收的独立调试包使用相同的 `libentry.so` 机器码段。发行签名仍待验收。

[分阶段任务卡](TASKS.md) · [LSP 使用与验收](acceptance/lsp.md) · [LSP 界面对照](acceptance/lsp.html) · [Git 与 SSH 真机验收](acceptance/git-ssh.md) · [真机与 Mac 截图](acceptance/git-ssh.html) · [滑动对照八组画面](acceptance/compare.html) · [Mac 与鸿蒙实测对照](acceptance/project.md) · [文件权限与保存](acceptance/files.md) · [模拟器运行记录](acceptance/runtime.md) · [开发工具验证](acceptance/tools.md)

## 系统支持范围

本仓库默认面向 HarmonyOS PC 的 ARM64 设备。主包目标为 API 26、设备类型为 `2in1`。Rust 目标 `aarch64-unknown-linux-ohos` 也用于 OpenHarmony。

2026 年 12 月 30 日在独立副本中试编译 OpenHarmony。使用 OpenHarmony SDK 26.0.1.130，将 `runtimeOS` 设为 `OpenHarmony`，编译和目标 SDK 设为 `26.0.1`，最低兼容版本保留 `26.0.0`，原生编译器选 `Original`。OpenHarmony 的模块配置不接受 `easyGo`，因此仅在试验副本中移除了该字段。相同的应用源码生成了未签名 HAP，包内 `compileSdkType` 为 `OpenHarmony`。尚未在 OpenHarmony 发行版上验证安装、窗口、数字键输入、文件权限及外部工具。

## 架构

```text
macOS、Linux、Windows                      HarmonyOS PC
   winit 窗口与事件循环                  UIAbility + XComponent
           │                          Node-API + winc-ohos
           │                                  │
           │                          winc-app 的 ohos 模块
           │                                  │
           └──────── winc-app 的 App、命令和 view ──┘
                             │
              winc-layout、winc-editor、winc-core
                             │
                      CPUI 绘制工作区
                             │
           桌面窗口缓冲区  /  鸿蒙 NativeWindow
```

- [共享界面](../crates/winc-app/src/view.rs)包含[标签栏](../crates/winc-app/src/view/workspace/top_bar.rs)、[文件树](../crates/winc-app/src/view/workspace/sidebar.rs)、[文档查找](../crates/winc-app/src/view/find_bar.rs)、[项目搜索](../crates/winc-app/src/view/workspace/search_dialog.rs)和[状态栏](../crates/winc-app/src/view/status.rs)。四端执行同一套布局、命中测试和命令。窗口按钮、原生菜单与弹窗、字体、快捷键和可用系统服务会有差异。
- [窗口接入](../crates/winc-app/src/app/embedded.rs)为现有 `App` 提供事件队列、定时唤醒和绘图表面。后台打开、索引和搜索通过原有消息处理路径更新工作区。失去表面时保留标签、选区和文档。
- [鸿蒙宿主](entry/src/main/ets/pages/Index.ets)负责窗口、键鼠、输入法、系统剪贴板和文件选择器。[Rust 入口](../crates/winc-ohos/src/lib.rs)在仓库内部只依赖 `winc-app`。[ohos 模块](../crates/winc-app/src/ohos.rs)负责系统事件转换、授权和恢复，随 `embedded` 特性编译。
- [绘制与提交](entry/src/main/cpp/napi_init.cpp)使用 `cpui-render 0.4.3` 离屏缓冲区，等待 NativeWindow 可写后按行跨度复制 BGRA 像素。ArkTS 不搬运图像。当前为 UI 线程同步绘制和整帧复制，真机性能需要单独测量。

## 如何判断界面差异

Winc 使用 CPUI 自绘。对照时先统一窗口的逻辑尺寸、缩放换算、字体、键位方案、项目和会话。键位方案决定默认的项目搜索位置，输入法消费按键的顺序会影响快捷键判定，启动时恢复的状态会影响文件树展开和光标位置。这些因素都会改变交给绘制层的内容。相同状态下，先核对布局与命中位置，再检查字形和最终提交的像素。

标签栏、文件树、搜索、状态栏、Git 面板、SSH 对话框和终端都由同一个 `winc-app` 绘制。克隆表单共用[位置检查与提示](../crates/winc-app/src/view/dialog.rs)，本地目录选择交给系统。基线对照用 `git diff 8095a0aee -- crates/winc-app/src/view crates/winc-layout`。

## Git、终端和远程开发

- 启动页可直接选择「克隆仓库」或「连接到 SSH 主机」。本地仓库可用「打开目录」进入，选择包含 `.git` 的项目。三个模块默认开启。覆盖旧包后若入口缺失，先到「设置 → 模块」检查 Git、终端和远程开发，应用保留配置中已写入的关闭值。
- [登录环境](../crates/winc-editor/src/tools/shell/environment/harmony.rs)在用户主目录运行交互式登录 zsh。Git 优先按已有的 `git.path` 设置定位，未指定时按 `PATH` 查找。SSH 按名调用 `ssh`。保留绝对路径顺序，末尾补入已存在的 `~/.harmonybrew/bin`、`~/.local/bin`、`~/bin`、`/usr/local/bin`、`/usr/bin`、`/bin`、`/system/bin`。登录环境加载失败时沿用应用环境并补齐目录。终端内临时设置的变量、别名或函数无法保证被新进程继承。
- [桌面 Git](../crates/winc-app/src/app/git.rs)和[远程工作区](../crates/winc-app/src/app/remote.rs)沿用现有命令、后台任务、认证对话框和服务协议。HAP 随包提供 `winc-askpass` 和 `winc-pty`。Git 与 OpenSSH 由设备提供。SSH 远程终端通过已连接的 `winc-server` 分配伪终端。鸿蒙不建 OpenSSH 控制套接字，独立的 Git 操作可能分别要求认证。
- 文件选择器控制本地工作区、克隆位置和显式选择的密钥。权限范围及外部程序的访问边界见[文件授权](acceptance/files.md)。

## 语言服务器

1. 在项目所在的主机安装该平台可执行的语言服务器。可在新开的登录终端核对命令，例如 `command -v emmylua_ls` 和 `emmylua_ls --version`。HAP 不内置或下载语言服务器。
2. 本地用「打开目录」授权项目。只打开一个文件时，Winc 不会把它的父目录交给语言服务器。SSH 项目使用远端的程序和文件路径。
3. 在「设置 → 模块」将语言服务器设为自动或开启。旧配置中明确保存的关闭值会保留。在设置里搜索语言名称，给该语言填写命令，例如为 Lua 填写 `emmylua_ls`。也可以在全局配置的 `lsp.commands` 中添加 `"lua": "emmylua_ls"`。SSH 工作区可覆盖该主机的命令。
4. 打开源文件，核对提示中的项目和程序后再允许启动。Winc 检查它代为打开和修改的本地文件，外部程序自身仍受系统授予它的权限约束。

[语言服务器验收记录](acceptance/lsp.md)包含诊断、补全、撤销、悬停、跳转、重命名和 SSH 恢复步骤。

## 运行

开发主机为 macOS ARM64，使用 Rust 1.99.1、DevEco CLI 1.4.0-30.5、HarmonyOS SDK 26.0.1。工程目标及最低兼容版本均为 API 26，支持 ARM64 2in1。以下为模拟器步骤，设备序列号以本机为准。

```sh
rustup target add aarch64-unknown-linux-ohos
devecocli emulator list
# 仅在模拟器尚未启动时执行
devecocli emulator start "MateBook Pro"
hdc list targets
cd harmonyos
devecocli check arkts
devecocli run --device 127.0.0.1:15533
```

[Hvigor](entry/hvigorfile.ts) 在 PreBuild 前运行 Cargo，生成两个辅助程序和 `libwinc_ohos.a`。[CMake](entry/src/main/cpp/CMakeLists.txt) 负责链接 `libentry.so`。自定义 SDK 时将 `OHOS_SDK_ROOT` 指向含 `native/llvm` 的目录。

- 默认构建调用 `cargo run --locked -p xtask -- server`，用 rustup 准备当前构建机支持的远端目标。首次构建需要下载目标标准库。离线打包可设置 `WINC_SERVER_DIR`，指向与客户端协议一致、含 `winc-server-系统-架构` 文件的可信目录。
- 采用桌面发布下载方式时，同时提供 `WINC_REMOTE_SERVERS` 清单与 `WINC_UPDATE_CHANNELS` 下载通道。清单优先，首次连接按需下载并校验大小及 SHA-256。
- 调试包使用 `devecocli build`，发布构建使用 `devecocli build --build-mode release`。输出目录为 `entry/build/default/outputs/default/`，不同构建模式会覆盖同名产物。真机需要包含对应设备和受限权限的调试签名。Release 构建配调试签名时，实测无法启动随包程序。发行包需要单独验证。
- 用测试副本验证文件操作，删除文件会在确认后永久删除。

默认使用桌面 Winc 的 IntelliJ IDEA 键位。未打开项目时，点开始页的「打开文件」或「打开目录」。已经打开项目时，可以用命令面板搜索「打开」「打开目录」或「另存为」。系统选择器由鸿蒙提供。设置里的「快捷键」可以切换方案。

| 操作 | 默认 IDEA 键位 | 选用 VS Code 键位 |
| --- | --- | --- |
| 命令面板 | `Ctrl+Shift+A` | `Ctrl+Shift+P` |
| 打开文件、打开目录 | 开始页或命令面板 | `Ctrl+O`、依次按 `Ctrl+K` 和 `Ctrl+O` |
| 新建、保存、关闭标签 | `Alt+Insert`、`Ctrl+S`、`Ctrl+F4` | `Ctrl+N`、`Ctrl+S`、`Ctrl+W` |
| 快速打开、当前文件查找、项目搜索 | `Ctrl+Shift+N`、`Ctrl+F`、`Ctrl+Shift+F` | `Ctrl+P`、`Ctrl+F`、`Ctrl+Shift+F` |
| 格式化 JSON、撤销 | `Ctrl+Alt+L`、`Ctrl+Z` | `Ctrl+Shift+I`、`Ctrl+Z` |

关闭本机终端并处理未保存文件后，可按 `Ctrl+Shift+Alt+Backspace` 撤销本机授权。远程会话独立管理。插件、调试器和自动更新尚未开放。终端中 Git 的交互式提交沿用用户自己的编辑器，鸿蒙没有桌面版 `winc --wait` 入口。

## 工作量判断

以一名熟悉 Rust、Winc 和鸿蒙的开发者从桌面主线开始计算。每行是累计人日，包含对应的调试和对照验收。估算用于排期，不能作为已消耗或剩余工时。

| 交付目标 | 累计投入估算 | 主要变量 |
| --- | ---: | --- |
| CPUI 首帧与交互原型 | 1～3 人日 | 交叉编译、字体、窗口缓冲区 |
| 共享工作区与本地编辑可用 | 10～20 人日 | 输入法、命令分发、文件授权、保存恢复 |
| 本地编辑试用版 | 25～45 人日 | 多机型验证、焦点与缩放、异常恢复、性能与签名 |

估算不含工具移植、审批及第三方服务联调。发行签名、设备重启后的授权、更多机型和真机长时间性能仍需单独验收。
