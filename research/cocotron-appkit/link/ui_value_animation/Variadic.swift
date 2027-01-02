// SPDX-License-Identifier: Apache-2.0
public enum _VariadicView {
    @frozen public struct Tree<Root, Content> {
        public let root: Root
        public let content: Content
        public init(_ root: Root, content: () -> Content) {
            self.root = root
            self.content = content()
        }
    }
}

// The root consumes ordered child snapshots, including empty and multi-item views.
public protocol _VariadicView_ViewRoot {
    associatedtype Body: View
    func body(children: _VariadicView_Children) -> Body
}

public struct _VariadicView_Children: RandomAccessCollection {
    public struct Element: View {
        fileprivate let output: _ViewOutputs
        public var body: Never { preconditionFailure("child holds a rendered snapshot") }
        public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
            view.value.output
        }
        public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
            _ViewListOutputs([view.value.output])
        }
        public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
    }

    fileprivate let items: [_ViewOutputs]
    public var startIndex: Int { items.startIndex }
    public var endIndex: Int { items.endIndex }
    public subscript(index: Int) -> Element { Element(output: items[index]) }
}

extension _VariadicView.Tree: View where Root: _VariadicView_ViewRoot, Content: View {
    public var body: Never { preconditionFailure("tree needs the host inputs") }

    private func resolve(_ inputs: _ViewInputs) -> _GraphValue<Root.Body> {
        let children = Content._makeViewList(view: _GraphValue(content), inputs: _ViewListInputs(inputs))
        return _GraphValue(root.body(children: _VariadicView_Children(items: children.items)))
    }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        return Root.Body._makeView(view: view.value.resolve(inputs.child), inputs: inputs.child)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return _ViewListOutputs([_ViewOutputs(.failure(.depthLimit))]) }
        let child = inputs.view.child
        return Root.Body._makeViewList(view: view.value.resolve(child), inputs: _ViewListInputs(child))
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Root.Body._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}
