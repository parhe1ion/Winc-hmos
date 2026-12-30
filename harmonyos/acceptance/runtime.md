# 2in1 运行记录

MateBook Pro 模拟器，HarmonyOS 7.0.0.130，API 26，ARM64。屏幕为 3120 × 2080，显示密度 1.90。开发主机是 macOS ARM64。本页记录版本 9 及以前的模拟器与本机结果。版本 10 的安装、覆盖升级和工具验证见[真机记录](git-ssh.md)。

## OH-01 至 OH-03 渲染

只读原型位于 `eb3631fdc`。`devecocli run` 完成构建、安装和启动检查。默认绘制区域为 2090 × 1324 物理像素，显示 `selection.rs` 的中文注释、行号、Rust 高亮、选区与光标。单击第 18 行后滚动，可见首行从 1 变为 7，选中行仍为 18。连续最大化并还原三轮，日志分别提交 3120 × 1885 和 2090 × 1324。最小化恢复后同一进程保留选区和位置。

共享桌面工作区继续使用 [XComponent 与原生缓冲区](../entry/src/main/cpp/napi_init.cpp)，通过 [App](../../crates/winc-app/src/app/embedded.rs) 实际绘制整个窗口。见[对照截图](project.md)。

## OH-04 至 OH-06 编辑与输入

| 场景 | 结果 |
| --- | --- |
| 键盘编辑 | [Mac](images/mac-keys.png) 和 [鸿蒙](images/hmos-keys.png) 的 `7-check.txt` 保存后均为 `a\ncEnglish 中文\n`，共 2 行 14 个字符，18 字节。SHA-256 均为 `e7dda9ce0f8bab5fa0702fb538d0878ab26d88415e2e8fb6593eca23ebc4a796` |
| `Ab\t中文🧑‍💻é文Z` | [拖选](images/hmos-mixed.png)与 [Mac 扩选](images/mac-mixed.png)得到相同范围。复制到[新标签](images/hmos-paste.png)保留组合字符。主机测试覆盖滚动、缩放与表面重建 |
| 系统剪贴板 | 读取发生在用户执行粘贴时。剪切等到系统写入成功再删除。主机测试对照桌面版的整行、多选区、连续粘贴和查找框操作，验证拒绝、过期及重复回执 |
| 中文候选 | 键入 `zhongwen` 后退格只删除最后的 `n`。[候选窗](images/hmos-ime.png)仍在，按 Esc [取消](images/hmos-cancel.png)不改正文。再次输入并用空格[提交](images/hmos-commit.png)，只插入一次「中文」，一次[撤销](images/hmos-revert.png)恢复原文 |
| 窗口与光标 | 最大化后在第 53 行组词，滚动后候选窗随插入点移动，还原窗口后仍对应当前行。宿主从实际排版位置计算屏幕像素坐标，输入法上下文使用 UTF-16 偏移 |
| 关闭标签 | 默认 IDEA 键位使用 `Ctrl+F4`，VS Code 键位使用 `Ctrl+W`。修改后关闭出现[未保存提示](images/hmos-close.png)。取消保留草稿，明确放弃后才关闭 |

参考华为[自绘编辑框接入输入法](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/use-inputmethod-in-custom-edit-box)、[轴事件](https://developer.huawei.com/consumer/cn/doc/harmonyos-references/ts-universal-events-axis)与[剪贴板读取权限](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/get-pastedata-permission-guidelines)。PC/2in1 端的剪贴板设置可由用户在系统隐私设置中修改。

## OH-11 模拟器性能预验

版本 9 调试包，Rust 使用优化构建，默认窗口。使用 100 MiB 的文本副本，819,200 行，每行含换行符 128 字节。主机在连续运行期间也有编译任务。

| 项目 | 模拟器实测结果 |
| --- | --- |
| 5 次强制停止后冷启动 | 仅打开 JSON 和大文件两个标签，大文件处于活动状态。执行 `aa start` 前到首次提交的中位数 285 ms，范围 280～289 ms。首次绘制和提交中位数 20.251 ms |
| 同 5 次启动，恢复大文件 | 活动文档从等待读取到内容就绪的中位数 43 ms，范围 30～100 ms。包括事件处理时间，项目索引单独在后台运行 |
| 共享工作区连续运行 1,807 秒 | 进程号未变。4,368 次滚轮输入，273 次往返切换标签，15 次最小化后恢复。测试结束后强制停止并重启，大文件恢复到[第 4,561 行](images/hmos-large-restored.png)，[未保存 JSON](images/hmos-json-restored.png) 仍为九行，选区为 74 个字符 |
| 滚动期间的 18,415 条绘制与提交记录 | P50 为 5.117 ms，P95 为 8.670 ms，P99 为 12.404 ms。第 228 轮有一帧耗时 322.791 ms，其余均低于 42 ms。采样日志中未出现提交失败或超时 |
| 同一进程的常驻内存 | 首次采样 250.6 MiB，结束时 286.7 MiB，`VmHWM` 峰值 304.6 MiB |

测试前、结束时和重启后两份原件的 SHA-256 均未变化。大文件为 `759cb8d9aff7ae759a617dc68d467bcf959767c616762603cb3d5543a18dfce2`，单行 JSON 为 `21d48a7a471b759a1ce54a5a04868a46045115c28e35957953583ac3885a7bdb`。

每轮向编辑区发送 16 次滚轮事件，间隔 220 ms，随后切至 JSON 标签再切回。每两分钟最小化并恢复，逐轮核实前台窗口、进程号和内存。取第一条滚轮事件至末次输入后 220 ms 范围内的调试日志。计时从调用 `winc_draw` 前开始，到 `NativeWindowFlushBuffer` 成功返回，包含绘制、等待缓冲区和像素复制。屏幕实际呈现时刻、输入延迟和真机刷新率仍需另外测量。

### 复测大文件和草稿

1. 在仓库根目录运行 `python3 harmonyos/acceptance/soak.py --samples`，把[脚本](soak.py)输出目录中的两个测试文件放到模拟器的文档目录。
2. 打开调试包，使用默认窗口和展开的文件树。只保留两个标签，左边是 `5-data.json`，右边是 `large-100m.txt`。格式化 JSON，保持九行内容未保存，再切回大文件。
3. 运行 `python3 harmonyos/acceptance/soak.py --device 127.0.0.1:15533`，序列号以 `hdc list targets` 为准。默认测试 1,800 秒，可以用 `--seconds 15` 先检查标签切换。脚本按上方机型的固定坐标发送输入，运行期间请保持模拟器前台窗口、标签和缩放不变。
4. 核对统计结果、实际滚动位置和 JSON 草稿。重启应用后再次核对草稿与磁盘原文。脚本检查进程、窗口、绘制日志和内存，文件内容由复测人员核对。

## OH-12 安装与升级

模拟器支持未签名 ARM64 HAP。版本 3 覆盖至 4，活动大文件仍在[第 4,816 行](images/hmos-soak.png)。切换为深色后覆盖至版本 5，[主题、项目、标签与文件位置](images/hmos-upgrade.png)均保留。两栏中右侧新增未命名草稿，剪切和粘贴后重启，[两栏和草稿](images/hmos-split.png)均恢复。发布前还需申请持久化授权，使用签名包验证安装升级、系统撤权与设备重启。

版本 8 恢复桌面默认键位，输入 `ProjectSearch` 的两个大写字母后仍停留在项目搜索，单独连按两次 Shift 可进入快速打开。版本 9 覆盖安装后仍保留两栏和光标位置。通用设置里的「记住窗口位置」使用系统的 [WindowStage.setWindowRectAutoSave](https://developer.huawei.com/consumer/cn/doc/harmonyos-references/arkts-apis-window-windowstage)。移动和调整窗口后正常关闭，重新打开与随后强制停止再启动均恢复到左上角 (344, 197)，窗口为 2432 × 1628。关掉记忆后正常关闭再启动，恢复默认位置 (515, 281) 和大小 2090 × 1394，项目和分栏不受影响。

在 API 26 模拟器上全新安装版本 9 调试包并启动通过。用同版本未签名 Release 包覆盖调试包，三份未保存修改仍在，原文件 SHA-256 与测试快照一致。用 Release 包搜索 `ProjectSearch`，结果仍为 10 个文件、38 处，跳到 `definition.rs` 第 17 行后文档查找显示 1/4。两份 HAP 均通过 ZIP 完整性检查，包内 `versionCode` 均为 9，`debug` 分别为 `true` 和 `false`。

## 桌面回归与复测

- `cargo xtask test --all` 在版本 9 通过 1,711 项，按配置跳过 19 项。未启用 `embedded` 的普通桌面版另行运行 `cargo test --locked -p winc-app --lib --no-default-features`，858 项通过，13 项按仓库配置跳过。主机另跑了[项目数据和逐像素对照](project.md)。
- `cargo xtask bench` 的本机桌面基准全部达标。`large.rs`、`huge.txt`、`huge.rs` 启动中位数为 140.4、140.0、128.2 ms，滚动 P95 为 0.7、1.4、1.0 ms。四个空载样例物理内存为 27.0～32.5 MB。桌面基准与模拟器的文件、计时边界和内存口径不同。
- 主机工作区与鸿蒙 ARM64 目标均通过严格 Clippy。Rust 文档构建启用 `-D warnings`。ArkTS 对 6 个文件报告 0 个错误和 5 条权限提示，对应清单声明的文件持久化与剪贴板权限。DevEco Code Linter 未报告问题。

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --target aarch64-unknown-linux-ohos --no-deps -p winc-app --features embedded --lib --tests -p winc-ohos -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo xtask bench
```

[构建及安装](../README.md)调试包后，通过 `hdc -t 设备序列号 shell hilog -x -T WincCPUI` 查看绘制记录，按当前 PID 过滤。版本兼容性、硬件性能、输入法与文件授权策略仍需在真机复测。
