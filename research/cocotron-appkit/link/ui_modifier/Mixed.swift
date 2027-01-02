// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import HostingKit
import CoreGraphics

struct Native: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView { NSView(frame: NSRect()) }
    func updateNSView(_ nsView: NSView, context: Context) { nsView.needsDisplay = true }
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSView, context: Context) -> CGSize? {
        CGSize(width: CGFloat(proposal.width ?? 30), height: 16)
    }
}

@_spi(Tirol) public func mixed(_ inputs: _ViewInputs, measure: LayoutResult.Measure) -> LayoutResult? {
    let stack = HStack(alignment: .center, spacing: 4) {
        TupleView((Text("Name").padding(.leading, 2), Native().frame(width: 40).offset(y: 3)))
    }
    let output = type(of: stack)._makeView(view: _GraphValue(stack), inputs: inputs)
    guard let layout = LayoutResult.fit(output.node, text: measure),
          layout.leaves.count == 2,
          case .text = layout.leaves[0].node,
          case .platform(let mounted) = layout.leaves[1].node else { return nil }
    let item = layout.leaves[1]
    guard item.width == 40, item.height == 16,
          item.x == layout.leaves[0].width + 6,
          item.y == (layout.height - 16) / 2 + 3 else { return nil }
    let origin = CGPoint(x: CGFloat(item.x), y: CGFloat(item.y))
    let size = CGSize(width: CGFloat(item.width), height: CGFloat(item.height))
    mounted.nativeView.frame = NSRect(origin: origin, size: size)
    return layout
}
