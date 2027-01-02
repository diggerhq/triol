// SPDX-License-Identifier: Apache-2.0
import HostingKit

private final class Counter {
    var made = 0
    var updated = 0
    var dismantled = 0
}

@_cdecl("exercise")
public func exercise() -> Int32 {
    let parent = NSView(frame: NSRect())
    let counts = Counter()
    weak var weakView: NSView?
    func session(_ explicit: Bool) -> Bool {
        let mount = ViewMount(coordinator: counts, make: { c in
            c.made += 1
            let view = NSView(frame: NSRect())
            parent.addSubview(view)
            return view
        }, dismantle: { view, c in
            c.dismantled += 1
            view.removeFromSuperview()
        })
        weakView = mount.view
        let previous = counts.updated
        for _ in 0..<2 {
            guard mount.update({ view, c in
                if view === weakView && c === counts && view.superview === parent {
                    c.updated += 1
                    view.needsDisplay = true
                }
            }) else { return false }
        }
        guard counts.updated == previous + 2, mount.view.needsDisplay else { return false }
        if explicit {
            mount.dismantle()
            mount.dismantle()
            guard mount.view.superview == nil, !mount.update({ _, _ in counts.updated += 1 }) else { return false }
        }
        return true
    }
    guard session(true), counts.dismantled == 1 else { return 41 }
    guard session(false), counts.dismantled == 2 else { return 42 }
    guard counts.made == 2, counts.updated == 4 else { return 43 }
    return 37
}
