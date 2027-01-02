// SPDX-License-Identifier: Apache-2.0
// Host test inputs for Ghostty's screen and terminal-position calculations.
typealias CGFloat = Double
struct Area {
    let width: Double
    let height: Double
}
struct NSScreen {
    let frame = Area(width: 400, height: 300)
    let visibleFrame: Area
    let safeAreaInsets = (top: 0.0, bottom: 0.0)
}
struct Menu { let menuBarHeight: Double }
enum NSApp {
    enum Option { case autoHideDock }
    static let mainMenu: Menu? = nil
    static var depth = 0
    static func acquirePresentationOption(_ option: Option) { depth += 1 }
    static func releasePresentationOption(_ option: Option) { depth -= 1 }
}
enum UserDefaults {
    static let ghostty = Preferences()
    struct Preferences {
        func persistentDomain(forName: String) -> [String: Any]? { nil }
    }
}
