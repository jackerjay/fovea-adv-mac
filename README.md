<p align="center">
  <img src="desktop/icons/icon.png" width="132" height="132" alt="Fovea ADV">
</p>

<h1 align="center">Fovea ADV for Mac</h1>

<p align="center">Customize your Cardputer ADV, hold G0 to dictate and follow Codex on the tiny screen.</p>

<p align="center">
  <a href="https://github.com/jackerjay/fovea-adv-mac/releases/download/v0.5.0-preview.50/Fovea-ADV-0.5.0-50-preview-standard-arm64.zip">Download 0.5.0 Preview (50)</a> &nbsp;·&nbsp; <a href="https://github.com/jackerjay/fovea-adv-firmware">Firmware</a> &nbsp;·&nbsp; <a href="CHANGELOG.md">Changelog</a> &nbsp;·&nbsp; <a href="README.zh-CN.md">简体中文</a>
  <br>
  Apple Silicon · macOS 14 or later · Not notarized by Apple
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mac-keyboard-dark.png">
  <img src="docs/images/mac-keyboard.png" width="100%" alt="The Mac key editor with the Cardputer ADV’s Alt key mapped to Command">
</picture>

## Make the keyboard yours

Click a key on the picture of the device, assign a shortcut and try it in **Test** before you save. Keep your everyday layout on the base layer and use the other three for shortcuts. The example above puts **Command** under your thumb on the physical **Alt** key.

## Hold G0 to talk

Put the cursor in a note or a message. Hold **G0** on the ADV, speak, then release. Your dictation app turns the audio into text. **Typeless** mode taps the shortcut once to start and again to stop. **Hold** mode keeps the shortcut down while you speak.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mac-voice-dark.png">
  <img src="docs/images/mac-voice.png" width="100%" alt="Voice input with the ADV 2ch microphone, Typeless mode and Control–Option–V shortcut">
</picture>

Dictation history is off by default. If you enable it, Fovea ADV saves transcribed text locally. Copying new transcripts to a microSD card requires a separate opt-in.

## Beyond the keyboard

- **Menu bar** — Check the connection, battery and voice bridge while you work.
- **Companions** — Pick a character or see the actual 240 × 135 screen in **Display preview → Live screen**. Streaming pauses when you leave the view.
- **Codex** — Optional hooks show task status on the device. Message excerpts stay off unless you enable them.
- **Files and updates** — Browse a microSD card over USB or paired Wi-Fi. Install signed firmware updates over USB, with confirmation on the ADV.

## Install the preview

You’ll need an Apple Silicon Mac running macOS 14 or later and a Cardputer ADV running [Fovea ADV firmware](https://github.com/jackerjay/fovea-adv-firmware). The standard preview supports firmware updates on compatible devices. First installation, migration and rescue need separate images.

[Download the Mac ZIP](https://github.com/jackerjay/fovea-adv-mac/releases/download/v0.5.0-preview.50/Fovea-ADV-0.5.0-50-preview-standard-arm64.zip) and the [matching checksum](https://github.com/jackerjay/fovea-adv-mac/releases/download/v0.5.0-preview.50/Fovea-ADV-0.5.0-50-preview-standard-arm64.zip.sha256). In the download folder, run the command below, then unzip the app.

```sh
shasum -a 256 -c Fovea-ADV-0.5.0-50-preview-standard-arm64.zip.sha256
```

The [preview](https://github.com/jackerjay/fovea-adv-mac/releases/tag/v0.5.0-preview.50) uses an ad hoc signature. macOS may block it from opening.

## Connect your ADV

1. Press **Fn + P** on the ADV and pair the matching `DOT-…` keyboard in macOS Bluetooth settings. You can type as soon as it connects.
2. Open **Fovea ADV Preview**. In **Settings**, choose **With app** and **Start service**, then allow Bluetooth access.
3. Open **Connections**. Press **Fn + P** again and start pairing in the app. Compare the `M-…` codes on both screens. If they match, press **Enter** on the ADV.
4. For dictation, open **Voice input** to set up BlackHole 2ch and **ADV 2ch**. Choose **ADV 2ch** in your dictation app and use the same shortcut in both apps.

<details>
<summary>Build from source on Apple Silicon</summary>

Install Xcode with the macOS 26 SDK, Python 3 and Rust 1.99.1 with rustfmt and Clippy. Run the following from the repository root.

```sh
cargo fetch --locked
sh scripts/check_desktop.sh
python3 scripts/build_desktop.py --without-recovery --archive
```

The verified archive is under `outputs/macos/`. The app uses Tauri 2, a Rust device service and native macOS components. Python is only needed during development. [Build status](https://github.com/jackerjay/fovea-adv-mac/actions/workflows/macos.yml) · [Development guide in Chinese](DEVELOPMENT.zh-CN.md)

</details>

## Credits

Original code is [MIT licensed](LICENSE). [Themes](outputs/ADV-Theme-Credits.md), [fonts](prototype/references/ADV-FONT-LICENSE.txt) and third-party artwork retain their own terms. Some characters are for noncommercial use only. Screenshots show the app with sample device data and [M5Stack hardware photos](https://docs.m5stack.com/en/core/Cardputer-Adv).
