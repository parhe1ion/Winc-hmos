# 鸿蒙 PC 与 Mac 版语言服务器验收

2026 年 12 月 30 日 · Winc 0.4.0（11）· 实现 `b3de735dd` · 复验 `e5971ada6` · [界面对照](lsp.html) · [任务卡](../TASKS.md) · [使用说明](../README.md#语言服务器)

## 测试边界

| 项目 | 鸿蒙 PC | Mac |
| --- | --- | --- |
| 环境 | HAD-W32，HarmonyOS 7.0.0.136，API 26，ARM64 | Apple M6，macOS 27.2.1 |
| 窗口 | 真机调试包 `dev.winc.lspcheck`，2091 × 1394，含系统标题栏 | 已安装的 Winc 0.4.0，独立用户目录，1280 × 820 |
| 本机服务 | 从交互式登录 zsh 找到 `~/.local/bin/emmylua_ls` | 为测试实例单独提供 macOS 版 `emmylua_ls` |
| 远端服务 | 配套的 Darwin ARM64 `winc-server`，摘要前缀 `a4f1533a9ca65c50` | 匹配已安装 Winc 的同平台服务，摘要前缀 `c56a9bea6ad69a5b` |

主包源码已接入桌面 LSP，未新增系统权限。本地和 SSH 功能对照使用独立调试包，主包另验覆盖升级和启动。主包和独立调试包签名前后，`libentry.so` 的 `.text` 段 SHA-256 均为 `eccf451c1364ee583afe161edec3580993e5becca7a662c59c4cf02524b63876`。主包 Release 构建通过，发行签名与安装另验。

## 主包覆盖升级

在 HAD-W32 上使用 `hdc install -r` 将 `dev.winc.cpui` 从 0.4.0（10）升级到 0.4.0（11）。版本 11 使用 Winc 专用调试证书，Profile 绑定相同的设备、开发者、APP ID 和四项受限权限。安装前后 `bm dump` 中的 `appIdentifier` 相同，随证书公钥变化的 `appId` 不同。参见华为[覆盖安装的签名校验规则](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/bm-tool)和[应用标识说明](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/common-problem-of-application)。

- 首次安装时间和应用 UID 未变，更新时间已变化。首次启动前，配置、会话和现有草稿的文件摘要均与升级前一致。
- 这台设备原有配置保存了 `lsp.enabled=false`。升级保留了该值。为试用，仅将语言服务器切回自动模式并将 Lua 命令设为 `emmylua_ls`。已确认主包启动、窗口获得焦点且配置读回一致。其他设备若保存过关闭值，需要在「设置 → 模块」里恢复自动模式。

## 复测本地项目

把 [main.lua](lsp-example/main.lua) 和 [calc.lua](lsp-example/calc.lua) 复制到同一测试目录。两端使用 EmmyLua 0.25.1。主程序故意引用未定义的变量，便于观察诊断。

1. 在[设置](images/lsp/settings.png)里搜索 Lua，给语言服务器填写 `emmylua_ls`，保留模块自动模式。若旧配置已关闭模块，先恢复自动模式。也可在全局配置中添加以下内容。

   ```json
   {
     "lsp": {
       "commands": { "lua": "emmylua_ls" }
     }
   }
   ```

2. 打开目录，从文件树打开 `main.lua`，核对目录和命令后[允许启动](lsp.html#open)。按 F2，[两个窗口都定位到第 5 行](lsp.html#problem)，提示 `undefined global variable: missingValue`，诊断代码为 `undefined-global`。
3. 在末行输入 `calc.`，[候选](lsp.html#completion)包含 `add(left, right)` 和 `multiply(a, b)`。选择第二项，确认插入 `calc.multiply`。[撤销一次](lsp.html#undo)恢复到 `calc.`。
4. 删除测试输入和第 5 行，[保存后诊断清空](lsp.html#fixed)。悬停在第 3 行的 `add` 上，[签名](lsp.html#hover)显示两个参数与返回值均为 `number`。转到定义后打开 [calc.lua 第 6 行](lsp.html#definition)。
5. 在定义处把 `add` 重命名为 `sum` 并保存两个文件。返回 [main.lua](lsp.html#rename)，调用已变为 `calc.sum(20, 22)`。

在 Mac 上用 Rust 交叉编译了 `emmylua_ls` 的 `aarch64-unknown-linux-ohos` 版本。仅设置执行位时，终端能找到命令，但系统拒绝运行未签名文件。使用 SDK 的[二进制签名工具](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/binary-sign-tool)以 `-selfSign 1` 签名后，[真机终端可运行](images/lsp/tools.png)。不同系统、语言服务器和发行环境需单独验证。Winc 不会代为安装、签名或下载外部命令。

MateBook Pro 2in1 模拟器验证了无插件时设置命令、缺少可执行文件的提示和重启后配置保留。此次模拟器的应用终端没有找到 `ssh` 和 `zsh`。

## 授权和进程

- 本地重命名并保存后，两端的 `main.lua` 均为 77 字节，`calc.lua` 均为 247 字节，分别通过 `cmp` 逐字节比对。真机测试目录启用了 Git，Mac 对照目录未启用。真机的 [Git 面板](images/lsp/git-diff.png)与 `git diff --shortstat` 一致，共 2 个文件，新增和删除各 3 行。版本 11 的调试包同版本覆盖安装后，真机还原了本地目录、标签和光标。
- 在真机设置页停用 Lua 后，原服务进程 46701 退出。配置不存在的命令时[设置页显示警告](images/lsp/settings-missing.png)。改回 `emmylua_ls` 后新进程 48690 收到当前文档。应用 PID 始终为 44847。
- 单独打开本地文件不扩展到父目录。新目录、外部链接、工作区编辑和导航分别检查授权。撤销授权和切换项目时解除旧会话，未保存的无标题草稿可保留。外部程序能自行执行的系统操作由操作系统控制。
- 以自动化测试覆盖单文件、目录切换、越界跳转、指向目录外的链接、两文件编辑的整体拒绝和成功应用、初始化超时、停用、旧响应与撤销。初始化超时测试用真实子进程忽略请求，随后替换为正常服务，确认编辑内容保留并获得诊断。

## SSH 工作区

两次测试分别使用全新的同内容工作区。受控 SSH 服务只在 Mac 的回环地址监听，真机通过独立转发应用和 HDC 传输 SSH 数据，Mac 版直连测试服务。两端使用真实 OpenSSH 和相应版本的 `winc-server`。本次验证复用预置且校验过的远端服务，[版本 10 验收](git-ssh.md)另测首次部署。

Winc 按主机设置调用 `winc-remote-lua`。测试脚本只记录进程号、父进程和工作目录，随后以 `exec` 运行同一版本的 EmmyLua。全局命令保留本机的 `emmylua_ls`。真机从开始页填写主机及端口，核对临时 ED25519 指纹，用一次性密码认证。Mac 对照实例使用专用测试密钥。

| 核对项 | 鸿蒙 PC 客户端 | Mac 客户端 |
| --- | --- | --- |
| 远端进程 PID，父 → 子 | 40040 → 40385 | 33002 → 43323 |
| 断线 | 未保存标签保留，连接和语言服务器退出，提示远端配置暂时不可读 | 未保存标签保留，语言服务器退出 |
| 恢复 | 选择「重新连接」并重新输入密码。[草稿保留](images/lsp/reconnected.png)，状态栏显示「已停止」，点[「重新启动语言服务器」](images/lsp/restart-menu.png) | 测试密钥重连后，点「重新启动」 |
| 恢复后远端 PID，父 → 子 | 41013 → 42365 | 43643 → 43771 |

每组父进程均为 `winc-server`，子进程均为 `emmylua_ls`。鸿蒙客户端初次及恢复后均未发现本机同名服务。两端从 [main.lua 同一位置](lsp.html#remote-problem)收到诊断，选择[补全](lsp.html#remote-completion)后保留未保存的 `calc.multiply`。在测试服务端主动[断开连接](lsp.html#remote-offline)，远端文件没有被写入。

[重新启动](lsp.html#remote-restart)后，第 5、6 行诊断和参数提示重新出现。删掉两行测试内容并[保存](lsp.html#remote-fixed)，服务端读回两次测试结果，`main.lua` 均为 76 字节，`calc.lua` 均为 247 字节，分别通过 `cmp` 逐字节比对。再次[跳转定义](lsp.html#remote-definition)都打开 `calc.lua` 第 6 行。此次覆盖 Darwin ARM64 远端与手动恢复，未验证其他平台、自动恢复及公网时延。

测试结束后移除了临时工作区、独立测试包、转发应用和测试主机记录。真机 `known_hosts` 与测试前的摘要一致。真机用户工具目录保留了 EmmyLua。

## 回归结果

| 检查 | 结果 |
| --- | --- |
| OpenSpec 严格校验、`cargo fmt`、工作区文档、工作区与嵌入版及鸿蒙目标 Clippy | 通过 |
| `cargo test --locked -p winc-app --features embedded` | 955 通过，13 忽略 |
| `cargo xtask test --all` | 1736 通过，19 忽略 |
| 主包与签名测试包 | 均含 Git 密码提示程序、伪终端辅助程序和四份经逐字节核对的远端程序，覆盖 macOS 和 Linux 的 ARM64、x86_64 |
| 浏览器验收 | 18 组语言服务器截图及既有 22 组 Git、SSH 截图可加载，并排、滑动、键盘和窄屏导航通过 |
