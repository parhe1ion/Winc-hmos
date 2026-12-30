# 鸿蒙 PC 主包与 Mac 版的 Git、SSH 验收

2026 年 12 月 30 日 · 主包 `dev.winc.cpui` 0.4.0（10）· 源码 `af42275cc`

**HAD-W32 调试主包完成了 Git 和 SSH 两条流程。** 从开始页可以克隆仓库或连接远端主机。远端断线时未保存的草稿保留，重新连接后可以继续保存。Release 构建已通过打包检查，发行签名仍待验证。

[查看 22 组窗口对照](git-ssh.html) · [任务卡](../TASKS.md) · [构建与使用](../README.md) · [文件授权](files.md)

## 测试环境

| 项目 | 鸿蒙 PC | Mac |
| --- | --- | --- |
| 主机 | HAD-W32，HarmonyOS 7.0.0.136，API 26，ARM64 | Apple Silicon，macOS 27.2.1 |
| 程序 | 主包调试签名，HDC 操作实际窗口，保留 2090 × 1324 绘制区域 | 已安装的 Winc 0.4.0，独立用户目录，1280 × 820 窗口 |
| 工具 | 新登录 zsh，Git 2.98.0，OpenSSH 9.6p1 | Apple Git 2.54.0，OpenSSH 10.5p1 |
| 认证 | 首次核对 ED25519 指纹，主包对话框输入临时密码 | 专用测试密钥，临时 PATH 中的 ssh 脚本仅向系统 OpenSSH 传入独立配置 |
| 远端服务 | 主包内嵌本次构建的服务程序，实测 Darwin arm64 | 以 `WINC_SERVER_DIR` 指向匹配已安装客户端的官方服务程序 |

两端使用相同初始提交的独立仓库。受控 SSH 服务运行在 Mac 回环地址，使用真实 Git 和 Winc 的服务程序。真机的独立测试应用通过 HDC 转发 SSH 字节流。主包自行完成寻址、握手、认证、部署和远程操作。测试结束后移除了转发应用和测试目录，清理了临时主机记录，重新安装相同的调试主包。

## 功能与界面

| 操作 | 两端核验结果 |
| --- | --- |
| [克隆与编辑](git-ssh.html#04-clone) | 初始提交均为 `9559ee0`，文件树出现两个文件，其中一个为中文文件名。编辑 `remote.txt` 后，Git 面板和[双栏差异](git-ssh.html#08-local-diff)都显示增加、删除各一行。 |
| [提交和推送](git-ssh.html#27-push) | 使用相同的测试身份，提交信息为 `Winc UI save`。确认推送后，两端的本地分支、上游和各自的裸库一致。鸿蒙提交为 `948786a`，Mac 为 `7bc45b1`。 |
| [获取和拉取](git-ssh.html#30-behind) | 另一份克隆追加 `WINC-PULL-新行`。获取后只更新上游，工作区落后一个提交。拉取后打开的文档自动显示新行，鸿蒙为 `86c36f6`，Mac 为 `a1343eb`。两端的 `git fsck --strict` 通过。 |
| [查看历史](git-ssh.html#32-history) | 分支标记、三个提交的先后关系和文件差异一致。可从提交详情打开历史版本的双栏差异。 |
| [远程工作区](git-ssh.html#14-remote) | 首次连接上传服务程序，选取独立的 `workspace`。远程文件保存为 `WINC-UI-原文` 后，远端 Git 和服务端读回内容一致。真机额外验证了项目搜索及中文文件名。 |
| [远程终端](git-ssh.html#17-remote-terminal) | `test -t 0` 成功，终端读到 `9559ee0`、`M remote.txt` 和中文内容。鸿蒙复用已连接的远端服务，Mac 通过 SSH 开启终端。 |
| [断线和重连](git-ssh.html#19-offline-save) | 输入 `DRAFT-` 后中断连接，保存失败并提示 Git 和配置读取不可用，服务端文件不变。重连复用服务程序，手动保存后读到 `DRAFT-WINC-UI-原文`。撤销并保存后恢复原内容。 |

提交时间和提交号允许不同。推送后两端 `remote.txt` 的 SHA-256 均为 `311d1b4f1faa7e8fba74f513b1915644b543811fc888954e8ef2af8d0d3183f3`，拉取后均为 `f5c3d9ff5e2759ce9a40a3187620599ae85bdb1f804e379939c3117bced97df9`。鸿蒙同版本覆盖安装后，授权目录、当前文件、两行内容和所在行均能恢复。

## 适用范围

- 真机未指定 Git 或 SSH 路径，`command -v` 分别为 `~/.harmonybrew/bin/git` 和 `/usr/bin/ssh`。登录环境优先，常见目录补在末尾。新登录 zsh 最长等待 5 秒，启动脚本依赖交互终端时结果可能有差异。
- 鸿蒙在此系统上无法建立 OpenSSH 控制套接字。密码认证时，同一次同步中的独立网络操作会再次询问密码，Winc 未在鸿蒙保存密码。测试未覆盖公网私库、第三方账号、凭据代理、冲突处理或其他远端体系结构。
- 桌面端默认配置测试 858 项通过、13 项跳过。嵌入配置 946 项通过、13 项跳过。后端、配置、编辑器、国际化和终端库共 483 项通过、3 项跳过。两种配置有重复用例。主机和鸿蒙 Clippy、格式检查均通过。ArkTS 检查无错误，5 条提示涉及清单已声明的剪贴板与持久授权权限。

## 发行签名

调试签名与 Debug 构建组合通过真机验收。单独诊断包使用同一调试签名打 Release 时，`libentry.so` 可读，`winc-pty` 和 `winc-askpass` 的 `stat` 返回 `EACCES`，直接启动 `winc-askpass` 也返回 13。主包按华为[随包二进制指南](https://developer.huawei.com/consumer/cn/doc/harmonyos-guides/hap-bin)配置解压、收集和可执行文件路径。

OpenHarmony [安装器](https://github.com/openharmony/bundlemanager_bundle_framework/blob/master/services/bundlemgr/src/base_bundle_installer.cpp)按 Profile 类型选择[文件标签](https://github.com/openharmony/bundlemanager_bundle_framework/blob/master/services/bundlemgr/src/installd/installd_operator.cpp)，[应用启动逻辑](https://github.com/openharmony/ability_ability_runtime/blob/master/services/appmgr/include/utils/appspawn_util.h)还会检查应用的调试标志。两处判定不同可能导致运行域与文件标签不匹配。商用系统的具体拒绝原因尚未证实。

下一步用 Winc 的发布证书和登记目标 PC 的[指定设备发布 Profile](https://developer.huawei.com/consumer/cn/doc/harmonyos-faqs/appgallery-kit-faq-0032/)验证 Release 包，复跑 OH-15～17。发行签名、受限权限审批、系统重启和性能测试独立记录。
