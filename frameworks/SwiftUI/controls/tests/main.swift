// SPDX-License-Identifier: Apache-2.0
import Glibc

final class Host: WindowHost, TextEditor {
    var frames = [Frame]()
    var edits: [String?] = [nil, "Café"]
    var closed = false
    func present(_ picture: Picture) { frames = picture.frames }
    func close() { closed = true }
    func edit(_ initial: String) -> String? {
        precondition(initial == "New")
        return edits.removeFirst()
    }
}

final class Preferences: View {
    static func == (lhs: Preferences, rhs: Preferences) -> Bool { lhs === rhs }
    let host = Host()
    let wrong: Bool
    init(wrong: Bool) { self.wrong = wrong }

    @State(Context(), "page") var page = "general"
    @State(Context(), "sync") var sync = false
    @State(Context(), "other") var other = false
    @State(Context(), "name") var name = "New"
    @State(Context(), "size") var size = 1
    @State(Context(), "open") var open = false
    @State(Context(), "modal") var modal = false
    var commits = 0
    var dismissals = 0

    func body(_ context: Context) -> [Child] {
        sheet("root", isPresented: $modal, onDismiss: { self.dismissals += 1 }) {
            NavigationSplitView("split") {
                List("pages", selection: $page, rows: [
                    Choice(id: "general", title: "General", value: "general"),
                    Choice(id: CommandLine.arguments.contains("--duplicate") ? "general" : "work", title: "Work", value: "work")
                ])
            } detail: {
                Form("prefs") {
                    Text("title", page)
                    Toggle("sync", "Sync", isOn: (page == "work") != wrong ? $sync : $other)
                    TextField("name", "Name", text: $name, editor: host) { self.commits += 1 }
                    Picker("size", selection: $size, options: [
                        Choice(id: "small", title: "Small", value: 1),
                        Choice(id: "large", title: "Large", value: 2)
                    ])
                }
            }
            Menu("file", "File", isOpen: $open, commands: [
                Command(id: "save", title: "Save", enabled: sync) { self.modal = true }
            ])
        } content: {
            Text("summary", "\(name) / \(size)")
        }
    }
}

let app = Preferences(wrong: CommandLine.arguments.contains("--wrong"))
let scene = Scene(Child("app", app), host: app.host)
let base = ["app", "root"]
let prefs = "split/detail/prefs/"
func activate(_ path: String, expected: Bool = true) {
    let handled = scene.activate(base + path.split(separator: "/").map(String.init))
    precondition(handled == expected, path)
    _ = scene.update()
}
func frame(_ path: String) -> Frame {
    let key = base + path.split(separator: "/").map(String.init)
    return app.host.frames.first { $0.path == key }!
}

_ = scene.update()
activate("file/open")
activate("file/commands/save", expected: false)
precondition(app.open && !app.modal)
activate("file/open")
activate("split/pages/work")
precondition(frame("split/pages/work").text == "> Work")
precondition(frame(prefs + "title").x == 11 && frame(prefs + "title").text == "work")
activate(prefs + "sync")
if !app.sync || app.other {
    print("FAIL sync=\(app.sync) other=\(app.other)")
    exit(2)
}
precondition(frame(prefs + "sync").text == "Sync [on]")
activate(prefs + "name")
precondition(app.commits == 0 && app.name == "New")
activate(prefs + "name")
precondition(app.commits == 1 && frame(prefs + "name").text == "Name: Café")
activate(prefs + "size/large")
precondition(frame(prefs + "size/large").text == "* Large")
activate("file/open")
activate("file/commands/save")
precondition(!app.open && app.modal && frame("sheet/summary").text == "Café / 2")
activate(prefs + "sync", expected: false)
activate("dismiss")
activate("dismiss", expected: false)
precondition(app.dismissals == 1 && !app.modal && app.sync && app.page == "work")
activate("file/commands/save", expected: false)
scene.close()
precondition(app.host.closed && !scene.activate(base))
print("PASS page=\(app.page) sync=\(app.sync) other=\(app.other) name=\(app.name) size=\(app.size) commits=\(app.commits) dismissals=\(app.dismissals)")
