# Winc 鸿蒙 PC 渲染原型

[分阶段任务卡](TASKS.md) · 第一阶段已在 MateBook Pro 2in1 模拟器通过。原型支持单击选行和鼠标滚轮浏览，展示随构建嵌入的 [selection.rs](../crates/winc-core/src/editing/selection.rs)。暂不支持编辑或打开其他文件。

## 如何运行

本次使用 macOS ARM64、DevEco Studio 的 HarmonyOS SDK 26.0.1、DevEco CLI 1.3.14-alpha 和仓库指定的 Rust 1.99.1。工程仅构建 `arm64-v8a`，包名为 `dev.winc.cpui`。在仓库根目录执行以下命令，设备名按本机列表调整。

```sh
rustup target add aarch64-unknown-linux-ohos
devecocli emulator list
# 模拟器尚未启动时执行
devecocli emulator start "MateBook Pro"
cd harmonyos
devecocli run --device "MateBook Pro"
```

[CMake](entry/src/main/cpp/CMakeLists.txt) 调用 Cargo 构建 `winc-ohos` 的 release 静态库，随 `libentry.so` 打进调试 HAP。模拟器使用未签名包。真机安装和发行签名留待后续验证。

## 渲染路径

1. [ArkTS 页面](entry/src/main/ets/pages/Index.ets) 使用 XComponentController 获取 Surface ID、物理尺寸和显示密度，通过 Node-API 传递尺寸和输入事件。
2. [Rust 原型](../crates/winc-ohos/src/lib.rs) 复用 `winc-syntax` 和 `winc-theme`，用原版 `cpui-render 0.4.3` 的 `Renderer::offscreen_with` 绘制可见行。窗口尺寸不变时复用渲染器。
3. [原生窗口](entry/src/main/cpp/napi_init.cpp) 获取 NativeWindow，申请 BGRA 缓冲区并等待合成器释放。按实际行跨度复制快照，提交成功后记录 `WincCPUI` 日志。像素全程留在原生层。

## 第一阶段验收记录

MateBook Pro 模拟器运行 HarmonyOS 7.0.0，API 26，屏幕 3120 × 2080，显示密度 1.90。以下尺寸均为绘制区域的物理像素。

| 操作 | 实测结果 |
| --- | --- |
| 构建、安装、启动 | DevEco CLI 报告 `Smoke: PASS`。窗口显示 2090 × 1324，首行是中文注释，第 9 行为初始选区 |
| 单击第 18 行后滚动 | 选区移动到 `pub fn point`，首个可见行从第 1 行变为第 7 行，状态栏仍显示第 18 行 |
| 双击标题栏最大化并还原，共三轮 | 每轮收到 3120 × 1885 和 2090 × 1324 的提交记录。最大化可见更多行，字号保持一致 |
| 最小化并恢复 | 同一进程重新提交画面，滚动位置、选区保持。最终测试进程的 `WincCPUI` 日志无提交错误 |

在仓库根目录运行 `cargo test --locked -p winc-ohos` 可验证离屏重绘、选行、滚动边界和异常尺寸。模拟器上的帧提交可通过 `hdc -t <设备序列号> shell hilog -x -T WincCPUI` 查看，按本次应用进程过滤。

## 适用范围

原型仅验证单窗口和内置文本。当前在 UI 线程同步绘制并复制整帧，尺寸变化时会重建渲染器。字体路径取自该模拟器。依赖仍会尝试动态加载 X11、Fontconfig，模拟器上加载失败后可用显式字体路径正常绘制。后续需评估避免这些探测、复用字体缓存和降低整帧复制开销。真机性能、输入法及文件权限尚未验证。
