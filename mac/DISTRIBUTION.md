# Fovea ADV · Mac 安装包

## 0.5.0 构建 47 · Mac 有线预览

[安装镜像](../outputs/macos/0.5.0-47-preview/installer/Fovea-ADV-0.5.0-47-preview-arm64.dmg) · [校验值](../outputs/macos/0.5.0-47-preview/installer/SHA256SUMS) · [预览检查](../docs/desktop.md#构建-47-的预览检查)。使用本地临时签名，未公证。服务改动需要重启 Mac 应用和随应用运行的服务。已在临时目录验证 46 → 47 → 46。升级或回退时应等听写和升级空闲、退出应用并确认服务已释放，保留完整旧包，在原路径替换并恢复原来的运行方式和语音开关。ADV 0.4.8 继续使用现有配对和键位。

## 0.5.0 构建 46 · Mac 实机试用

[本地安装镜像](../outputs/macos/0.5.0-46-preview/installer/Fovea-ADV-0.5.0-46-preview-arm64.dmg) · [校验值](../outputs/macos/0.5.0-46-preview/installer/SHA256SUMS) · [重连复验](../docs/desktop.md#构建-46-的重连检查)。沿用 0.4.8，冷启动时空的蓝牙电量响应不再结束设备服务。采用本地临时签名，未公证。

在听写与升级空闲时停止设备服务，退出应用。备份整个构建 45 后，在原位置替换应用，打开偏好设置，以原方式启动服务。复核语音、USB 和键位。已在临时目录验证 45 → 46 → 45。回退时同样停服和退出，将原构建 45 整包放回原路径。若在构建 45 上冷启动机身，等机身完成首次电量更新后再启动服务。

## 0.5.0 构建 45 · 本地候选

[安装镜像](../outputs/macos/0.5.0-45-preview/installer/Fovea-ADV-0.5.0-45-preview-arm64.dmg) · [校验值](../outputs/macos/0.5.0-45-preview/installer/SHA256SUMS) · [摘录权限与检查](../docs/desktop.md#构建-45-的摘录权限)。本机临时签名，未公证。只使用 Codex 状态时，无需打开回复摘录。

构建 41 仍在试用，固件为 0.4.8。构建 45 对开启、读取及投递摘录增加身份检查。使用原安装路径可保留六条原生命令。切换或回退前先关闭摘录，等听写及升级结束，停止服务并退出。备份整包后再替换，回退时恢复原位置的完整构建 41。重开后检查连接、键盘、语音及 Agent 状态。已在临时目录验证 41 → 45 → 41 和 44 → 45 → 44。撤销 Hook 迁移与应用回退可分别进行，按[接入说明](../docs/desktop.md#d3--仅接入-codex)处理备份。

## 0.5.0 构建 44 · 本地候选

[安装镜像](../outputs/macos/0.5.0-44-preview/installer/Fovea-ADV-0.5.0-44-preview-arm64.dmg) · [校验值](../outputs/macos/0.5.0-44-preview/installer/SHA256SUMS) · [联网更新复验](../docs/desktop.md#构建-44-的联网到重启回读)。修复快速切页后仍在检查更新、机身 Wi-Fi 更新与 USB 写入冲突的问题。无卡可用，沿用固件 0.4.8。

本机仍运行构建 41。构建 44 与它使用同一预览标识，临时签名，未公证。需要切换时，先等听写及升级结束，停止原服务、退出应用并完整备份旧包。按下方步骤安装。回退时同样停服、退出，将完整构建 41 放回原位置，复核 USB、键盘和语音。已在临时目录完成 41 → 44 → 41 的整包校验。

## 0.5.0 构建 43 · 本地候选

[安装镜像](../outputs/macos/0.5.0-43-preview/installer/Fovea-ADV-0.5.0-43-preview-arm64.dmg) · [校验值](../outputs/macos/0.5.0-43-preview/installer/SHA256SUMS) · [菜单栏和语音页复验](../docs/desktop.md#构建-43-的菜单栏和听写状态)。包含构建 42 的服务修复。听写记录和 SD 副本仍须分别开启。无卡可正常使用，固件沿用 0.4.8。

本机试用保留构建 41。构建 43 使用相同的应用标识，采用本地临时签名，未公证。切换时按下方步骤停服并留存原应用。回退时先停止构建 43 的服务并退出，恢复原位置的完整构建 41，检查 USB、键盘和语音。若出现系统授权提示，由机主决定。切换客户端无需刷机。

## 0.5.0 构建 42 · 本地候选

[安装镜像](../outputs/macos/0.5.0-42-preview/installer/Fovea-ADV-0.5.0-42-preview-arm64.dmg) · [校验文件](../outputs/macos/0.5.0-42-preview/installer/SHA256SUMS) · [修复与复验](../docs/desktop.md#构建-42-的恢复检查)。候选版与试用版使用同一预览应用标识。默认保留构建 41 运行。切换时先停止服务，退出应用并完整保留构建 41，再按下方安装步骤操作。只更换客户端即可，固件仍用 0.4.8。临时签名，未公证。

## 0.5.0 构建 41 · Apple Silicon 本地预览

[安装镜像](../outputs/macos/0.5.0-41-preview/installer/Fovea-ADV-0.5.0-41-preview-arm64.dmg) · [校验值](../outputs/macos/0.5.0-41-preview/installer/SHA256SUMS) · [验证记录](../outputs/macos/0.5.0-41-preview/installer/manifest.json)。路径指向本机构建产物，源码仓库内按[构建步骤](../docs/desktop.md#本地安装镜像和依赖清单)生成。

**实机试用 · 2026-12-17**　Mac 0.5.0（41）与固件 0.4.8（2026121704）。沿用原配对，USB 键盘、实机画面和 G0 松手结束 Typeless 已验证。语音桥选「随应用」，听写记录关闭。关闭窗口可继续使用，退出应用会停止服务。

**回退这次试用**　听写结束后，在「偏好设置」中停止设备服务，退出 Fovea ADV Preview，再打开保留的 Fovea ADV 0.4.5（17）。确认 USB 已验证、语音桥已就绪。切换前已验证构建 17 能连上 0.4.8，无需降级或救援刷机。

1. 在 installer 目录执行 `shasum -a 256 -c SHA256SUMS`。仅供可信本地测试，使用临时签名，没有公证。若系统阻止启动，请继续使用原版。
2. 将 `Fovea ADV Preview.app` 拖入应用程序，保留 `Fovea ADV.app`。如已有预览版，先在原位置停止独立服务，再退出并保留完整旧预览包。推出磁盘映像，再从应用程序启动。预览版不会自动启动服务、接管设备、改动现有权限或安装驱动。原服务已停止时，可从概览或菜单栏进入「偏好设置」，[手动启动包内设备服务](../docs/desktop.md#d2--设备服务管理)，语音和记录分别开启。使用旧服务时，配置保存和新听写记录仍不可用。
3. 仅并排试用时，退出并移走预览版即可回退。若另行接入了新版 Codex Hook，移走应用前先从「Agent 监控」移除接入，旧版恢复与备份说明见[Codex 接入](../docs/desktop.md#d3--仅接入-codex)。若更换过独立服务，先结束当前听写并等待更新完成，停止新服务，确认独占锁已释放，再启动原应用。保留既有偏好、配对与本地记录。不要同时启动两个设备服务。已绑定的设备无需重复匹配。若在机身另行确认过更换 Mac，回退应用不会自动撤销机身匹配。
4. 本机构建验证覆盖只读挂载、Finder 布局、复制及卸载、完整文件和权限核对、损坏副本拒绝、临时目录内 40 → 41 → 40 回退。三个 arm64 可执行文件的最低部署声明均不高于 14.0，本地转写要求 macOS 26 及以上可用模型。仅本机验证，尚未在干净 Mac 和旧系统实测。
5. 可通过 Finder「显示包内容」查看 `Contents/Resources/ThirdPartyNotices.txt`。其中包含目标 Cargo 依赖与素材说明。另见[许可文件的生成与来源](../scripts/desktop_notices.py)。正式分发仍需许可和素材复核、开发者签名及公证。

6. 正常更新从「固件更新」进入。另行使用[安装迁移和救援刷机](../docs/desktop.md#d3--安装迁移和救援刷机)前须停止设备服务。救援默认目标 0.4.3 可能早于当前固件。原厂恢复将覆盖配对与个人设置。以上操作尚未在新宿主实机验证。

构建 41 可识别机身更新及私密画面，更新 Mac 本身不刷固件。新版 SD 副本默认关闭。回退应用前可在听写记录中关闭副本。断开 USB 或退出独立服务也会失效。旧版应用不会删除卡上的文件。回退 Mac 不会降级 ADV。

## 0.4.5 历史版本

**0.4.5（构建 20）仅供本地测试。** [DMG](../outputs/macos/0.4.5-20-local/Fovea-ADV-0.4.5-20-arm64-local.dmg) 和[校验文件](../outputs/macos/0.4.5-20-local/SHA256SUMS)由 Mac 源码仓库独立生成，未公证。提供原生菜单栏和手动 HTTPS 固件检查，默认未配置更新源。原有构建 17 可继续使用。制作、打开或复制 DMG 都不会给 ADV 刷机。

## 安装和回退

1. 在安装包目录执行 `shasum -a 256 -c SHA256SUMS`。应显示 `OK`。摘要用于比对文件内容，来源需要单独确认。
2. 用完当前听写后，在菜单栏选择「退出 Fovea ADV」。如曾单独运行后台服务，先停止该服务。只关窗口可能会保留后台进程。
3. 保留旧版完整的 `Fovea ADV.app`。打开 DMG，将图标拖到「应用程序」，推出磁盘映像，从应用程序目录启动。若系统拦截，请继续使用原版并等待正式签名包。
4. 按系统提示确认蓝牙权限。核对匹配编号、键盘和语音就绪状态。启用听写时核对 `ADV 2ch`，保留 `MiRemoteV 2ch` 和系统默认设备。安装包不含 BlackHole 驱动，单用键盘或概览无需安装驱动。
5. 回退时先退出新版及其独立服务，移走新版，再将旧版完整放回原位置。保留应用偏好、匹配信息和本地记录。复验键盘输入和按住 G0 说话、松开结束。

## 构建

使用 Apple Silicon Mac、支持 macOS 26 Speech API 的 Xcode 命令行工具及独立 CPython 环境。准备 [FILES](adv_firmware.py) 指定的 10 份历史镜像及原型资源。发行构建会拒绝缺件或摘要不符的镜像。切勿用其他构建同名替换。

下列命令从仓库根目录运行。[uv](https://docs.astral.sh/uv/guides/install-python/) 管理独立解释器，降低本机 Homebrew 库带来的系统版本要求。

```sh
mkdir -p .build/m7
python3 -m venv .build/m7/tooling
.build/m7/tooling/bin/python -m pip install uv==0.13.16
export UV_PYTHON_INSTALL_DIR="$PWD/.build/m7/python" UV_CACHE_DIR="$PWD/.build/m7/uv-cache" UV_NO_CONFIG=1
.build/m7/tooling/bin/uv python install --no-bin 3.14.11
py=$(.build/m7/tooling/bin/uv python find --managed-python 3.14.11)
"$py" -m venv .build/m7/pack
.build/m7/pack/bin/python -m pip install -r mac/requirements-dist.txt
.build/m7/pack/bin/python -m pip check
.build/m7/pack/bin/python scripts/dist_mac.py
```

[打包脚本](../scripts/dist_mac.py)在临时目录完成构建，先校验 DMG，再只读挂载、检查 Finder 布局和签名，复制应用到含中文与空格的路径，卸载后复验。包内服务通过 `--self-check` 加载蓝牙、PortAudio 和 ESP32-S3 依赖，核对验签公钥及镜像。此步骤不连接 ADV、不启动常驻服务、不发送音频。

通过后生成 `outputs/macos/0.4.5-20-local/`，含 DMG、`SHA256SUMS`、`manifest.json`。同版本同渠道已有产物时会停止，保留原包。每次打包的卷标识和时间可能变化，以当次校验清单为准。

构建 20 已从独立 Mac 源码仓库打包。镜像只读挂载，复制后复验 80 个二进制组件、10 份固定镜像及本地签名。验证构建 20 时实机继续使用构建 17，未执行安装切换。下表保留构建 17 的历史验收范围。

| 项目 | 构建 17 的验证记录 |
| --- | --- |
| 主程序、工具与运行库 | 80 个 arm64 二进制组件，声明最低系统不高于 macOS 14.0。只在 macOS 27.2.1 实测。听写记录需要 macOS 26 及以上和可用的本地语言模型 |
| 安装演练 | 从 DMG 复制后，原生窗口使用现有服务读到在线状态。临时目录内从 0.4.4 切换至 0.4.5 再回退，旧版文件内容和链接一致 |
| 本机切换 | 已校验构建 15 的备份，在原路径启动构建 17。蓝牙授权后已重连原机，原机固件保持 0.4.3。USB 键盘和语音桥就绪，配置版本 26，464 字节配置与切换前一致。未重新测试实体 G0 听写 |
| 签名与篡改 | 本地临时签名通过 `codesign --verify --deep --strict`。修改界面资源后校验失败，修改 DMG 一个字节后镜像校验失败 |
| 对外分发 | `syspolicy_check distribution` 报告临时签名、缺少公证票据。官方证书路径和全新 Mac 首次启动尚未验证 |

## 正式分发前

- 0.5.0 使用[独立签名入口](../scripts/sign_desktop.py)。对已构建且校验通过的预览版制作临时副本，按设备服务、语音助手、应用、镜像的顺序签名。核对三个程序各自的代码标识、Hardened Runtime、ZIP 解压及 DMG 复制结果。每个组件必须通过指定证书约束。桌面签名和固件公钥分开管理。
- 本地演练使用 `.build/installer/bin/python scripts/sign_desktop.py --rehearse`，有上一版时可追加 `--previous-build 41`。只使用临时签名，故意拿语音助手标识核对设备服务，必须被系统拒绝。退出时删除测试副本，保留原预览。
- 真正使用 [Developer ID Application](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac/) 时，改用 `--developer-id` 并指定 40 位证书 SHA-1 指纹。该模式会使用本机钥匙串，并向 Apple 请求安全时间戳。仅接受指定证书，失败即停止。成功时新建 `outputs/macos/0.5.0-41-preview-developer-id`，已有同名目录时停止。仍使用独立预览应用标识，不提交公证或自动发布。未使用真实证书实测。
- 0.4.x 旧版的 `scripts/dist_mac.py --identity` 仍用于 PyInstaller 流程。
- 复核[主题许可](../outputs/ADV-Theme-Credits.md)、图标、字体、esptool、原厂镜像和固件验签公钥用途。`Contents/Resources/ThirdPartyNotices.txt` 汇集依赖许可，另附 [pySerial 3.5](licenses/pyserial.txt) 和 [PortAudio](licenses/PortAudio.txt) 许可。部分角色存在非商用等限制，署名齐全也需要单独核实分发权。
- 经授权后按 [Apple 公证流程](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)提交正式包、装订票据并复验。装订会改变文件，重新生成最终摘要和清单。打包脚本不会提交公证或发布。
- 在干净系统验证拖装、首次蓝牙授权、无音频驱动、独立服务、真实 G0、升级及回退，分别覆盖最低系统和支持本地转写的系统。正式签名切换后复核授权归属。
