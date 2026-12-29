# OH-09、OH-10 项目浏览与查找验证

2026-12-29 在 macOS 上运行鸿蒙 Rust 模块和桌面端的同一组查询。样本是 Winc 提交 `eb3631fdc` 的源码快照。对比覆盖项目后端和当前文档查找，窗口交互、点击跳转及会话恢复由应用集成测试验证。

## 对比结果

两端根目录的 19 项名称、类型和顺序一致。快速打开索引的 2,402 条相对路径逐项相同。

| 快速打开输入 | 匹配文件数 | 返回条数 | 两端顺序 |
| --- | ---: | ---: | --- |
| 空文本 | 2,402 | 200 | 一致 |
| `projectsearch` | 5 | 5 | 一致 |
| `wincsearch` | 50 | 50 | 一致 |
| `.rs` | 1,966 | 200 | 一致 |

| 项目搜索输入 | 命中文件数 | 命中位置数 |
| --- | ---: | ---: |
| `ProjectSearch` | 10 | 38 |
| `Selection::point` | 97 | 331 |
| 工作区 | 224 | 673 |

共比对 1,042 处匹配，文件、行号、字符列范围、预览和顺序全部相同。另用临时目录验证了目录展开、折叠和刷新、分页、未保存文本、取消查询及切换项目。文档内查找覆盖正反向循环、中文和 emoji、CRLF、未命中时保持选区，以及超过一万处匹配后的跳转。

## 过滤与授权边界

- 文件树按需读取展开的目录，遵守默认排除项及 `.winc/config.json` 中的 `files.exclude`。快速打开和项目搜索还遵守项目内的 `.gitignore`、`.ignore` 和本地版本库的 `.git/info/exclude`。
- 鸿蒙只收录授权目录内的文件。不跟随符号链接，不继承上级目录或全局 Git 忽略配置。若目录中的 `.gitignore` 或 `.ignore` 是符号链接或其他非常规文件，索引和搜索跳过该目录。已验证项目根在任务启动前被换成链接时，外部文件及其内容不会出现在结果里。
- 每页最多返回 200 条。快速打开最多显示 200 条，项目搜索最多保留 20,000 处。超过上限时 `truncated` 为真。项目搜索使用发起查询时的未保存文本快照，修改后重新查询可更新结果。

## 复测

在仓库根目录运行以下命令。源码快照写入新建的临时目录。

```sh
cargo test -p winc-editor -p winc-search --lib
cargo test -p winc-ohos --lib project::tests
cargo test -p winc-ohos --lib find::tests
sample=$(mktemp -d)
git archive eb3631fdc | tar -x -C "$sample"
WINC_OHOS_TEST_ROOT="$sample" cargo test -p winc-ohos --lib compare_winc_workspace -- --ignored --nocapture
```
