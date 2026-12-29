# Winc 鸿蒙 PC 适配方案

**整套工作区共用桌面 UI，鸿蒙只接系统接口。** 这条路线已在 MateBook Pro 2in1 模拟器跑通。用本机 Winc 0.4.0 打开相同的源码快照，能逐项对照标签、文件树、查找、搜索结果、跳转和状态栏。当前交付范围为单窗口、单个授权目录下的本地编辑。真机与发布签名另行验收。

[分阶段任务卡](TASKS.md) · [滑动对照八组画面](acceptance/compare.html) · [Mac 与鸿蒙实测对照](acceptance/project.md) · [文件权限与保存](acceptance/files.md) · [模拟器运行记录](acceptance/runtime.md) · [开发工具验证](acceptance/tools.md)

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

在仓库根目录执行 `git diff --exit-code 8095a0aee HEAD -- crates/winc-app/src/view.rs crates/winc-app/src/view crates/winc-layout`，可核对本次适配与桌面基线的视图和布局源码。当前版本这三处没有差异。

## 运行

已验证的环境为 macOS ARM64、Rust 1.99.1、DevEco CLI 1.3.14-alpha、HarmonyOS SDK 26.0.1 和 HarmonyOS 7.0 API 26 的 ARM64 2in1 模拟器。工程的目标及最低兼容版本均为 26.0.0。以下命令在仓库根目录执行，设备序列号以本机列表为准。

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

[CMake](entry/src/main/cpp/CMakeLists.txt) 调用 Cargo 构建静态库并链接进 `libentry.so`。包名为 `dev.winc.cpui`。调试包由 `devecocli run` 构建，Release 包使用 `devecocli build --build-mode release`。两者写入相同的 `entry/build/default/outputs/default/entry-default-unsigned.hap`，同时保留时需分别复制。模拟器可使用未签名包。请用测试副本验证保存和文件树操作，删除文件会在确认后永久删除。

默认使用桌面 Winc 的 IntelliJ IDEA 键位。未打开项目时，点开始页的「打开文件」或「打开目录」。已经打开项目时，可以用命令面板搜索「打开」「打开目录」或「另存为」。系统选择器由鸿蒙提供。设置里的「快捷键」可以切换方案。

| 操作 | 默认 IDEA 键位 | 选用 VS Code 键位 |
| --- | --- | --- |
| 命令面板 | `Ctrl+Shift+A` | `Ctrl+Shift+P` |
| 打开文件、打开目录 | 开始页或命令面板 | `Ctrl+O`、依次按 `Ctrl+K` 和 `Ctrl+O` |
| 新建、保存、关闭标签 | `Alt+Insert`、`Ctrl+S`、`Ctrl+F4` | `Ctrl+N`、`Ctrl+S`、`Ctrl+W` |
| 快速打开、当前文件查找、项目搜索 | `Ctrl+Shift+N`、`Ctrl+F`、`Ctrl+Shift+F` | `Ctrl+P`、`Ctrl+F`、`Ctrl+Shift+F` |
| 格式化 JSON、撤销 | `Ctrl+Alt+L`、`Ctrl+Z` | `Ctrl+Shift+I`、`Ctrl+Z` |

鸿蒙的文件授权可以用 `Ctrl+Shift+Alt+Backspace` 撤销，确认后关闭已保存文件，保留未命名草稿。Git、LSP、终端、SSH、插件、调试和自动更新暂未在主包开放。Mac 版通过 `PATH` 或 `git.path` 查找[本机 Git](../crates/winc-editor/src/git/locate.rs)，模拟器中不能假设已安装这些工具。

## 工作量判断

以一名熟悉 Rust、Winc 和鸿蒙的开发者从桌面主线开始计算。每行是累计人日，包含对应的调试和对照验收。估算用于排期，不能作为已消耗或剩余工时。

| 交付目标 | 累计投入估算 | 主要变量 |
| --- | ---: | --- |
| CPUI 首帧与交互原型 | 1～3 人日 | 交叉编译、字体、窗口缓冲区 |
| 共享工作区与本地编辑可用 | 10～20 人日 | 输入法、命令分发、文件授权、保存恢复 |
| 本地编辑试用版 | 25～45 人日 | 多机型验证、焦点与缩放、异常恢复、性能与签名 |

独立工具移植、平台审批等待和第三方服务联调另计。下一步优先完成真机权限和数据安全验收，再决定是否需要更高权限与外部工具。
