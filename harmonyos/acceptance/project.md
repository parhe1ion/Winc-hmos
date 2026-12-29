# Winc 桌面工作区对照

**标签栏、文件树、编辑器、查找框、项目搜索和状态栏均复用桌面界面。** 本机 Winc 0.4.0 和 MateBook Pro 2in1 模拟器中的 `dev.winc.cpui` 版本 8 打开同一份 `eb3631fdc` 源码快照，使用 Winc 默认的 IntelliJ IDEA 键位方案和各平台字体、快捷键。

在浏览器中直接打开[八组画面的滑动对照页](compare.html)，可并排查看或拖动分隔线。Mac 工作区截图为 1280 × 820，鸿蒙工作区为 2432 × 1558 物理像素，按 1.90 倍换算后同为 1280 × 820。对照页按工作区对齐。点击原图可查看包含顶部 70 像素系统标题栏的鸿蒙窗口。

对照用的源码快照由 `git archive` 导出，目录中没有 `.git`。要核对本地提交，请打开真实仓库。见 [Mac Git 侧栏与工具验证](tools.md)。

## 同机逐像素测试

[自动化测试](../../crates/winc-app/src/app/snapshot/embedded.rs)在同一台 Mac 上分别创建桌面工作区和嵌入工作区。使用相同字体、主题、可用模块和目录内容，停用动画和光标闪烁。桌面端使用普通目录，嵌入端使用授权目录。两端打开相同的两个标签，选中 `short.rs` 中的 `main`，再由桌面查找命令和宿主按键分别打开查找框。

普通工作区和显示查找框时，按 1.0、1.25、1.9 倍缩放分别比较 CPUI 离屏缓冲区，六组均为 0 个像素不同。测试覆盖文件树、标签、选区、查找框和状态栏。两端的系统字体、窗口装饰和最终显示合成需要另看下方的实机与模拟器截图。

## 窗口与交互

| 操作与核对项 | 本机 macOS | 鸿蒙 PC 模拟器 |
| --- | --- | --- |
| 同一工作区打开 Cargo.toml、README.zh-CN.md、selection.rs。核对标签、文件树、行号和状态栏 | [![Mac 工作区](images/mac-workspace.png)](images/mac-workspace.png) | [![鸿蒙工作区](images/hmos-workspace.png)](images/hmos-workspace.png) |
| 快速打开输入 `selection.rs`，在 2,402 个文件中匹配 13 个 | [![Mac 快速打开](images/mac-quick.png)](images/mac-quick.png) | [![鸿蒙快速打开](images/hmos-quick.png)](images/hmos-quick.png) |
| 打开 `crates/winc-core/src/editing/selection.rs`，选中第 18 行的 38 个字符，核对语法高亮和文件树联动 | [![Mac 源码](images/mac-editor.png)](images/mac-editor.png) | [![鸿蒙源码](images/hmos-editor.png)](images/hmos-editor.png) |
| 项目搜索 `ProjectSearch`，10 个文件命中 38 处，首项显示上下文 | [![Mac 项目搜索](images/mac-search.png)](images/mac-search.png) | [![鸿蒙项目搜索](images/hmos-search.png)](images/hmos-search.png) |
| 打开首个匹配项 `definition.rs` 第 17 行，选中 13 个字符 | [![Mac 跳转](images/mac-jump.png)](images/mac-jump.png) | [![鸿蒙跳转](images/hmos-jump.png)](images/hmos-jump.png) |
| 在当前文件查找选中的 `ProjectSearch`，均显示第 1 处，共 4 处 | [![Mac 文档查找](images/mac-find.png)](images/mac-find.png) | [![鸿蒙文档查找](images/hmos-find.png)](images/hmos-find.png) |
| 向右拆分同一文件，右栏选中首行 41 个字符 | [![Mac 分栏](images/mac-split-before.png)](images/mac-split-before.png) | [![鸿蒙分栏](images/hmos-split-before.png)](images/hmos-split-before.png) |
| 重启后仍为两栏，焦点在右栏。光标回到第 1 行第 42 列 | [![Mac 重启](images/mac-split-after.png)](images/mac-split-after.png) | [![鸿蒙重启](images/hmos-split-after.png)](images/hmos-split-after.png) |

两端共用[项目搜索的显示设置](../../crates/winc-app/src/app/workspace/search_dialog.rs)。默认 IDEA 方案打开浮动窗口，选用 VS Code 方案时默认显示在侧栏。可以在设置中单独选择。系统字体、字体大小与窗口宽度会影响可见行数和横向滚动。

[桌面的文件位置](../../crates/winc-app/src/app/workspace/places.rs)按文件保存光标行列和视口首行，已保存文件重启后不保留选区高亮。[草稿备份](../../crates/winc-editor/src/backup.rs)单独保存未提交内容和选区。分栏共享同一文档，重启后按窗格恢复标签、比例和焦点。同一次运行中切换标签仍保留各自的选区和滚动位置。

在模拟器版本 9 同时修改上述三个文件。给 `Cargo.toml` 和 `README.zh-CN.md` 首行加上不同前缀，对 `selection.rs` 第 3 行执行 `Ctrl+/`，该行从 Rust 代码变为注释样式。按 `Ctrl+F4` 后[取消关闭](images/hmos-close.png)，强制停止并启动。三个标签都[恢复未保存状态](images/hmos-triple.png)，逐个切换核对，两处前缀和注释仍在。

## 编辑和保存

另用相同内容的文件副本验证。Mac 窗口显示 `MacSamples`，鸿蒙窗口显示 `对照 #1`。编辑中的其他标签不同。编码和冲突以[实际文件字节和磁盘版本](files.md)为准。

| 操作与核对项 | 本机 macOS | 鸿蒙 PC 模拟器 |
| --- | --- | --- |
| 在 `English 中文` 前输入 `abc`，左移、退格、换行、撤销、重做并保存。两端全选均显示 2 行 14 个字符 | [![Mac 键盘](images/mac-keys.png)](images/mac-keys.png) | [![鸿蒙键盘](images/hmos-keys.png)](images/hmos-keys.png) |
| 在制表符后选择 `中文🧑‍💻é`。Mac 使用方向键扩选，鸿蒙使用鼠标拖选。两端选中同一段文本 | [![Mac 混排](images/mac-mixed.png)](images/mac-mixed.png) | [![鸿蒙混排](images/hmos-mixed.png)](images/hmos-mixed.png) |
| GBK 保存后显示 GB18030、CRLF | [![Mac 编码](images/mac-gbk.png)](images/mac-gbk.png) | [![鸿蒙编码](images/hmos-gbk.png)](images/hmos-gbk.png) |
| 外部改写后保存，比较、覆盖和取消操作均可见。Mac 用系统弹窗，鸿蒙用 Winc 窗内弹窗 | [![Mac 冲突](images/mac-conflict.png)](images/mac-conflict.png) | [![鸿蒙冲突](images/hmos-conflict.png)](images/hmos-conflict.png) |
| 选择比较，两端的磁盘与内存差异相同 | [![Mac 比较](images/mac-diff.png)](images/mac-diff.png) | [![鸿蒙比较](images/hmos-diff.png)](images/hmos-diff.png) |
| 美化 JSON，单行变为九行 | [![Mac 格式化](images/mac-json.png)](images/mac-json.png) | [![鸿蒙格式化](images/hmos-json.png)](images/hmos-json.png) |
| 一次撤销恢复原来的单行 JSON | [![Mac 撤销](images/mac-undo.png)](images/mac-undo.png) | [![鸿蒙撤销](images/hmos-undo.png)](images/hmos-undo.png) |

## 数据与范围

在 macOS 上用[同一测试](../../crates/winc-editor/tests/authorized_workspace.rs)分别调用普通桌面工作区和授权目录工作区。两端根目录的 19 项名称、类型和顺序一致，快速打开索引的 2,402 条相对路径逐项相同。空查询、`projectsearch`、`wincsearch` 和 `.rs` 分别命中 2,402、5、50 和 1,966 个文件，返回的候选及其顺序一致。

| 项目搜索 | 命中文件数 | 匹配数 |
| --- | ---: | ---: |
| `ProjectSearch` | 10 | 38 |
| `Selection::point` | 97 | 331 |
| 工作区 | 224 | 673 |

三次共比对 1,042 处匹配，文件、行号、字符列范围、预览和顺序一致。这个数量来自后端逐项对照，模拟器窗口用第一条查询复核了结果和跳转。

- [授权目录](../../crates/winc-editor/src/workspace/tree/access.rs)只允许一个根。文件树按需读取，使用默认排除项与项目的 `files.exclude`。快速打开和搜索还应用项目内的 `.gitignore`、`.ignore` 及普通目录中的 `.git/info/exclude`。上层目录和全局 Git 配置不参与授权模式。索引和搜索跳过符号链接及含非常规忽略文件的目录。
- 搜索根据发起查询时的未保存文本快照更新。旧会话或分栏记录损坏时，文件和草稿恢复为平铺标签。
- 当前不递归监听文件变化，批量替换限已打开的文件并逐个保存。
- 复测使用无上级忽略规则的空目录，命令在仓库根目录执行。

```sh
fixture="$(mktemp -d)"
git archive eb3631fdc | tar -xf - -C "$fixture"
WINC_WORKSPACE_BASELINE="$fixture" cargo test --locked -p winc-editor --test authorized_workspace -- --ignored --nocapture
cargo test --locked -p winc-editor -p winc-search --lib
cargo test --locked -p winc-app --features embedded --lib ohos::
cargo test --locked -p winc-app --features embedded --lib app::snapshot::embedded
```
