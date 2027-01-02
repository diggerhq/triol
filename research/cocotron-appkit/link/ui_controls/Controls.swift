// SPDX-License-Identifier: Apache-2.0
// Leaf controls built on the button, shape and accessibility layers. Toggle and
// Link activate through plain buttons; ProgressView paints a bar or a ring.
import CoreGraphics
import struct Foundation.URL

public struct Toggle<Label: View>: View {
    let isOn: Binding<Bool>
    let label: Label

    init(isOn: Binding<Bool>, label: Label) {
        self.isOn = isOn
        self.label = label
    }

    public var body: Never { preconditionFailure("a toggle renders as a checkbox button") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let toggle = view.value
        let on = toggle.isOn.wrappedValue
        let box: AnyView
        if on {
            let mark = Check().stroke(style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
            box = AnyView(ZStack { TupleView((RoundedRectangle(cornerRadius: 3).fill(accent(inputs)),
                                               mark.fill(Color.white))) })
        } else {
            let well = inputs.environment.colorScheme == .dark ? Color(white: 0.12) : Color.white
            box = AnyView(RoundedRectangle(cornerRadius: 2).fill(well).padding(1)
                .background(RoundedRectangle(cornerRadius: 3).fill(Color.primary.opacity(0.25))))
        }
        // The checkbox reports its state the way AppKit checkboxes do: 1 or 0.
        let row = HStack(spacing: 6) { TupleView((box.frame(width: 14, height: 14), toggle.label)) }
            .accessibilityAddTraits(.isButton).accessibilityValue(on ? "1" : "0")
        let button = Button(action: { toggle.isOn.wrappedValue.toggle() }) { row }.buttonStyle(PlainButtonStyle())
        return type(of: button)._makeView(view: .init(button), inputs: inputs.child)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

extension Toggle where Label == Text {
    public init(_ titleKey: LocalizedStringKey, isOn: Binding<Bool>) {
        self.init(isOn: isOn, label: Text(titleKey))
    }
}

// A checkmark drawn as an open stroke inside the box.
private struct Check: Shape, PathMask {
    var mask: Self { self }
    func contour(width: Double, height: Double) -> [Vertex] {
        [Vertex(0.25 * width, 0.5 * height), Vertex(0.43 * width, 0.7 * height), Vertex(0.75 * width, 0.3 * height)]
    }
    func contains(x: Double, y: Double, width: Double, height: Double) -> Bool { false }
}

private func accent(_ inputs: _ViewInputs) -> Color { inputs.environment.tintColor ?? .accentColor }

public struct Link<Label: View>: View {
    let destination: URL
    let label: Label

    public init(destination: URL, label: () -> Label) {
        self.destination = destination
        self.label = label()
    }

    public var body: Never { preconditionFailure("a link renders as a plain button") }

    // The open action is read from the environment where the link appears.
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let open = inputs.environment.openURL
        let destination = view.value.destination
        let button = Button(action: { open(destination) }) { view.value.label }.buttonStyle(PlainButtonStyle())
        // Link text takes the accent unless the label picks its own color.
        var environment = inputs.environment
        environment.foregroundColor = accent(inputs)
        return type(of: button)._makeView(view: .init(button), inputs: .init(environment: environment, depth: inputs.depth - 1))
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public struct ProgressView<Label: View, CurrentValueLabel: View>: View {
    private enum Kind { case bar(Double?), ring }
    private let kind: Kind

    public var body: Never { preconditionFailure("progress views paint their own track") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let tint = accent(inputs)
        let shape: AnyView
        switch view.value.kind {
        case .ring:
            // Indeterminate progress is a still ring with a quarter arc; there is no spin.
            let line = StrokeStyle(lineWidth: 2, lineCap: .round)
            let ring = RoundedRectangle(cornerRadius: 8)
            shape = AnyView(ZStack { TupleView((ring.stroke(style: line).fill(Color.primary.opacity(0.15)),
                                                 ring.trim(from: 0, to: 0.25).stroke(style: line).fill(tint))) }
                .frame(width: 16, height: 16))
        case .bar(let fraction):
            // The bar fills the offered width; an unknown value leaves only the track.
            let track = Capsule().fill(Color.primary.opacity(0.1))
            // Darwin's CGFloat needs an explicit conversion; on Linux the
            // proxy's Foundation CGFloat is inferred, as in Layering.swift.
            let filled = fraction ?? 0
            shape = AnyView(GeometryReader { proxy in
                #if os(macOS)
                let width = proxy.size.width * CGFloat(filled)
                #else
                let width = proxy.size.width * .init(filled)
                #endif
                return ZStack(alignment: .leading) {
                    TupleView((track, Capsule().fill(tint).frame(width: width)))
                }
            }.frame(height: 6))
        }
        return AnyView._makeView(view: .init(shape), inputs: inputs.child)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

extension ProgressView where CurrentValueLabel == EmptyView {
    public init() where Label == EmptyView { kind = .ring }
}

extension ProgressView {
    public init<V: BinaryFloatingPoint>(value: V?, total: V = 1.0)
    where Label == EmptyView, CurrentValueLabel == EmptyView {
        guard let value, total > 0, value.isFinite, total.isFinite else { kind = .bar(nil); return }
        kind = .bar(Double(min(max(value / total, 0), 1)))
    }
}

// Help is the element's accessibility help; hover tooltips wait on hover regions.
extension View {
    public func help(_ textKey: LocalizedStringKey) -> some View {
        accessibilityAddTraits([]).accessibilityHint(textKey)
    }
    @_disfavoredOverload
    public func help<S: StringProtocol>(_ text: S) -> some View {
        accessibilityAddTraits([]).accessibilityHint(text)
    }
}
