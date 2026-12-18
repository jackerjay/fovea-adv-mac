# Fovea ADV for Mac

Use your **Cardputer ADV** to type, dictate into the app you’re working in, and see when Codex needs your attention. Fovea ADV lets you set up the keys, microphone and tiny companion screen from your Mac.

[Mac preview 0.5.0 · Build 50](https://github.com/jackerjay/fovea-adv-mac/actions/workflows/macos.yml) · [Device firmware](https://github.com/jackerjay/fovea-adv-firmware) · [Changelog](CHANGELOG.md)

![The Mac key editor with the Cardputer ADV’s Alt key mapped to Command](docs/images/mac-keyboard.png)

## Make the keyboard yours

Click a key on the picture of the device, assign a shortcut and try it in **Test** before you save. Keep your everyday layout on the base layer and use the other three for shortcuts. The example above puts **Command** under your thumb on the physical **Alt** key.

## Hold G0 to talk

Put the cursor in a note or a message. Hold **G0** on the ADV, speak, then release. Your dictation app turns the audio into text. **Typeless** mode taps the shortcut once to start and again to stop. **Hold** mode keeps the shortcut down while you speak.

![Voice input with the ADV 2ch microphone, Typeless mode and Control–Option–V shortcut](docs/images/mac-voice.png)

Dictation history is off by default. If you enable it, Fovea ADV saves transcribed text locally. Copying new transcripts to a microSD card requires a separate opt-in.

## Keep the Mac window out of the way

- **Menu bar** — Check the connection, battery and voice bridge while you work.
- **Companions** — Pick a character or see the actual 240 × 135 screen in **Display preview → Live screen**. Streaming pauses when you leave the view.
- **Codex** — Optional hooks show task status on the device. Message excerpts stay off unless you enable them.
- **Files and updates** — Browse a microSD card over USB or paired Wi-Fi. Install signed firmware updates over USB, with confirmation on the ADV.

## Connect your ADV

You’ll need an Apple Silicon Mac running macOS 14 or later and a Cardputer ADV running [Fovea ADV firmware](https://github.com/jackerjay/fovea-adv-firmware). The standard preview supports everyday updates on compatible devices. First installation, migration and rescue need separate images.

1. Press **Fn + P** on the ADV and pair the matching `DOT-…` keyboard in macOS Bluetooth settings. You can type as soon as it connects.
2. Open **Fovea ADV Preview**. In **Settings**, choose **With app** and **Start service**, then allow Bluetooth access.
3. Open **Connections**. Press **Fn + P** again and start pairing in the app. Compare the `M-…` codes on both screens. If they match, press **Enter** on the ADV.
4. For dictation, open **Voice input** to set up BlackHole 2ch and **ADV 2ch**. Choose **ADV 2ch** in your dictation app and use the same shortcut in both apps.

## Get the preview

Open a successful [Mac preview build](https://github.com/jackerjay/fovea-adv-mac/actions/workflows/macos.yml) and download the arm64 artifact while signed in to GitHub. It contains the app ZIP, SHA-256 checksum and source commit. This preview is ad hoc signed and has not been notarized by Apple.

<details>
<summary>Build from source on Apple Silicon</summary>

Install Xcode with the macOS 26 SDK, Python 3 and Rust 1.99.1 with rustfmt and Clippy. Run the following from the repository root.

```sh
cargo fetch --locked
sh scripts/check_desktop.sh
python3 scripts/build_desktop.py --without-recovery --archive
```

The verified archive is under `outputs/macos/`. The app uses Tauri 2, a Rust device service and native macOS components. Python is only needed during development. [Development guide in Chinese](DEVELOPMENT.zh-CN.md)

</details>

## Credits

Original code is [MIT licensed](LICENSE). [Themes](outputs/ADV-Theme-Credits.md), [fonts](prototype/references/ADV-FONT-LICENSE.txt) and third-party artwork retain their own terms. Some characters are for noncommercial use only. Screenshots show the app with sample device data and [M5Stack hardware photos](https://docs.m5stack.com/en/core/Cardputer-Adv).
