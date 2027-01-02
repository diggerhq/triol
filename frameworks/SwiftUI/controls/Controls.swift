// SPDX-License-Identifier: Apache-2.0
// Factories for the U15 graph. Construct children in the observing parent's body.
func Text(_ id: String, _ value: String) -> Child {
    Child(id, Leaf(), label: value)
}

func Button(_ id: String, _ title: String, action: @escaping () -> Void) -> Child {
    Child(id, Leaf(), label: title, action: action)
}

func Toggle(_ id: String, _ title: String, isOn: Binding<Bool>) -> Child {
    Button(id, title + (isOn.wrappedValue ? " [on]" : " [off]")) {
        isOn.wrappedValue.toggle()
    }
}

// The editor owns composition and selection. Only a committed edit writes back.
protocol TextEditor {
    func edit(_ initial: String) -> String?
}

func TextField(_ id: String, _ title: String, text: Binding<String>,
               editor: any TextEditor, onCommit: @escaping () -> Void = {}) -> Child {
    Button(id, title + ": " + text.wrappedValue) {
        guard let value = editor.edit(text.wrappedValue) else { return }
        text.wrappedValue = value
        onCommit()
    }
}

// Child actions are opaque. A new group must reconcile even for identical labels,
// or a retained node can dispatch through an obsolete binding.
private final class GroupContent: View {
    let children: [Child]
    init(_ children: [Child]) { self.children = children }
    static func == (lhs: GroupContent, rhs: GroupContent) -> Bool { lhs === rhs }
    func body(_ context: Context) -> [Child] { return children }
}

private func group(_ id: String, _ children: [Child], stack: Stack = .vertical()) -> Child {
    Child(id, GroupContent(children), stack: stack)
}

struct Choice<Value: Equatable> {
    let id: String
    let title: String
    let value: Value
}

private func choices<Value>(_ id: String, _ items: [Choice<Value>],
                            selection: Binding<Value>, marker: String) -> Child {
    let selected = selection.wrappedValue
    return group(id, items.map { item in
        Button(item.id, (selected == item.value ? marker : "  ") + item.title) {
            selection.wrappedValue = item.value
        }
    })
}

func Picker<Value>(_ id: String, selection: Binding<Value>, options: [Choice<Value>]) -> Child {
    choices(id, options, selection: selection, marker: "* ")
}

func List<Value>(_ id: String, selection: Binding<Value>, rows: [Choice<Value>]) -> Child {
    choices(id, rows, selection: selection, marker: "> ")
}

func Form(_ id: String, @ViewBuilder content: () -> [Child]) -> Child {
    group(id, content())
}

func NavigationSplitView(_ id: String, sidebar: () -> Child,
                         @ViewBuilder detail: () -> [Child]) -> Child {
    group(id, [sidebar(), group("detail", detail())], stack: .horizontal(2))
}

// Mount just one branch so background actions are unreachable during presentation.
func sheet(_ id: String, isPresented: Binding<Bool>, onDismiss: @escaping () -> Void = {},
           @ViewBuilder background: () -> [Child], @ViewBuilder content: () -> [Child]) -> Child {
    guard isPresented.wrappedValue else { return group(id, background()) }
    return group(id, [
        group("sheet", content()),
        Button("dismiss", "Close") {
            guard isPresented.wrappedValue else { return }
            isPresented.wrappedValue = false
            onDismiss()
        }
    ])
}

struct Command {
    let id: String
    let title: String
    let enabled: Bool
    let action: () -> Void

    func invoke() {
        guard enabled else { return }
        action()
    }
}

func Menu(_ id: String, _ title: String, isOpen: Binding<Bool>, commands: [Command]) -> Child {
    var children = [Button("open", title) { isOpen.wrappedValue.toggle() }]
    if isOpen.wrappedValue {
        children.append(group("commands", commands.map { command in
            guard command.enabled else { return Text(command.id, command.title + " [disabled]") }
            return Button(command.id, command.title) {
                isOpen.wrappedValue = false
                command.invoke()
            }
        }))
    }
    return group(id, children)
}
