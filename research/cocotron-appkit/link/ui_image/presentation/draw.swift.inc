    open override var isFlipped: Bool { true }

    // AppKit clips the current context to the invalid region. Keep layout
    // relative to the entire view even for a partial redraw.
    open override func draw(_ dirtyRect: NSRect) {
        let renderer = ImageRenderer(content: host.rootView)
        guard let plane = renderer.raster(width: TirolWidth(self), height: TirolHeight(self),
                                          environment: host.environment) else { return }
        _ = TirolPresent(self, plane.bytes, Int32(plane.width), Int32(plane.height))
    }
