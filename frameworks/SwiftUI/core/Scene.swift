struct Frame: Equatable {
    let path: [String]
    let text: String
    var x = 0
    var y = 0
}

struct Picture: Equatable {
    var width = 0
    var height = 0
    var frames: [Frame] = []

    init() {}
    init(_ label: String, path: [String]) {
        width = label.count
        height = 1
        frames = [Frame(path: path, text: label)]
    }
}

protocol Layout {
    func arrange(_ children: [Picture]) -> Picture
}

// Intrinsic sizes in character cells. Origin is the top left.
enum Stack: Layout {
    case horizontal(Int = 0), vertical(Int = 0)

    func arrange(_ children: [Picture]) -> Picture {
        var result = Picture()
        for (index, child) in children.enumerated() {
            let dx, dy: Int
            switch self {
            case .horizontal(let gap):
                guard gap >= 0 else { unsupported("spacing") }
                dx = result.width + (index == 0 ? 0 : gap)
                dy = 0
            case .vertical(let gap):
                guard gap >= 0 else { unsupported("spacing") }
                dx = 0
                dy = result.height + (index == 0 ? 0 : gap)
            }
            result.frames += child.frames.map {
                var frame = $0
                frame.x += dx
                frame.y += dy
                return frame
            }
            result.width = max(result.width, dx + child.width)
            result.height = max(result.height, dy + child.height)
        }
        return result
    }
}

protocol WindowHost: AnyObject {
    func present(_ picture: Picture)
    func close()
}

final class Scene {
    private let host: any WindowHost
    private var root: Node?
    private var last: Picture?

    init(_ item: Child, host: any WindowHost) {
        self.host = host
        root = Node(item)
    }

    func update() -> [[String]] {
        guard let root else { unsupported("closed_window") }
        var trace = [[String]]()
        let picture = root.update(trace: &trace)
        if last != picture {
            host.present(picture)
            last = picture
        }
        return trace
    }

    func activate(_ path: [String]) -> Bool { root?.activate(path[...]) ?? false }

    func close() {
        guard root != nil else { return }
        root = nil
        last = nil
        host.close()
    }
}
