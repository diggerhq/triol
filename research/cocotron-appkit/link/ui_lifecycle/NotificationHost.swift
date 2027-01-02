// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import Foundation
import Notices

@main struct NoticeTests {
    static func main() {
        let center = NotificationCenter()
        let name = Notification.Name("Inspector")
        let first = NSObject(), second = NSObject()
        var delivered: [Int] = []
        func panel(_ sender: NSObject) -> some View {
            EmptyView().onReceive(center.publisher(for: name, object: sender)) { note in
                if let mode = note.userInfo?["mode"] as? Int { delivered.append(mode) }
            }
        }
        func post(_ sender: NSObject, _ mode: Int) {
            center.post(name: name, object: sender, userInfo: ["mode": mode])
        }
        do {
            var host = HostingRoot(panel(first))
            _ = host.snapshot()
            _ = host.snapshot()
            post(second, 0)
            post(first, 1)
            host.rootView = panel(second)
            _ = host.snapshot()
            post(first, 2)
            post(second, 3)
            withExtendedLifetime(host) {}
        }
        post(second, 4)
        precondition(delivered == [1, 3])
        print("PASS notification publisher filtering, redraw, replacement and hosting root teardown")
    }
}
