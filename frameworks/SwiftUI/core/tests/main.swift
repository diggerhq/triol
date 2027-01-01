import Observation

final class TestWindow: WindowHost {
    var presentations = 0
    var closes = 0
    var picture = Picture()
    func present(_ picture: Picture) {
        self.picture = picture
        presentations += 1
    }
    func close() { closes += 1 }
}

@Observable final class Model: Equatable {
    static func == (lhs: Model, rhs: Model) -> Bool { lhs === rhs }
    var rows = ["a", "b"]
    let prefix = Cell("Count")
}

struct Counter: View {
    let name: String
    func body(_ context: Context) -> [Child] {
        @State(context, "count") var count = 0
        Child("value", Leaf(), label: "\(name)=\(count)")
        Child("plus", Leaf(), label: "+", action: increment($count))
    }
    private func increment(_ binding: Binding<Int>) -> () -> Void {
        { binding.wrappedValue += 1 }
    }
}

struct Rows: View {
    let model: Model
    func body(_ context: Context) -> [Child] {
        for id in model.rows {
            Child(id, Counter(name: id), stack: .horizontal(1))
        }
    }
}

struct Header: View {
    let model: Model
    func body(_ context: Context) -> [Child] {
        @Environment(model.prefix) var title: String
        Child("total", Counter(name: title), stack: .horizontal(1))
    }
}

struct Sibling: View {
    let model: Model
    func body(_ context: Context) -> [Child] {
        Child("text", Leaf(), label: constant())
    }
    private func constant() -> String {
        if CommandLine.arguments.contains("mutant") { _ = model.rows }
        return "Fixed"
    }
}

struct Demo: View {
    let model: Model
    func body(_ context: Context) -> [Child] {
        Child("header", Header(model: model))
        Child("list", Rows(model: model))
        Child("sibling", Sibling(model: model))
    }
}

let window = TestWindow()
let model = Model()
let scene = Scene(Child("app", Demo(model: model)), host: window)
print("v=0")
while let event = readLine() {
    switch event {
    case "open", "idle": break
    case "reverse": model.rows.reverse()
    case "remove": model.rows.removeLast()
    case "insert": model.rows.append("a")
    case "rename": model.prefix.value = "Total"
    case "duplicate": model.rows = ["a", "a"]
    case "close":
        scene.close()
        scene.close()
        precondition(window.closes == 1 && !scene.activate(["app","header","total","plus"]))
        print("close", window.closes)
        continue
    default:
        precondition(scene.activate(event.split(separator: "/").map(String.init)))
    }
    let trace = scene.update().map { $0.joined(separator: "/") }
    let picture = window.picture
    let frames = picture.frames.map { "\($0.x),\($0.y)=\($0.text)" }
    print(event, trace.joined(separator: ","), window.presentations,
          "\(picture.width)x\(picture.height)", frames.joined(separator: " "))
}
