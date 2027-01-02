// SPDX-License-Identifier: Apache-2.0
import OverlayABI
import class Foundation.JSONDecoder
import class Foundation.JSONEncoder

@main struct Coding {
    static func main() throws {
        let encoder = JSONEncoder(), decoder = JSONDecoder()
        let size = CGSize(width: -10.5, height: 3)
        let rect = CGRect(origin: CGPoint(x: 1, y: 2.25), size: size)
        let bytes = try encoder.encode(rect)
        precondition(String(decoding: bytes, as: UTF8.self) == "[[1,2.25],[-10.5,3]]")
        let copy = try decoder.decode(CGRect.self, from: bytes)
        precondition(copy.origin.x == 1 && copy.origin.y == 2.25 && copy.size == size)
        let decoded = try decoder.decode(CGSize.self, from: encoder.encode(size))
        precondition(decoded == size && decoded != CGSize(width: 3, height: -10.5))
        precondition(CGSize(width: -0.0, height: 1) == CGSize(width: 0, height: 1))
        let extra = try decoder.decode(CGSize.self, from: .init("[-10.5,3,4]".utf8))
        precondition(extra == size)
        let nested = try decoder.decode(CGRect.self, from: .init("[[1,2,3],[-10.5,3,4],5]".utf8))
        precondition(nested.origin.x == 1 && nested.origin.y == 2 && nested.size == size)
        let nan = CGSize(width: .nan, height: 1)
        precondition(nan != nan)
        for input in ["[]", "[1]", "[null,1]", "[true,1]", "{}", "[1,\"2\"]"] {
            precondition((try? decoder.decode(CGSize.self, from: .init(input.utf8))) == nil)
        }
        for input in ["[]", "[[1],[2,3]]", "[[1,2],[3]]",
                      "[1,2,3,4]", "[[1,2],[3,null]]"] {
            precondition((try? decoder.decode(CGRect.self, from: .init(input.utf8))) == nil)
        }
    }
}
