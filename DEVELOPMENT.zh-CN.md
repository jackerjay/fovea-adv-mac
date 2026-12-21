# Fovea ADV 桌面端开发与验证

[产品介绍](README.md) · [版本记录](CHANGELOG.md)

## 从公开仓库构建

Apple Silicon Mac 需准备带 macOS 26 SDK 的 Xcode、Python 3.11 或以上版本、Rust 1.99.1、rustfmt 和 Clippy。独立源码仓库不含首装、迁移和救援镜像。下面的命令构建标准预览包，保留已配对设备的日常 USB 更新。

```sh
cargo fetch --locked
sh scripts/check_desktop.sh
python3 -m venv .build/dmg
.build/dmg/bin/python -m pip install --require-hashes --only-binary=:all: -r mac/requirements-dmg.txt
.build/dmg/bin/python scripts/build_desktop.py --without-recovery
.build/dmg/bin/python scripts/desktop_dmg.py --without-recovery
```

安装包和校验文件位于 `outputs/macos/0.5.0-54-preview-standard/installer/`。有图形会话时可追加 `--verify-isolated` 验证隔离的 WebView 与合成设备。下文中的完整构建命令仅用于已准备校验镜像的开发环境。

## 0.5.0 · Tauri 2 桌面端

[架构与迁移说明](docs/desktop.md)。首发 macOS。Rust 核心不依赖 Tauri 和系统 API，主窗口共用现有应用资源，Swift 菜单栏静态链接。预览版连接同一用户已经运行的设备服务，未启动时显示离线，不会抢占在用键盘与语音桥。

准备 Rust stable（含 rustfmt 和 clippy）、含 macOS 26 SDK 的 Xcode 命令行工具、Python 3。首次准备依赖用 `cargo fetch --locked`。已缓存时可离线构建。完整发行包需预先准备[六份固定镜像](recovery/catalog.json)。用 `python3 scripts/desktop_recovery.py --stage-from /path/to/release-outputs` 导入，仅复制校验通过的公开发行字节。源代码本身可以用 `python3 scripts/build_desktop.py --debug` 构建无刷机能力的预览。

```sh
sh scripts/check_desktop.sh
python3 scripts/build_desktop.py --verify-isolated --archive
```

构建 57 是 GitHub Actions 的标准预览版。构建 56 起可在 Agent 监控按会话查看 Codex 任务。配合 0.4.14 固件可在机身查看任务分组与历史，旧设备沿用单条动态。详见[任务编号协议](outputs/ADV-Status-Protocol-v1.md)。

构建 53 修复设备服务漏发校时指令的问题。已配对的 0.4.10 可直接接收当地时间。0.4.11 新增 UTC、时区偏移和时钟状态回读。运行 `cargo test --locked --offline -p fovea-adv-service -p fovea-adv-core clock` 可在后台验证，无需连接硬件。详见[机身时钟协议](outputs/ADV-Status-Protocol-v1.md#0411-机身时钟)。

[构建 47 的预览检查](docs/desktop.md#构建-47-的预览检查)覆盖画面传输中切页和慢窗口停流。无需更新固件。

[构建 46 的重连检查](docs/desktop.md#构建-46-的重连检查)覆盖冷启动时缺失蓝牙电量、USB 连好后才到达的旧读数和收音期间的查询调度。兼容固件 0.4.8，无需重新配对。

[Codex 原生接入](docs/desktop.md#d3--仅接入-codex)默认只传状态与工具类别。构建 45 另行核对[回复摘录权限](docs/desktop.md#构建-45-的摘录权限)。打包测试只用临时配置，真实接入需安装后单独确认。

[联网更新联调](docs/desktop.md#构建-44-的联网到重启回读)可选。构建后提供本地签名渠道和独立固件仓库路径，依次验证前台手动下载、取消、再次确认、服务传输和重启回读。仅使用本机 HTTPS 和模拟设备，不占用原机。

[窗口检查](docs/desktop.md#d1--菜单栏和窗口)支持 `python3 scripts/check_preview_window.py --visible`。实机前台回传单独使用 `--live-screen`，只连接已有服务并临时显示当前 ADV 屏幕。主窗口和菜单栏分别显示语音桥、快捷键路径和音频启动失败。音频输出故障时保留设备管理能力，用户检查后可重新启用语音。

安装包和[签名检查](mac/DISTRIBUTION.md#正式分发前)使用单独的工具环境。`scripts/sign_desktop.py --rehearse` 在临时目录重签预览副本，验证 ZIP 与 DMG。默认不使用开发者证书。

从屏幕预览切走、隐藏应用或关闭窗口时会停止回传。收音中开启听写记录，从下一句开始保存。运行 `cargo test --offline --locked -p fovea-adv-service ownership::` 可在本机检查同时收音、断线、回传和授权，无需连接设备。

[四层测试](docs/desktop.md#在-mac-上验证按住切层)支持在保存前查看组合键。按住 Fn 继续切层需要固件 0.4.8。旧设备可从基础层切换。

[USB 诊断](docs/desktop.md#试用期-usb-诊断)可在已验证连接上只读运行 `FoveaService --check-usb 120`。[构建 42](docs/desktop.md#构建-42-的恢复检查)补充 USB 重新接入和唤醒检查。[构建 43](docs/desktop.md#构建-43-的菜单栏和听写状态)让原生菜单栏与语音输入页同步显示 SD 副本状态，关窗后仍可查看。构建 47 包含上述修复，提供独立的 [Rust 服务](service/src/owner.rs)。打开应用默认只观察。无服务时，从概览进入「偏好设置」，选择「随应用」或「独立运行」，点「启动服务」并在 Mac 上确认。关闭窗口不影响连接。退出应用后，前者会在空闲时停止，后者仍可工作。要停止独立服务，请重新打开原位置的应用，点「停止服务」并确认。移动或替换应用前先停止服务。不会添加登录项。

连接 0.4.x 时只读设备状态。新服务提供 B1 时，可在「连接与匹配」核对 M 编号并在 ADV 按 Enter 确认。终止该操作需在机身按 Esc。连接 F4/1 Rust 服务时，可从前台保存键位、语音与伙伴草稿，回读一致后才提示成功。隔离检查只使用模拟签名设备和临时目录。已有服务与设备在线时，`python3 scripts/build_desktop.py --verify-live` 会在隐藏窗口中比对真实状态，自动退出，不打开串口。已装 Playwright 和 Chrome 时可另跑 `python3 tests/mac_desktop_preview.py`，以示例数据检查只读、重连、草稿、保存和回读异常。Codex 监控显示状态和工具类别，服务内最多 12 条。连接同一包的 Rust 服务时，可通过前台确认接入、迁移或移除 Fovea ADV 的六组 Codex Hook。回复摘录默认关闭，每次会话需单独同意。隔离验证只操作临时文件。详见[接入和验证范围](docs/desktop.md)。额外的旧版回归见下文。

ZIP 和 DMG 内均包含本地许可清单。「Fovea ADV Preview」可与原应用并存。DMG 的构建、只读验证及旧版回退演练见[安装说明](mac/DISTRIBUTION.md)。所有本地预览均未公证。

「语音输入」提供 BlackHole 2ch 官方安装入口和重新检测，创建 ADV 2ch 须在 Mac 确认。新版 V1 服务允许通过主窗口或菜单栏启用、暂停。切换会重建同一设备会话。收音、收尾和固件更新期间不可切换。现有 0.4.x 服务保持只读。驱动安装、创建通道和开关尚未在日常设备上实测。

「听写记录」使用独立的本地文字库。H1 服务每次启动默认关闭，需有已验证的 ADV 并在 Mac 确认开启。关窗仍可记录，关闭开关丢弃正在转写的内容。可搜索、复制、删除或清空，支持 macOS 26 及以上已安装的中英文模型。无模型不影响键盘和实时语音。详见[权限、保留和合成样本验证](docs/desktop.md#d3--mac-本地听写记录)。

[SD 卡副本](docs/desktop.md#d4--sd-卡文字副本)需固件 0.4.6 的 C1 能力与同机 USB 验证。默认关闭。单独确认后只复制新听写文字。卡上为明文文件，删除 Mac 记录不会删除卡上的副本。

构建 36 识别固件的 Wi-Fi 更新能力。设备端输入网络信息时，Mac 停止订阅画面并清除旧帧。机身更新期间不允许并发写入。Mac 无需 Wi-Fi 凭据。

在「固件管理」页可选择 HTTPS 更新源、手动下载并另存通过验签的新固件，或单独校验本地 .fadv。需要已匹配、已验证 USB 的空闲设备。新服务支持 U1 时可在 Mac 核对签名包并到机身按 Enter 确认，按 Esc 取消。服务仅向备用槽发送应用数据，重启后核对设备、版本、槽位和完整键位配置。旧服务只支持校验与另存。新服务未在原机上验证。「安装与迁移」和「救援刷机」由前台单独处理，要求停止独立服务并退出旧应用。每次操作都需在 Mac 原生弹窗中确认。下文构建 20 的安装说明适用于旧版应用。验证方法、USB 传输测试与已知边界见[技术说明](docs/desktop.md)。

## 0.4.x 兼容基线构建和验证

在 Apple Silicon Mac 上准备 Xcode 命令行工具和独立 Python 环境，按 [依赖说明](mac/DISTRIBUTION.md)安装依赖。开发版可直接运行以下命令。

```sh
sh scripts/check.sh
python3 scripts/build_mac.py --candidate
```

首次安装与救援需要 [固定摘要的独立镜像](mac/adv_firmware.py)。镜像放在本仓库 outputs 的约定相对路径，不能从源码恢复。缺件时开发构建禁用救援，完整安装包拒绝构建。日常更新使用内置的可信公钥，独立于 ROM 镜像和应用版本。

[主题署名](outputs/ADV-Theme-Credits.md) · [字体许可](prototype/references/ADV-FONT-LICENSE.txt)

## 固件更新

首次使用的更新目录为 `https://raw.githubusercontent.com/jackerjay/fovea-adv-firmware/refs/heads/codex/updates`。旧版已保存的自定义源和明确清空过的地址会保留。「更改…」可更换 HTTPS 目录、清空地址停用或恢复 GitHub 默认源。应用只在用户检查或下载时访问更新源，也能使用本地 `.fadv` 文件。机身 Wi-Fi 自动下载需要单独开启。

用 Mac 应用的同一下载器检查公开渠道时，在源码根目录执行以下命令。参数为模拟的当前构建号。验证程序不打开硬件，不写入任何分区。

```sh
mkdir -p .build
xcrun swiftc -parse-as-library -O mac/app/UpdatePackage.swift mac/app/FirmwareChannel.swift tests/GitHubChannelTest.swift -o .build/github-channel
.build/github-channel 2026121802
```

- 目录根部提供单独签名的 tested.json 与 preview.json。清单通过校验后，点击「下载更新」只读取对应的 firmware-v版本-构建号/Fovea-ADV-版本.fadv。服务端应直接返回 200 和原始内容，不要跳转或压缩。
- 使用内置 P-256 公钥验证清单与包头，核对目标、长度、构建号、外层摘要及镜像摘要。同一签名者和渠道下，拒绝回退到旧清单，拒绝已见构建号被替换成不同包。首次访问仍依赖可信来源提供最新清单。
- 只有通过匹配验证的 USB 连接才能开始常规更新。下载结果保留在内存。先在 Mac 确认版本，再在机身按回车。关窗、取消、切换设备或断线会丢弃待确认内容。通过本地文件进行更新使用同一套包验证与安装确认。
- 安装与迁移、救援刷机均为独立入口，下载失败不会调用它们。若启用更新源后暂时无法联网，直接选本地包即可。应用回退见 [安装与回退](mac/DISTRIBUTION.md)。

本地网络测试使用临时证书和进程内测试信任根，运行期间只绑定 127.0.0.1。测试不修改钥匙串，不访问系统服务或实际设备。

    python3 tests/https_channel.py
    python3 tests/https_channel.py --releases /path/to/signed-release-directory

第二条需要本地已签名的实机验证版及更高构建号的候选版。加入已复制的 Mac 应用路径可在 WKWebView 中验证安装包的界面。脚本使用模拟设备和测试消息处理器，运行真实 Swift 下载与验签逻辑，核对页面发出确认请求后结束。脚本不启动打包的应用或设备服务。

    python3 tests/https_channel.py --releases /path/to/signed-release-directory --app "/path/to/Fovea ADV.app" --snapshots .build/panel

对上面的命令追加 `--migration` 可复验内置迁移版 0.4.2 无启动分区字段时获取实机验证版。0.4.3 及以后必须上报 app0 或 app1，才允许进入安装确认。

## macOS 菜单栏

菜单栏 B 版使用 NSStatusBarButton 和 SwiftUI。左键打开面板，右键保留快速操作。构建 55 起，直接在面板选择 Typeless 或普通长按，无需打开主窗口。ADV 回读确认后才更新选中项和激活键。两套激活键独立保留。录音、升级或主窗口有未保存更改时暂停切换。关闭窗口时可只保留后台服务。菜单栏验证需要已登录图形桌面，脚本只创建临时按钮，不连接设备。服务停止时点「设置设备服务」可进入偏好设置。测试用程序触发系统按钮，检查弹层位置、切换语言与收起。系统返回零高度时，按点击所在屏幕的菜单栏定位，不挪动原按钮。实际图标可见性仍取决于 macOS 的菜单栏设置。

    xcrun swiftc -swift-version 5 -parse-as-library mac/app/TrayState.swift mac/app/MenuBar.swift tests/SystemTrayTest.swift -o .build/tray-test
    .build/tray-test "/path/to/Fovea ADV.app/Contents/Resources/ui"

历史协议、署名及接入说明保留了原工程的演示路径。独立检出不包含已生成的 HTML 演示、旧版安装包、演示动图和实机备份。

## 许可与署名

原创代码采用 [MIT](LICENSE)。[主题素材](outputs/ADV-Theme-Credits.md)、[字库](prototype/references/ADV-FONT-LICENSE.txt)、设备照片、第三方依赖、品牌与商标各自适用原许可或使用条件。部分角色素材只允许非商业使用。
