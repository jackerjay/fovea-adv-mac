# ADV 伙伴桌面与 Agent 监控

[直接试小屏](./DOT-ADV-Mac-Demo.html?page=screen)　[查看运行消息](./DOT-ADV-Mac-Demo.html?page=agents)　[回到 Mac 首页](./DOT-ADV-Mac-Demo.html)

打开 HTML 即可体验。默认使用示例消息，不访问硬件，不启动服务，也不修改应用设置。「Agent 监控」复用 Mac 应用的 Codex 页面，点右上角「全部任务」可查看不同 Agent 的模拟任务与询问。

## Preview 56 及以上版本与固件 0.4.14

同一 Codex 会话连续调用多个工具，只按一个任务显示。按最新状态分别统计运行和待确认。Mac 的 Agent 监控可以展开任务查看历史，机身通过 **Fn + Enter → 右方向键 → Enter → Enter** 进入任务消息。按 **Esc** 逐级返回，待确认时请回到 Codex 作答。

本地原生 Hook 用会话标识生成 32 位任务编号，界面显示末四位。原始会话标识、命令和提示词不会进入任务消息。编号仅用于区分状态，不能授权操作。摘录仍需单独开启。旧 Hook 缺少编号时保留最近动态。旧固件收到原格式的事件。

目前只接入 Codex。多来源对照图采用离线样例。

## 实机画面

让 Fovea ADV 的设备服务保持运行，并确认设备已匹配。在本项目的 outputs 目录双击 [ADV-Live.command](./ADV-Live.command)，浏览器会用同一份 HTML 打开「屏幕预览 → 实机画面」。首次构建启动器需要本项目的 Rust 开发环境和已缓存的依赖。直接双击 HTML 仍可离线体验「本地预览」、原厂菜单和照片。

「实机 · USB」或「实机 · BLE」表示已收到机身回传的完整画面。按机身 Fn + Enter 进入导航，左右翻页。收音、配对、网络设置和机身更新期间暂停回传。切到其他页签或隐藏浏览器标签页会停止取帧。点击「像素预览」可按 1×、2×、4× 检查 240 × 135 的原始像素。

启动器仅在本机读取屏幕和必要状态。其他页面和键位修改均为模拟，无法写入设备。终端里按 Ctrl+C 可退出启动器，停止查看 15 分钟后也会自动退出。

## Mac 0.5.0 · Codex 原生接入

在安装位置启动 Fovea ADV，打开「Agent 监控」。已有旧接入时选择「迁移到新版」，首次使用则选择接入。确认窗口列出的配置位置。应用只替换 Fovea ADV 的六组命令，原文件保存在配置目录下的 `.fovea-adv-backups` 中。只使用状态和工具类别时，保持「回复摘录」关闭。

1. 在 Codex 审核这六组指向已安装应用的 `FoveaService --codex-hook` 命令。分别对应 UserPromptSubmit、PreToolUse、PermissionRequest、PostToolUse、Interrupt 和 Stop。不要信任指向陌生位置或带有额外操作的命令。
2. 从该安装包运行 `FoveaService --codex-check` 检查注册。`installed` 和 `native` 为真、`error` 为假，说明服务能识别文件。是否已审核以 Codex 为准，是否收到新事件以「最近动态」的时间和工具类别为准。
3. 旧会话可能继续使用先前加载的命令。在新会话做一次只读操作，核对运行、结束和时间。ADV 默认打字，按 Fn + Enter 进入伙伴桌面，向右进入 Agent 监控。按 Esc 退出。机身不能批准 Codex 请求。
4. 移动安装包前，先在「Agent 监控」移除接入。换回旧配置前确认其他 Hook 有没有后续改动，必要时只合并这六组命令。详见[注册、摘录权限和回退](../docs/desktop.md#d3--仅接入-codex)。

以下为旧版说明和 HTML 演示。原生接入不需要另行安装 Python 接收器。

## 0.5.0 构建 24 · macOS 预览

Rust 独立服务使用现有 Codex 事件协议，支持旧版适配器和独立的 Rust 命令。桌面显示运行、待确认、已终止、已完成、出错五种状态。新服务不转发回复正文。真实接入仍沿用原配置。窗口连接旧服务时只读，连接新服务时可清空动态。可在[桌面端说明](../docs/desktop.md)查找隔离测试、命令及限制。下文旧版摘录开关及演示接收器与新版分开。

## 0.4.0 实机接入

在应用的 Agent 监控页接入 Codex。适配器由当前用户运行，路径为 `~/Library/Application Support/com.fovea.adv/codex.py`。它向当前账户的 observer.sock 发送事件，退出状态不会影响权限决策。旧 hooks.json 在同目录备份。只增删 Fovea ADV 自己的条目。执行前需按 [Codex Hook 审核说明](https://developers.openai.com/codex/hooks/) 在 Codex 中审核。

本版订阅 UserPromptSubmit、PreToolUse、PermissionRequest、PostToolUse、Interrupt、Stop。工具结果明确标记失败时才显示失败。仅有运行状态时不推断最终结果。消息合并连续相同的运行类别。默认不传提示词、参数、路径、工具结果或回复。仅在单独开启摘录后从 Stop 取回复开头，最多 64 个字符，设备端最多 83 字节。关闭摘录清空最近动态。不能在 ADV 上处理权限请求。

以下 HTML 演示及本地 HTTP 接收器与实机接入相互独立。

## 在 HTML 演示的小屏操作

| 操作 | 效果 |
| --- | --- |
| 一级页面按左、右 | 切换伙伴桌面、Agent 监控、键盘配置、系统设置。二级列表统一使用上下选择、Enter 确认、Esc 返回 |
| 桌面按上、下 | 循环切换 Fovea ADV、6 款原有经典伙伴、3 款 Agent 图标和 3 款二次元角色。也可以直接点击伙伴图标 |
| 桌面按 Enter | 有示例询问时直接打开，其他时候进入 Agent 监控。带叹号的消息图标表示待确认，单独计数 |
| 示例询问 | 上下选择、Enter 回答，Esc 留到稍后。任务详情里也能按 Enter 重新打开。写入询问初始不选中任何选项 |
| 监控页按上、下 | 选择 Agent，按 Enter 打开任务列表。上下选择任务，再按 Enter 看详情 |
| 任务详情 | 上下选历史消息，左右翻看长摘录。Esc 逐级返回，保留选中的任务和 Agent |
| 键盘配置 | 上下选 L0 至 L3，Enter 打开 4 × 14 键盘。四向移动或点击照片上的键，Enter 查看动作。上下选择、Enter 写入演示草稿。Esc 取消并保留光标 |
| 键盘映射 | L2 和 L3 未编辑时继承 L0。修改后可在 Mac「键盘映射」继续编辑或撤销。Fn、Fn 与 Enter、I、P、G、T、U、空格的组合为保留键 |
| 系统设置 | 上下选择语音激活键、连接详情、语言、切回打字、固件更新、Wi-Fi 或 SD 卡管理，Enter 打开 |
| 语音激活键 | 分别配置 Typeless 和普通长按的按钮、热键。选择「保存设置」后生效，从顶层按 Esc 放弃本次修改 |
| SD 卡管理 | 查看空间、浏览文件、弹出或格式化演示卡。格式化需选中确认项并按住 Enter 两秒，提前松开可取消 |
| Esc | 返回上一级，在桌面退出导航。打字时方向键控制模拟草稿 |
| Fn + Enter | 切换导航与打字。可先点机身 Fn 再点 Enter，电脑按 F9 + Enter |
| G0 | 按住说话，松开结束，回到原来的页面。电脑可在机身预览里按住 F8 |

顶栏用绿色键盘和麦克风图标表示就绪，不可用时图标变灰并加斜线。四向箭头表示导航，文本光标表示打字。右侧显示蓝牙或 USB 图标和电量。鼠标悬停在模拟放大屏上可读出状态。Fn + Enter 在该方案里保留给系统导航。保留原来的仪表盘、键位矩阵和原厂菜单对照。刷新页面会重置演示改动。

[打开鲸鱼娘主题](./DOT-ADV-Mac-Demo.html?page=screen&pet=11)　[查看角色素材与署名](./ADV-Theme-Credits.md)

二次元角色可以固定一种造型，也可以跟随当前事件改变表情。DeepSeek 任务仅用于离线演示。选择伙伴主题不改变消息来源。

## 为 HTML 演示接入本机消息，可选

在「屏幕预览」点击「询问」，可以先演示允许或拒绝一次写入。回答后再点「询问」，可以从三种语音波形中选一项。也可以在 Mac「Agent 监控」选中待确认的任务，直接点选答案。回答只更新演示任务和消息，不会写入设备或发送给 Agent。真实 Hook 只上报状态，需回到原应用处理。

只想看界面时，在「Agent 监控」中点「自动演示」或「下一条」，再点「在小屏查看」。要试本机消息，使用同目录中的 [Python 接收器](./ADV-Agent-Hook.py) 和 [Mac 演示](./DOT-ADV-Mac-Demo.html)。需要 Python 3.9 或更新版本，无第三方依赖。

### 启动

在项目根目录打开终端并运行下列命令。接收器只监听本机回环地址。关闭终端或按 Control + C 会停止接收并清空内存。

```sh
cd outputs
python3 ADV-Agent-Hook.py serve
```

打开 [本机 Agent 监控](http://127.0.0.1:17543/?page=agents&live=1)。此时应显示「等待运行消息」。浏览器约每 1.2 秒刷新一次，接收器离线后清除旧状态。直接双击打开的 HTML 保持离线。

### 用合成数据验证

另开一个位于 `outputs` 的终端，依次执行以下命令。不用改现有的 Agent 配置。

```sh
printf '%s\n' '{"session_id":"test-1","hook_event_name":"PreToolUse","tool_name":"apply_patch"}' | python3 ADV-Agent-Hook.py codex
printf '%s\n' '{"session_id":"test-2","hook_event_name":"PermissionRequest","tool_name":"Bash"}' | python3 ADV-Agent-Hook.py claude
printf '%s\n' '{"session_id":"test-1","hook_event_name":"Stop"}' | python3 ADV-Agent-Hook.py codex
```

页面会依次显示编辑文件、等待授权和本轮结束。授权仍需在对应应用处理。工具返回或回合结束不代表任务通过验收。

### 按需启用真实事件

在 `outputs` 目录选择相应命令。它只打印 JSON 片段，不会自动写入配置。生成的命令使用当前 Python 解释器和脚本的绝对路径。移动脚本后需重新生成。

```sh
python3 ADV-Agent-Hook.py config codex
python3 ADV-Agent-Hook.py config claude
```

- **Codex**　对照 [Codex Hooks](https://learn.chatgpt.com/docs/hooks)，选择所需事件并将新条目追加到 `~/.codex/hooks.json` 的对应事件数组中。按客户端提示检查并信任新增命令。默认监听会话、工具、授权请求、子任务、回合结束及中断。
- **Claude Code**　对照 [Claude Code Hooks](https://code.claude.com/docs/en/hooks)，在 `~/.claude/settings.json` 的 `hooks` 中追加对应条目。支持工具失败及回合异常等事件。具体事件以安装版本为准。
- 已有同名事件时保留其他条目，避免重复添加。只想在某个项目中试用时选项目级配置。新开会话验证。停止使用时移除命令中指向 `ADV-Agent-Hook.py` 的条目即可。

### 回复摘录，默认关闭

要显示助手的可见回复片段，改用 `python3 ADV-Agent-Hook.py config codex --preview` 或 `python3 ADV-Agent-Hook.py config claude --preview` 生成配置。和普通版二选一，避免重复上报。

- [Codex 的 Stop](https://learn.chatgpt.com/docs/hooks#stop) 在回合结束时可能提供最后一条助手消息。运行中仍显示工具及状态事件。
- [Claude Code 的 MessageDisplay](https://code.claude.com/docs/en/hooks#messagedisplay) 可提供正在展示的一批文字。交互式与非交互式运行的节奏不同。接收器不改写原消息。

**隐私边界**　默认只传来源、事件名、工具大类和经哈希截短的会话标识。时间与顺序由接收器添加。不会读取聊天文件、上传用户提示、命令参数或工具结果。摘录模式会额外转发每条可见回复开头至多 60 个字符，可能带有敏感信息。共享机器或屏幕时建议保留默认设置。接收器没有用户身份验证，同机进程能访问回环端口。它只将最近 60 条事件留在内存。按来源和会话标识分组，一组算一项任务，取最新事件判定状态。运行总数只统计这些任务中仍在运行的数量。小屏数据为浏览器内预览，不写入 ADV、SD 卡或听写记录。
