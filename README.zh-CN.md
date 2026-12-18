<p align="center">
  <img src="desktop/icons/icon.png" width="132" height="132" alt="Fovea ADV">
</p>

<h1 align="center">Fovea ADV for Mac</h1>

<p align="center">在 Mac 上配置 Cardputer ADV 键位，按住 G0 说话，抬眼就能看到 Codex 的进度。</p>

<p align="center">
  <a href="https://github.com/jackerjay/fovea-adv-mac/releases/download/v0.5.0-preview.51/Fovea-ADV-0.5.0-51-preview-standard-arm64.dmg">下载 DMG · 0.5.0 预览版（构建 51）</a> &nbsp;·&nbsp; <a href="https://github.com/jackerjay/fovea-adv-firmware">设备固件</a> &nbsp;·&nbsp; <a href="CHANGELOG.md">更新记录</a> &nbsp;·&nbsp; <a href="README.md">English</a>
  <br>
  Apple 芯片 · macOS 14 及以上 · 尚未通过 Apple 公证
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mac-keyboard-dark.zh-CN.png">
  <img src="docs/images/mac-keyboard.zh-CN.png" width="100%" alt="Mac 端的键盘映射界面，机身左下角的 Alt 键已设为 Command">
</picture>

## 把常用快捷键放在顺手的位置

在设备图上点一下按键，给它指定单键或组合键。保存前可以点「测试」试按。比如把左下角的 **Alt** 映射为 **Command**，拇指就能按到。四个键盘层可以分开配置，基础层留给日常打字，其他三层放常用快捷键。

## 按住 G0 说话，松开结束

把光标放在笔记、聊天框或编辑器里，按住 **G0** 说话。松手后，听写软件会把文字填到光标处。

- **Typeless** 模式适合按一次开始、再按一次结束的听写软件。按下和松开 G0 时，设备各触发一次快捷键。
- **普通长按** 模式适合需要持续按住快捷键的听写软件。按住 G0 期间，设备会一直按住对应的组合键。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mac-voice-dark.zh-CN.png">
  <img src="docs/images/mac-voice.zh-CN.png" width="100%" alt="语音输入界面，虚拟麦克风为 ADV 2ch，Typeless 的快捷键为 Control、Option 和 V">
</picture>

听写记录默认关闭。开启后，Mac 只在本地保存转写文字。要把新记录复制到 microSD 卡，还需单独开启「SD 卡副本」。

## 让小屏帮你看进度

- **菜单栏**　查看连接状态、剩余电量和语音桥是否就绪。
- **屏幕预览**　挑选伙伴，或在「屏幕预览 → 实机画面」查看设备回传的 240 × 135 像素画面。离开页面后暂停回传。
- **Agent 监控**　按需接入 Codex Hooks，在机身查看任务进度。消息摘录默认关闭。
- **文件与更新**　通过 USB 或已配对的 Wi-Fi 连接管理卡上的文件。通过 USB 安装签名固件时，需在机身确认。

## 安装 Mac 预览版

需要一台运行 macOS 14 或更高版本的 Apple 芯片 Mac，以及一台已安装 [Fovea ADV 固件](https://github.com/jackerjay/fovea-adv-firmware)的 Cardputer ADV。标准预览包支持日常固件更新。首次刷机、迁移和救援需要单独的镜像。

下载 [Mac 磁盘映像（DMG）](https://github.com/jackerjay/fovea-adv-mac/releases/download/v0.5.0-preview.51/Fovea-ADV-0.5.0-51-preview-standard-arm64.dmg)和[校验文件](https://github.com/jackerjay/fovea-adv-mac/releases/download/v0.5.0-preview.51/Fovea-ADV-0.5.0-51-preview-standard-arm64.dmg.sha256)，放在同一目录。在该目录运行以下命令。校验通过后打开 DMG，将 **Fovea ADV Preview** 拖入「应用程序」。升级时，先退出旧版，再替换原目录里的应用。

```sh
shasum -a 256 -c Fovea-ADV-0.5.0-51-preview-standard-arm64.dmg.sha256
```

[这个预览版](https://github.com/jackerjay/fovea-adv-mac/releases/tag/v0.5.0-preview.51)采用临时签名，尚未通过 Apple 公证，macOS 可能会阻止打开。

在「偏好设置 → 软件更新」中可以分别检查桌面客户端和设备固件。没连接设备时也能查询固件版本。需要下载和安装时，用 USB 连接已匹配的 ADV，重新检查后进入「固件管理」。

## 连接你的 ADV

1. 在机身按 **Fn + P**，打开 Mac 的蓝牙设置，选择编号一致的 `DOT-…` 键盘。连接后即可打字。
2. 打开 **Fovea ADV Preview**。进入「偏好设置」，选择「随应用」，点「启动服务」，按系统提示允许蓝牙访问。
3. 在应用打开「连接与匹配」，再按一次机身的 **Fn + P**。在 Mac 上点「发起匹配」，核对两端的 `M-…` 编号。确认一致后，在机身按 **Enter**。
4. 如需听写，在「语音输入」中按提示配置 BlackHole 2ch 和 **ADV 2ch**。在听写软件里选中 **ADV 2ch**，确保两边的激活快捷键相同。

<details>
<summary>在 Apple 芯片 Mac 上从源码构建</summary>

安装带 macOS 26 SDK 的 Xcode、Python 3.11 或以上版本和 Rust 1.99.1，确保已安装 rustfmt 和 Clippy。在仓库根目录运行以下命令。

```sh
cargo fetch --locked
sh scripts/check_desktop.sh
python3 -m venv .build/dmg
.build/dmg/bin/python -m pip install --require-hashes --only-binary=:all: -r mac/requirements-dmg.txt
.build/dmg/bin/python scripts/build_desktop.py --without-recovery
.build/dmg/bin/python scripts/desktop_dmg.py --without-recovery
```

校验后的 DMG 和校验文件保存在 `outputs/macos/0.5.0-51-preview-standard/installer/`。应用使用 Tauri 2、Rust 设备服务和 macOS 原生组件。运行应用无需安装 Python。

[构建状态](https://github.com/jackerjay/fovea-adv-mac/actions/workflows/macos.yml) · [开发与验证](DEVELOPMENT.zh-CN.md)

</details>

## 许可与署名

原创代码采用 [MIT 许可](LICENSE)。[主题素材](outputs/ADV-Theme-Credits.md)、[字体](prototype/references/ADV-FONT-LICENSE.txt)和第三方作品各自保留原许可，部分角色仅限非商业用途。截图使用示例设备数据和 [M5Stack 的产品照片](https://docs.m5stack.com/en/core/Cardputer-Adv)。
