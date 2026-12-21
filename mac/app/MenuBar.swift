import AppKit
import SwiftUI

// Brand art and colors are the same local resources as the main window.
struct TrayArt {
    let pet, wordmark: NSImage
    let ink, muted, accent, rule, paper, rail, label, link, edge, key, idle, ready: Color
    let statusImage: NSImage

    init?(ui: URL) {
        guard let pet = NSImage(contentsOf: ui.appendingPathComponent("fovea.png")),
              let wordmark = NSImage(contentsOf: ui.appendingPathComponent("fovea-wordmark.png")),
              let css = try? String(contentsOf: ui.appendingPathComponent("mac.css"), encoding: .utf8)
        else { return nil }
        self.pet = pet
        self.wordmark = wordmark
        var colors: [String: NSColor] = [:]
        for match in css.matches(of: #/--([a-z-]+)\s*:\s*#([0-9a-fA-F]{6})\s*;/#) {
            guard let rgb = Int(match.2, radix: 16) else { continue }
            colors[String(match.1)] = NSColor(srgbRed: CGFloat(rgb >> 16) / 255,
                green: CGFloat(rgb >> 8 & 255) / 255, blue: CGFloat(rgb & 255) / 255, alpha: 1)
        }
        guard let yellow = colors["accent"], let text = colors["ink"],
              let secondary = colors["muted"], let line = colors["rule"],
              let paper = colors["tray-paper"], let rail = colors["tray-rail"],
              let label = colors["tray-label"], let link = colors["tray-link"],
              let edge = colors["tray-edge"], let key = colors["tray-key"],
              let idle = colors["tray-idle"], let ready = colors["tray-ready"] else { return nil }
        ink = Color(text); muted = Color(secondary); accent = Color(yellow); rule = Color(line)
        self.paper = Color(paper); self.rail = Color(rail); self.label = Color(label)
        self.link = Color(link); self.edge = Color(edge); self.key = Color(key)
        self.idle = Color(idle); self.ready = Color(ready)

        // A fixed width keeps adjacent menu extras still when the battery changes.
        statusImage = NSImage(size: NSSize(width: 60, height: 19), flipped: false) { _ in
            NSGraphicsContext.current?.imageInterpolation = .high
            pet.draw(in: NSRect(x: 0, y: 0.5, width: 23, height: 18.32))
            yellow.setFill()
            NSBezierPath(roundedRect: NSRect(x: 27, y: 1.5, width: 33, height: 16),
                         xRadius: 4, yRadius: 4).fill()
            let font = NSFont.systemFont(ofSize: 11, weight: .heavy)
            let rounded = font.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: 11) }
            let badge = NSAttributedString(string: "ADV", attributes: [.font: rounded ?? font,
                                            .foregroundColor: text, .kern: 0.25])
            let size = badge.size()
            badge.draw(at: NSPoint(x: 43.5 - size.width / 2, y: 9.5 - size.height / 2))
            return true
        }
        statusImage.isTemplate = false
        statusImage.accessibilityDescription = "Fovea ADV"
    }
}

enum TrayAction: Equatable {
    case home, settings, voice, shortcut, history, profile(Int), bridge(Bool)
}

private struct BridgeSwitch: ToggleStyle {
    let art: TrayArt
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            Capsule().fill(configuration.isOn ? art.ready : art.idle)
                .frame(width: 38, height: 23)
                .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                    Circle().fill(.white).frame(width: 18, height: 18)
                        .shadow(color: .black.opacity(0.18), radius: 1, y: 1).padding(2.5)
                }
        }
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.switch)
        }
    }
}

struct VoiceTray: View {
    let state: TrayState
    let art: TrayArt
    let action: (TrayAction) -> Void
    static let size = CGSize(width: 356, height: 515)

    private func t(_ cn: String, _ en: String) -> String { state.english ? en : cn }

    private var brand: some View {
        HStack(spacing: 7) {
            Image(nsImage: art.pet).resizable().interpolation(.high).scaledToFit().frame(width: 36)
            Image(nsImage: art.wordmark).resizable().interpolation(.high).scaledToFit().frame(width: 76).offset(y: 2)
            Text("ADV").font(.system(size: 12, weight: .heavy, design: .rounded)).tracking(0.3)
                .frame(width: 38, height: 20).background(art.accent, in: RoundedRectangle(cornerRadius: 5))
                .offset(y: 2)
        }
        .accessibilityElement(children: .ignore).accessibilityLabel("Fovea ADV")
    }

    private func dot(_ on: Bool) -> some View {
        Circle().fill(on ? art.ready : art.idle).frame(width: 7, height: 7).accessibilityHidden(true)
    }
    private var arrow: some View {
        Image(systemName: "chevron.right").font(.system(size: 11, weight: .medium))
            .frame(width: 18).accessibilityHidden(true)
    }
    private func row<Content: View>(_ title: String, height: CGFloat, @ViewBuilder content: () -> Content) -> some View {
        HStack(spacing: 8) {
            Text(title).tracking(state.english ? 0 : 0.15).layoutPriority(1)
            Spacer(minLength: 0)
            content()
        }
        .padding(.horizontal, 1).padding(.bottom, 1).frame(height: height).contentShape(Rectangle())
        .overlay(alignment: .bottom) { art.rule.frame(height: 1) }
    }

    private var bridgeControl: some View {
        Group {
            if !state.readOnly && (state.canToggle || state.enabled) {
                Toggle(t("语音桥", "Voice bridge"), isOn: Binding(
                    get: { state.enabled }, set: { action(.bridge($0)) }))
                    .toggleStyle(BridgeSwitch(art: art)).disabled(!state.canToggle)
            } else {
                HStack(spacing: 6) {
                    dot(state.ready)
                    Text(state.bridge).font(.system(size: 12, weight: .medium)).foregroundStyle(art.muted)
                }
            }
        }
    }

    private var modes: some View {
        HStack(spacing: 3) {
            ForEach([1, 0], id: \.self) { mode in
                let selected = state.profile?.mode == mode
                let title = mode == 1 ? "Typeless" : t("普通长按", "Hold")
                Button { if !selected { action(.profile(mode)) } } label: {
                    Text(title).font(.system(size: 13, weight: selected ? .semibold : .medium))
                        .foregroundStyle(selected ? art.ink : art.label)
                        .frame(width: 74, height: 28).offset(y: -0.5)
                        .background {
                            if selected {
                                RoundedRectangle(cornerRadius: 7).fill(Color.white)
                                    .shadow(color: .black.opacity(0.14), radius: 1.5, y: 1)
                            }
                        }
                        .contentShape(Rectangle())
                }
                .disabled(!state.canEdit)
                .accessibilityAddTraits(selected ? .isSelected : [])
                .help(state.modeHint ?? t("直接切换并保存到 ADV", "Switch and save directly to ADV"))
            }
        }
        .padding(3).background(art.rail, in: RoundedRectangle(cornerRadius: 9))
    }

    @ViewBuilder private var keycaps: some View {
        if let keys = state.profile?.keys {
            if keys.isEmpty {
                Text(t("仅音频", "Audio only")).foregroundStyle(art.muted)
            } else {
                let compact = keys.count >= 4
                HStack(spacing: compact ? 3 : 7) {
                    ForEach(keys, id: \.self) { key in
                        Text(key).font(.system(size: compact ? 11 : 13, weight: .medium))
                            .padding(.horizontal, compact ? 4 : 8).frame(minWidth: 24, minHeight: 26)
                            .background {
                                RoundedRectangle(cornerRadius: 5).fill(art.key)
                                    .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(art.edge))
                                    .shadow(color: art.edge, radius: 0, y: 1)
                            }
                    }
                }
                .accessibilityElement(children: .ignore).accessibilityLabel(keys.joined(separator: " + "))
            }
        } else {
            Text(t("未读取", "Unavailable")).foregroundStyle(art.muted)
        }
        arrow.offset(x: -1)
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                brand
                Spacer()
                Button { action(.settings) } label: {
                    Image(systemName: "gearshape").font(.system(size: 16))
                        .foregroundStyle(art.link).frame(width: 32, height: 32).contentShape(Rectangle())
                }.accessibilityLabel(t("偏好设置", "Settings")).help(t("偏好设置", "Settings"))
            }.frame(height: 32).padding(.top, 20)
            HStack(spacing: 6) {
                dot(state.canTalk)
                Text(state.summary).font(.system(size: 12, weight: .regular)).tracking(-0.18).foregroundStyle(art.muted)
                    .minimumScaleFactor(0.92).help(state.summary)
                Spacer(minLength: 0)
            }.frame(height: 18).padding(.top, 13)
            row(t("语音桥", "Voice bridge"), height: 55) { bridgeControl }
            row(t("语音模式", "Voice mode"), height: 59) {
                if state.modeSaving {
                    ProgressView().controlSize(.small)
                        .accessibilityLabel(t("正在保存", "Saving"))
                }
                modes
            }
            Button { action(.shortcut) } label: {
                row(t("激活键", "Shortcut"), height: 54) {
                    HStack(spacing: 6.5) { keycaps }
                }
            }.help(t("打开激活键设置", "Edit shortcut"))
            Button { action(.voice) } label: {
                row(t("虚拟麦克风", "Virtual mic"), height: 56) {
                    if state.audioReady { Text("ADV 2ch") }
                    else {
                        HStack(spacing: 5) { Text(t("设置语音", "Set up voice")); arrow }
                            .foregroundStyle(art.muted).padding(.trailing, 9)
                    }
                }
            }
            Button { action(.history) } label: {
                HStack(spacing: 5) {
                    Text(t("听写记录", "Dictation history"))
                    Spacer()
                    Text(state.historyStatus)
                    arrow
                }.padding(.horizontal, 1).frame(height: 40).contentShape(Rectangle())
            }.foregroundStyle(art.link)
            if state.showServiceSettings {
                Button { action(.settings) } label: {
                    Label(state.prompt, systemImage: "slider.horizontal.3")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(art.ink).frame(maxWidth: .infinity).frame(height: 43)
                        .background(art.accent, in: RoundedRectangle(cornerRadius: 10))
                        .contentShape(Rectangle())
                }.padding(.top, 16)
            } else {
                // Only the device can start capturing speech.
                HStack(spacing: 7) {
                    Image(systemName: state.updating ? "cpu" : state.active ? "waveform" : "mic").font(.system(size: 16))
                    Text(state.prompt).font(.system(size: 13, weight: .medium))
                }
                .foregroundStyle(state.updating ? art.ink : .white).frame(maxWidth: .infinity).frame(height: 43)
                .background(state.updating ? art.rail : state.active ? art.ready : art.ink.opacity(state.canTalk ? 1 : 0.48),
                            in: RoundedRectangle(cornerRadius: 10))
                .padding(.top, 16)
            }
            let hint = state.active || state.updating || state.profile == nil ? state.hint : state.modeHint ?? state.hint
            Text(hint).font(.system(size: 12, weight: .regular)).foregroundStyle(art.muted)
                .frame(height: 18).padding(.top, 8).help(hint)
            Button { action(.home) } label: {
                HStack(spacing: 7) {
                    RoundedRectangle(cornerRadius: 1.5).stroke(lineWidth: 1.35)
                        .overlay(alignment: .leading) { Rectangle().frame(width: 1.35).padding(.leading, 4.6) }
                        .frame(width: 15, height: 12).accessibilityHidden(true)
                    Text(t("打开主窗口", "Open main window"))
                }.frame(maxWidth: .infinity).frame(height: 33)
                    .background(.white, in: RoundedRectangle(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(art.edge))
                    .shadow(color: .black.opacity(0.04), radius: 1, y: 1)
                    .contentShape(Rectangle())
            }.padding(.top, 24)
            Spacer(minLength: 0)
        }
        .font(.system(size: 13, weight: .medium)).foregroundStyle(art.ink)
        .lineLimit(1).buttonStyle(.plain).padding(.horizontal, 20)
        .frame(width: Self.size.width, height: Self.size.height)
        .background(art.paper).environment(\.colorScheme, .light)
    }
}

// A menu extra can receive its action while AppKit still reports a zero-height
// host. Only in that case, anchor below the menu bar on the clicked display.
@MainActor
enum TrayPlacement {
    static func point(mouseX: CGFloat, frame: NSRect, visible: NSRect, thickness: CGFloat) -> NSPoint {
        let x = min(max(mouseX, visible.minX + 1), visible.maxX - 1)
        let y = min(visible.maxY, frame.maxY - thickness)
        return NSPoint(x: x.rounded(.down), y: y.rounded(.down) - 1)
    }

    static func fallback(for button: NSStatusBarButton) -> NSPoint? {
        if let window = button.window, !window.frame.isEmpty, !button.bounds.isEmpty { return nil }
        let mouse = NSEvent.mouseLocation
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) })
            ?? button.window?.screen ?? NSScreen.main else { return nil }
        return point(mouseX: mouse.x, frame: screen.frame, visible: screen.visibleFrame,
                     thickness: NSStatusBar.system.thickness)
    }

    static func show(_ menu: NSMenu, from button: NSStatusBarButton) {
        if let point = fallback(for: button) {
            menu.popUp(positioning: nil, at: point, in: nil)
        } else {
            menu.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.maxY), in: button)
        }
    }
}

// Keep the status item stable while the device streams. Only a visible panel
// needs to repaint, and it never owns a second Bluetooth or audio session.
@MainActor
final class TrayPopover: NSObject, NSPopoverDelegate {
    let art: TrayArt
    private let popover = NSPopover()
    private var content: NSHostingController<VoiceTray>?
    private var anchor: NSPanel?
    private let perform: (TrayAction, TrayState) -> Void

    init(art: TrayArt, perform: @escaping (TrayAction, TrayState) -> Void) {
        self.art = art
        self.perform = perform
        super.init()
        popover.delegate = self
        popover.behavior = .transient
        popover.animates = false
        popover.appearance = NSAppearance(named: .aqua)
    }

    private func releaseAnchor() {
        anchor?.orderOut(nil)
        anchor = nil
    }

    func popoverDidClose(_ notification: Notification) { releaseAnchor() }
    func close() {
        if popover.isShown { popover.close() }
        releaseAnchor()
    }

    private func panel(_ state: TrayState) -> VoiceTray {
        VoiceTray(state: state, art: art) { [weak self] action in
            switch action {
            case .bridge, .profile: break
            default: self?.close()
            }
            self?.perform(action, state)
        }
    }

    func refresh(_ state: TrayState) {
        guard popover.isShown, let content, content.rootView.state != state else { return }
        content.rootView = panel(state)
    }

    func toggle(from button: NSStatusBarButton, state: TrayState) {
        if popover.isShown { close(); return }
        let controller = NSHostingController(rootView: panel(state))
        content = controller
        popover.contentViewController = controller
        popover.contentSize = VoiceTray.size
        guard let point = TrayPlacement.fallback(for: button) else {
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            return
        }
        // Never detach the real status button or take focus from the typing app.
        let host = NSPanel(contentRect: NSRect(origin: point, size: NSSize(width: 1, height: 1)),
                           styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        host.isOpaque = false
        host.backgroundColor = .clear
        host.ignoresMouseEvents = true
        host.hasShadow = false
        host.animationBehavior = .none
        host.collectionBehavior = [.moveToActiveSpace, .transient, .fullScreenAuxiliary, .ignoresCycle]
        host.level = .statusBar
        guard let view = host.contentView else { return }
        anchor = host
        host.orderFrontRegardless()
        popover.show(relativeTo: view.bounds, of: view, preferredEdge: .minY)
        if !popover.isShown { releaseAnchor() }
    }
}
