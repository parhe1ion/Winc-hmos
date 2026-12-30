## Why

鸿蒙 PC 主包在启动和重载时强制关掉 LSP，也拦截设置开关。OH-13 只用测试程序验证了协议。用户需要在现有编辑器里使用已安装的语言服务器。

## What Changes

- 开放桌面语言服务器设置、信任确认、状态、日志和编辑功能。
- 本机沿用 HiShell 登录环境，SSH 工作区在对应主机启动服务器。
- 限定 Winc 对本机项目的探测、跳转和编辑范围，验证停用、撤销与失败恢复。
- 用同一份源码和真实语言服务器对照 Mac 与鸿蒙 PC。

## Capabilities

### New Capabilities

- `harmonyos-lsp` 对接嵌入工作区和现有桌面 LSP 客户端。

## Impact

涉及 winc-app 的设置、项目授权和生命周期。复用 winc-editor、winc-lsp 和远程服务。保留插件、调试器等独立开关的现有限制。HAP 不内置第三方语言服务器，不增加系统权限。
