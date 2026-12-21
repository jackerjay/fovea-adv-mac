import Foundation

@main
struct MainWindowTest {
    static func main() throws {
        let config = try Data(contentsOf: URL(fileURLWithPath: "desktop/tauri.conf.json"))
        let root = try JSONSerialization.jsonObject(with: config) as! [String: Any]
        let app = root["app"] as! [String: Any]
        let main = (app["windows"] as! [[String: Any]]).first { $0["label"] as? String == "main" }!
        precondition(main["resizable"] as? Bool == false && main["maximizable"] as? Bool == false)
        let preferred = NSSize(width: main["width"] as! Double, height: main["height"] as! Double)
        func fit(_ width: CGFloat, _ height: CGFloat) -> NSSize {
            fittedWindowSize(preferred: preferred, visible: NSSize(width: width, height: height))
        }
        precondition(fit(2560, 1320) == NSSize(width: 1140, height: 816))
        precondition(fit(1194, 834) == NSSize(width: 1140, height: 802))
        precondition(fit(1280, 720) == NSSize(width: 1140, height: 688))
        precondition(fit(955, 651) == NSSize(width: 940, height: 640))
        precondition(fit(900, 608) == NSSize(width: 900, height: 608))
        precondition(fit(2560, 1320) == preferred)
        print("PASS fixed Mac window, visible display bounds and compact layouts")
    }
}
