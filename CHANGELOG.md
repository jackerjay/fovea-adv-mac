# Fovea ADV for Mac changelog

[Product overview](README.md) · [Mac builds](https://github.com/jackerjay/fovea-adv-mac/actions/workflows/macos.yml) · [Firmware history](https://github.com/jackerjay/fovea-adv-firmware/blob/codex/main/CHANGELOG.md)

Mac build numbers and device firmware versions are independent. This history includes development milestones as well as public builds.

## 0.5.0 Preview

### Build 57 · Standard Apple Silicon preview

- The disk image includes the menu bar controls from build 55 and the task monitor from build 56. Use firmware 0.4.14 to see tasks on the device.
- This build supports signed USB updates on a paired ADV. The first-install and recovery images stay outside the standard DMG.

### Build 56 · Codex tasks

- Track running tasks and pending requests by session. Open a task to see its recent activity. Reply to pending requests in Codex.
- The Mac sends a short task identifier to compatible firmware. Older firmware continues to receive status events. Message excerpts remain opt-in.

### Build 55 · Voice mode in the menu bar

- Switch between Typeless and Hold without opening the main window. The panel shows the new shortcut after ADV confirms the change.
- Each mode keeps its own shortcut. Switching pauses during dictation, firmware updates and unsaved edits in the main window.

### Build 54 · Standard Apple Silicon preview

- This build brings the clock, menu and window changes from builds 52 and 53 together in the standard disk image.
- The Mac can set the clock on firmware 0.4.10. Use firmware 0.4.11 for UTC, the local offset and clock status.

### Build 53 · Device clock

- The device service sets the ADV clock when it connects, refreshes it every minute and resyncs after USB and Bluetooth switch. You can leave display preview closed and dictation off.
- Firmware 0.4.10 receives the Mac's local time. Firmware 0.4.11 also receives UTC and the current local offset, and reports when the clock is ready.

### Build 52 · Mac menus and window sizing

- Open **About Fovea ADV** from the application menu or Settings. Both open the same panel over the current page. **⌘,** opens Settings.
- The application menus switch between Simplified Chinese and English with the app.
- The window fits the available display area up to 1140 × 816 points. Drag the title bar to move it. The edges and corners no longer resize it.

### [Build 51](https://github.com/jackerjay/fovea-adv-mac/releases/tag/v0.5.0-preview.51) · Software updates and a Mac disk image

- Check for Mac previews and signed device firmware independently under **Settings → Software updates**. Both checks work with the device service stopped.
- Download the Apple Silicon disk image from GitHub, check its SHA-256 digest in the app and save it in Finder. Quit the current app before dragging the new version into Applications.
- Firmware checks compare build numbers even when version labels match. Connect the matched ADV over USB and check again before downloading an update. Installation still requires confirmation on the ADV.
- The standard DMG includes the Mac app and the Applications shortcut. It omits recovery images and has not been notarized by Apple.

### [Build 50](https://github.com/jackerjay/fovea-adv-mac/releases/tag/v0.5.0-preview.50) · Standard preview for Apple Silicon

- Added a GitHub Actions build for the app and Rust device service, with tests, archive verification and a SHA-256 checksum.
- The standard package supports signed USB updates for devices already running a compatible Fovea updater. It omits first-install, migration and recovery images.
- The CI archive uses an ad hoc signature. This preview has not been notarized by Apple.

### Build 49 · About and updates

Added **About Fovea ADV** with the app version, build number, connected firmware and project links. The default firmware source now points to the signed GitHub update channel. Custom sources are still supported.

### Build 48 · Wi-Fi and microSD

Added network setup and a file browser with import and export over USB or paired Wi-Fi. Requires firmware 0.4.9 or later. The keyboard and voice bridge still work without a card.

### Builds 46–47 · Reconnection and live preview

- **47** reduces interruptions when you switch away from a live display preview while a frame is in transit.
- **46** handles missing or late Bluetooth battery readings when the device reconnects. It also restores the connection after the ADV restarts.

### Builds 41–45 · Everyday use

- **45** separates permission to read Codex message excerpts from status reporting.
- **44** verifies downloaded firmware before installation and checks the device after restart.
- **43** brings voice and microSD transcript-copy status to the menu bar.
- **42** improves connection recovery after sleep and USB interruptions.
- **41** keeps large display transfers from triggering unnecessary switches to Bluetooth.

### Earlier 0.5.0 previews

Moved the desktop window to Tauri 2 and the device service to Rust. Added a native macOS menu bar, optional independent service, local dictation history, opt-in text copies on microSD and native Codex hooks.

## 0.4.x

The original Mac app introduced keyboard mapping, the ADV 2ch voice bridge, live display preview and firmware management. It remains the compatibility reference for the 0.5.0 transition.
