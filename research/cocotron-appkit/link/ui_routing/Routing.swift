// SPDX-License-Identifier: Apache-2.0
import struct Foundation.URL
#if os(macOS)
import HostingKit
import ColorKit
import struct UniformTypeIdentifiers.UTType
public typealias DropType = UTType
public typealias DropItem = NSItemProvider
#else
import struct Foundation.CGPoint
import struct Foundation.Data
// Linux drags supply bytes keyed by the offered media type.
public typealias DropType = String
public typealias DropItem = [String: Data]
#endif

public struct OpenURLAction {
    public enum Result { case handled, discarded, systemAction }
    private let handler: (URL) -> Result
    private let system: (URL) -> Bool

    public init(handler: @escaping (URL) -> Result) {
        self.init(handler: handler, system: { _ in false })
    }

    public init(handler: @escaping (URL) -> Result, system: @escaping (URL) -> Bool) {
        self.handler = handler
        self.system = system
    }

    public func callAsFunction(_ url: URL) { self(url, completion: { _ in }) }
    public func callAsFunction(_ url: URL, completion: (Bool) -> Void) {
        switch handler(url) {
        case .handled: completion(true)
        case .discarded: completion(false)
        case .systemAction: completion(system(url))
        }
    }
}

private enum OpenKey: EnvironmentKey {
    static var defaultValue: OpenURLAction { OpenURLAction { _ in .discarded } }
}

extension EnvironmentValues {
    public var openURL: OpenURLAction {
        get { self[OpenKey.self] }
        set { self[OpenKey.self] = newValue }
    }
}

public struct DropInfo {
    public let location: CGPoint
    private let items: [DropItem]
    public init(location: CGPoint, items: [DropItem]) {
        self.location = location
        self.items = items
    }

    private func matches(_ item: DropItem, _ types: [DropType]) -> Bool {
        types.contains { type in
            #if os(macOS)
            type.identifier.withCString { TirolOffers(item, $0) }
            #else
            item[type] != nil
            #endif
        }
    }
    public func hasItemsConforming(to types: [DropType]) -> Bool {
        items.contains { matches($0, types) }
    }
    public func itemProviders(for types: [DropType]) -> [DropItem] {
        items.filter { matches($0, types) }
    }
}

public protocol DropDelegate {
    func validateDrop(info: DropInfo) -> Bool
    func performDrop(info: DropInfo) -> Bool
    func dropEntered(info: DropInfo)
    func dropUpdated(info: DropInfo) -> DropProposal?
    func dropExited(info: DropInfo)
}

extension DropDelegate {
    public func validateDrop(info: DropInfo) -> Bool { true }
    public func dropEntered(info: DropInfo) {}
    public func dropUpdated(info: DropInfo) -> DropProposal? { nil }
    public func dropExited(info: DropInfo) {}
}

private struct Target {
    let types: [DropType]
    let delegate: any DropDelegate
}
private enum TargetKey: EnvironmentKey {
    static var defaultValue: DropSession? { nil }
}

/// One hit-tested subtree per session. The innermost matching target wins.
public final class DropSession {
    fileprivate var targets: [Target] = []
    private var active: (Target, DropInfo)?
    private var operation: DropOperation = .copy
    public init() {}

    public func mount<V: View>(_ content: V, in environment: EnvironmentValues = .init()) -> _ViewOutputs {
        cancel()
        targets.removeAll()
        var env = environment
        env[TargetKey.self] = self
        return V._makeView(view: .init(content), inputs: .init(environment: env))
    }

    public func enter(_ info: DropInfo) -> Bool {
        cancel()
        for target in targets where info.hasItemsConforming(to: target.types) {
            guard target.delegate.validateDrop(info: info) else { continue }
            active = (target, info)
            operation = .copy
            target.delegate.dropEntered(info: info)
            return active != nil
        }
        return false
    }

    public func update(_ info: DropInfo) -> DropOperation? {
        guard let (target, _) = active else { return nil }
        guard info.hasItemsConforming(to: target.types) else { cancel(); return nil }
        active = (target, info)
        if let proposal = target.delegate.dropUpdated(info: info) { operation = proposal.operation }
        return active == nil ? nil : operation
    }

    public func perform() -> Bool {
        guard let (target, info) = active else { return false }
        active = nil
        guard operation != .cancel && operation != .forbidden else {
            target.delegate.dropExited(info: info)
            return false
        }
        return target.delegate.performDrop(info: info)
    }

    public func cancel() {
        let previous = active
        active = nil
        if let (target, info) = previous { target.delegate.dropExited(info: info) }
    }
}

private struct DropView<Content: View>: View {
    let content: Content
    let target: Target
    var body: Never { preconditionFailure("drop attachment uses graph dispatch") }
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let result = Content._makeView(view: .init(view.value.content), inputs: inputs.child)
        inputs.environment[TargetKey.self]?.targets.append(view.value.target)
        return result
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        let result = Content._makeViewList(view: .init(view.value.content), inputs: .init(inputs.view.child))
        inputs.view.environment[TargetKey.self]?.targets.append(view.value.target)
        return result
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    public func onDrop(of types: [DropType], delegate: any DropDelegate) -> some View {
        DropView(content: self, target: Target(types: types, delegate: delegate))
    }
}
