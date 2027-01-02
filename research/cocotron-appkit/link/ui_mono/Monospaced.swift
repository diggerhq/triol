// SPDX-License-Identifier: Apache-2.0
enum MonospacedKey: EnvironmentKey {
    static var defaultValue: Bool { false }
}

private struct MonospacedScope<Content: View>: View {
    let content: Content
    let enabled: Bool
    var body: Never { preconditionFailure("monospaced dispatches through the view graph") }

    func child(_ inputs: _ViewInputs) -> _ViewInputs {
        var environment = inputs.environment
        environment[MonospacedKey.self] = enabled
        return .init(environment: environment, depth: inputs.depth - 1)
    }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        return Content._makeView(view: .init(view.value.content), inputs: view.value.child(inputs))
    }

    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        return Content._makeViewList(view: .init(view.value.content), inputs: .init(view.value.child(inputs.view)))
    }

    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    public func monospaced(_ isActive: Bool = true) -> some View {
        MonospacedScope(content: self, enabled: isActive)
    }
}
