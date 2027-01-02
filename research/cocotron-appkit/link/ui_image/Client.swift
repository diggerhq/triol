// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
#if os(macOS)
import HostingKit
import ColorKit
public func inputView(_ input: NSImage) -> any View { Image(nsImage: input) }
public func convert(_ source: NSImage, bundle: NSBundle?, key: LocalizedStringKey) -> [NSImage?] {
    let input = Image(nsImage: source)
    let optional: Image? = input
    let sized = input.resizable(capInsets: .init(_all: 1), resizingMode: .stretch)
    let named = Image("icon.png", bundle: bundle)
    let symbol = Image(systemName: "plus")
    let label = Label(key, systemImage: "plus")
    return [ImageRenderer(content: optional).nsImage, ImageRenderer(content: sized).nsImage, ImageRenderer(content: named).nsImage,
            ImageRenderer(content: symbol).nsImage, ImageRenderer(content: label).nsImage]
}
public func change(_ host: NSHostingView<Label<Text, Image>>) {
    host.rootView = Label(title: { Text(String("I")) }, icon: { Image(systemName: "plus") })
}
#endif
