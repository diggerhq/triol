// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import HostingKit

@main struct Client {
    static func main() {
        let host = NSHostingView(rootView: Label("Add", systemImage: "plus"))
        host.rootView = Label("I", systemImage: "plus")
        precondition(host.needsDisplay)
    }
}
