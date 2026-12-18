# ADV 主题素材与署名

[打开 Codex 状态演示](./DOT-ADV-Mac-Demo.html?page=screen&pet=6)　[五种状态动图](./DOT-ADV-Codex-States.gif)　[打开鲸鱼娘主题](./DOT-ADV-Mac-Demo.html?page=screen&pet=11)　[六款新主题预览](./DOT-ADV-Theme-Preview.png)　[屏幕预览](./DOT-ADV-Mac-Demo.html?page=screen)

进入「屏幕预览 → 本地预览」，选择「伙伴系统」。点「Agent」可选品牌图标，点「二次元」可以切到对应角色。桌面按上、下方向键可循环切换 13 款主题。右上角的「保存到 ADV」只会保存当前标签页里的模拟配置，刷新后重置。

经典组默认显示 Fovea ADV。[品牌图形](../prototype/brand/fovea.png)与[字标](../prototype/brand/fovea-wordmark.png)来自用户提供的透明 PNG，保留原件。Mac 直接使用原图，旁边排入 ADV 标识。机身预览使用 LCD 的像素和色彩限制。

Agent 主题各有动作，Codex 有环绕动效，Claude Code 有弹跳，DeepSeek 会浮动、吐泡泡。二次元主题的「跟随状态」会自动换造型，固定造型后也保留眨眼、微动等效果。系统开启「减少动态效果」后，角色保持静止。选择主题不会更换 Agent 或开启 Hook。「跟随」使用 Agent 监控的消息，默认来自示例数据。消息来源与主题名不同时，屏幕在摘要前显示来源。

点「运行中」「询问」「终止」「完成」「失败」可单独预览状态，点「轮播」每 3 秒自动切换。点「跟随」恢复消息。演示不修改事件记录，也不会批准请求或停止任务。使用本机 Hook 时隐藏演示控件。

## 屏幕像素

按 [Cardputer-Adv 官方规格](https://docs.m5stack.com/en/core/Cardputer-Adv)，横屏画布为 240 × 135 像素。右侧默认 2×，每个原始像素占 2 × 2 个显示像素。窗口过窄时切回 1×。机身照片可容纳原尺寸时按 1× 显示，空间不足时等比缩小。点「像素预览」可选 1×、2× 或 4×。倍率按浏览器报告的设备像素比换算，物理尺寸随显示器像素密度而变。

DOT 预览按[当前 R2 固件](../firmware/DotADV/App.hpp)的 8 位缓冲路径处理整帧颜色。Font0 和 efontCN_16 均与 R2 镜像中的字库逐字节匹配。[字库许可](../prototype/references/ADV-FONT-LICENSE.txt)随 HTML 一起分发。新伙伴桌面是布局演示，面板亮度和色偏需在真机确认。原厂实物照片和原厂菜单保留各自素材。

| 角色 | 通常显示 | 其他状态 |
| --- | --- | --- |
| 鲸鱼娘 | 开心 | 待确认或出错时显示认真，空闲或已终止时显示困倦 |
| Claude 娘 | 思考 | 待确认时招手，回合结束时显示完成 |
| Codex 娘 | 机械龙娘 | 回合结束时显示法典魔导师 |

## 社区素材

**DeepSeek 鲸鱼娘**　原型「溟月」由[上善无形（上善）](https://www.bilibili.com/opus/1231977657712771073)创作，[ZipZipPipe](https://t.bilibili.com/1231980045693616162) 设计 DeepSeek 女仆版，[Small-tailqwq](https://github.com/Small-tailqwq/dsh-deep-whale/tree/main/maid-atelier) 制作「深海女仆工坊」版本。[原项目署名链](https://github.com/Small-tailqwq/dsh-deep-whale/blob/main/maid-atelier/NOTICE)与[本地声明](../prototype/theme-art/WHALE-NOTICE.txt)均已保留。像素版沿用 [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/)，须署名、限非商业使用并按相同许可共享。

**Codex 娘**　角色设计与立绘由 [@甶丶](https://space.bilibili.com/4168597) 创作，来自 [AI 娘角色库](https://github.com/fuzhu-ai-chan/ai-chan-designs)。[作者许可](https://github.com/fuzhu-ai-chan/ai-chan-designs/blob/main/%E7%89%88%E6%9D%83%E4%B8%8E%E6%8E%88%E6%9D%83.md)适用于机械龙娘与法典魔导师。像素版沿用 [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/)，须署名、限非商业使用并按相同许可共享。

**Claude 娘**　由 metsh 创作，来自 [Task Mascot](https://github.com/sherconan/dsh-task-mascot/blob/main/ART_LICENSE.md)。该角色与 Anthropic 无隶属或背书关系。像素版沿用 [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)，须署名并按相同许可共享。

**图像整理与显示**　使用 [SelinLee · AI 萌化百科](https://github.com/SelinLee/ai-moe-atlas) 收录的 512 像素 WebP 预览。各素材的授权独立于网站代码，见[素材使用条件](https://github.com/SelinLee/ai-moe-atlas/blob/main/RIGHTS.md)。原文件保持不变。在 240 × 135 画布中，角色直接采样为 84 × 84 像素，合成后按 RGB332 色阶显示。列表缩略图按 128 × 128 像素单独采样。角色属于非官方同人作品，工具、品牌和商标归各自权利人所有。

**Agent 标识**　Codex 使用 [OpenAI 品牌素材](https://openai.com/brand/)中的黑白 Blossom 原始 SVG，分别用于浅色列表和深色屏幕。Claude Code 和 DeepSeek 图标采用 [LobeHub · Lobe Icons](https://github.com/lobehub/lobe-icons)，保留 [MIT 许可与版权说明](../prototype/theme-art/ICON-LICENSE.txt)。界面将图标栅格化，按可见轮廓统一为 50 像素高。图标的使用不表示厂商背书。

## 文件核对

下表链接到实际使用的图像。Git 对象标识用于核对来源版本。所有素材已内嵌进 HTML，打开时无需联网。

| 素材与来源 | 本地文件 | Git 对象标识 |
| --- | --- | --- |
| [鲸鱼娘 · 开心](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/deep-whale-maid/delighted/preview.webp) | [whale.webp](../prototype/theme-art/whale.webp) | `80f9f51288f69c9860167959770a60e51cae651e` |
| [鲸鱼娘 · 认真](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/deep-whale-maid/determined/preview.webp) | [whale-determined.webp](../prototype/theme-art/whale-determined.webp) | `20d9a26ed43082aec33b7c4ad0882267ad536aec` |
| [鲸鱼娘 · 困倦](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/deep-whale-maid/sleepy/preview.webp) | [whale-sleepy.webp](../prototype/theme-art/whale-sleepy.webp) | `12f72f51806c74bd822619ed908f558da9b8dc80` |
| [Codex 娘 · 机械龙娘](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/fuh-codex-mechanical-dragon/mechanical-portrait/preview.webp) | [codex.webp](../prototype/theme-art/codex.webp) | `e7cf90f069bdc97eb568832264550d2e4ed88a20` |
| [Codex 娘 · 法典魔导师](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/fuh-codex-mechanical-dragon/fantasy-portrait/preview.webp) | [codex-alt.webp](../prototype/theme-art/codex-alt.webp) | `c644619fb5470fafed7e9f586cf50f1ede122fd9` |
| [Claude 娘 · 思考](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/metsh-claude-task-mascot/thinking/preview.webp) | [claude.webp](../prototype/theme-art/claude.webp) | `0b6eac02b1269b9077487e5a35efc30d1bf45728` |
| [Claude 娘 · 招手](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/metsh-claude-task-mascot/waiting/preview.webp) | [claude-waiting.webp](../prototype/theme-art/claude-waiting.webp) | `2fcfdfe68d8b2f8a192aca16738792204c2c84b8` |
| [Claude 娘 · 完成](https://github.com/SelinLee/ai-moe-atlas/blob/main/public/collected/metsh-claude-task-mascot/done/preview.webp) | [claude-done.webp](../prototype/theme-art/claude-done.webp) | `7f070eb4a709dc867c73766c115690f1e4d0cc72` |
| [OpenAI Blossom 白色](https://cdn.openai.com/brand/openai-logos.zip) | [openai-blossom.svg](../prototype/theme-art/openai-blossom.svg) | `6341b6fa91c82e4f6fdd9f26e0c2103c13913135` |
| [OpenAI Blossom 黑色](https://cdn.openai.com/brand/openai-logos.zip) | [openai-blossom-black.svg](../prototype/theme-art/openai-blossom-black.svg) | `7c119340c4fc1e6aa59628a2c7aa656077e29939` |
| [Claude Code](https://github.com/lobehub/lobe-icons/blob/master/packages/static-svg/icons/claude-color.svg) | [claude-color.svg](../prototype/theme-art/claude-color.svg) | `62dc0db12dafd49c6232d9275c671237dea6a10a` |
| [DeepSeek](https://github.com/lobehub/lobe-icons/blob/master/packages/static-svg/icons/deepseek-color.svg) | [deepseek-color.svg](../prototype/theme-art/deepseek-color.svg) | `3fc2302406e22f064f3efda71d8a7bcf0fc1dd41` |
