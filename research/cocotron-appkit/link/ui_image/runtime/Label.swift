// SPDX-License-Identifier: Apache-2.0
import HostingKit
import LabelKit
import LeafRaster
import ObjectiveC
import Presentation

/// A top-down, straight RGBA8 bitmap with one pixel per point.
public struct LabelBitmap {
    public let width, height: Int
    public let bytes: [UInt8]

    public init?(width: Int, height: Int, bytes: [UInt8]) {
        guard (1...4096).contains(width), (1...4096).contains(height),
              bytes.count == width * height * 4 else { return nil }
        self.width = width
        self.height = height
        self.bytes = bytes
    }
}

public protocol BitmapContent {
    func bitmap(fontPath: String) -> LabelBitmap?
}

public struct Image: BitmapContent {
    private let name: String
    public init(systemName: String) { name = systemName }

    public func bitmap(fontPath: String) -> LabelBitmap? {
        guard !name.utf8.contains(0),
              let image = name.withCString({ TirolLookup($0, nil, 1) }),
              let rep = TirolRep(image) else { return nil }
        let w = Int(rep.pixelsWide), h = Int(rep.pixelsHigh)
        guard (1...4096).contains(w), (1...4096).contains(h) else { return nil }
        var pixels = [UInt8](repeating: 0, count: 4*w*h)
        guard TirolRGBA(rep, &pixels, Int32(w), Int32(h)) == 1 else { return nil }
        return LabelBitmap(width: w, height: h, bytes: pixels)
    }
}

public struct Text: BitmapContent {
    private let key: LocalizedStringKey
    public init(_ key: LocalizedStringKey) { self.key = key }

    public func bitmap(fontPath: String) -> LabelBitmap? {
        guard let string = key.resolved(using: { key in
            guard !key.utf8.contains(0) else { return nil }
            return key.withCString { name in
                guard let translated = LabelTranslation(name) else { return nil }
                return String(validatingCString: translated)
            }
        }), string.unicodeScalars.count <= 65536,
        let line = GlyphLine([GlyphSpan(path: fontPath, size: 13,
            text: string.unicodeScalars.map(\.value), ink: LeafColor(r: 0,g: 0,b: 0,a: 255))])
        else { return nil }
        return LabelBitmap(width: line.width, height: line.height, bytes: line.rgba)
    }
}

public struct Label<Title: BitmapContent, Icon: BitmapContent>: BitmapContent {
    public let title: Title
    public let icon: Icon
    public init(title: () -> Title, icon: () -> Icon) {
        self.title = title()
        self.icon = icon()
    }

    public func bitmap(fontPath: String) -> LabelBitmap? {
        guard let left = icon.bitmap(fontPath: fontPath),
              let right = title.bitmap(fontPath: fontPath) else { return nil }
        let w = left.width + 4 + right.width, h = max(left.height, right.height)
        guard w <= 4096 else { return nil }
        var pixels = [UInt8](repeating: 0, count: w*h*4)
        for (child, x) in [(left, 0), (right, left.width + 4)] {
            let offset = (h - child.height) / 2
            let stride = child.width * 4
            for y in 0..<child.height {
                let start = ((y + offset) * w + x) * 4
                pixels[start..<(start + stride)] = child.bytes[(y*stride)..<((y+1)*stride)]
            }
        }
        return LabelBitmap(width: w, height: h, bytes: pixels)
    }
}

extension Label where Title == Text, Icon == Image {
    public init(_ titleKey: LocalizedStringKey, systemImage name: String) {
        self.init(title: { Text(titleKey) }, icon: { Image(systemName: name) })
    }
}

open class NSHostingView<Content: BitmapContent>: NSView {
    open var rootView: Content { didSet { needsDisplay = true } }
    public var fontPath = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf" {
        didSet { needsDisplay = true }
    }

    public init(rootView: Content) {
        self.rootView = rootView
        super.init(frame: NSRect())
    }

    @available(*, unavailable, message: "A decoded host needs explicit root content")
    public required init?(coder: TirolHostingCoderRef) { return nil }

    open override var isFlipped: Bool { true }
    open override func draw(_ dirtyRect: NSRect) {
        guard let plane = rootView.bitmap(fontPath: fontPath) else { return }
        _ = TirolPresent(self, plane.bytes, Int32(plane.width), Int32(plane.height))
    }
}
