// Tirol L15 positive test: generics, protocols, existentials, String<->ObjC
// bridging and Codable, using only the Swift standard library (no Foundation).
// Expected stdout is in expected.txt; the same source is to be built on the
// reference Mac and its output compared.

@_spi(Foundation) import Swift

protocol Shape { var area: Double { get }; var name: String { get } }
struct Square: Shape { var side: Double; var area: Double { side * side }; var name: String { "square" } }
struct Rect: Shape { var w, h: Double; var area: Double { w * h }; var name: String { "rect" } }

func largest<T: Comparable>(_ xs: [T]) -> T? { xs.max() }
struct Stack<Element> { private var items: [Element] = []
  mutating func push(_ e: Element) { items.append(e) }
  mutating func pop() -> Element? { items.popLast() } }

let shapes: [any Shape] = [Square(side: 3), Rect(w: 2, h: 5)]
for s in shapes { print("\(s.name) \(s.area)") }
let boxed: Any = shapes[1]
print("existential cast:", (boxed as? Rect).map { "\($0.w)x\($0.h)" } ?? "nil", boxed is Square)
print("generic max:", largest([3, 9, 4])!, largest(["b", "a"])!)
var st = Stack<String>(); st.push("x"); st.push("y"); print("stack:", st.pop()!, st.pop()!, st.pop() == nil)

// String bridging through the ObjC runtime: the stdlib's own NSString-
// compatible class, round-tripped back to String.
let s = "héllo, wörld 🌍"
let obj: AnyObject = s._bridgeToObjectiveCImpl()
print("bridged:", String(_cocoaString: obj) == s, String(_cocoaString: obj).count)

// Codable with an original minimal key-value encoder.
struct Point: Codable { var x: Int; var y: Int; var label: String }
final class KVEncoder: Encoder {
  var codingPath: [CodingKey] = []; var userInfo: [CodingUserInfoKey: Any] = [:]
  var out: [(String, String)] = []
  func container<K: CodingKey>(keyedBy: K.Type) -> KeyedEncodingContainer<K> { .init(KC<K>(enc: self)) }
  func unkeyedContainer() -> UnkeyedEncodingContainer { fatalError("unsupported") }
  func singleValueContainer() -> SingleValueEncodingContainer { fatalError("unsupported") }
  struct KC<K: CodingKey>: KeyedEncodingContainerProtocol {
    let enc: KVEncoder; var codingPath: [CodingKey] = []
    mutating func encodeNil(forKey k: K) throws { enc.out.append((k.stringValue, "nil")) }
    mutating func encode<T: Encodable>(_ v: T, forKey k: K) throws { enc.out.append((k.stringValue, "\(v)")) }
    mutating func nestedContainer<N: CodingKey>(keyedBy: N.Type, forKey: K) -> KeyedEncodingContainer<N> { fatalError("unsupported") }
    mutating func nestedUnkeyedContainer(forKey: K) -> UnkeyedEncodingContainer { fatalError("unsupported") }
    mutating func superEncoder() -> Encoder { enc }
    mutating func superEncoder(forKey: K) -> Encoder { enc }
  }
}
let e = KVEncoder(); try! Point(x: 1, y: -2, label: "p").encode(to: e)
print("codable:", e.out.map { "\($0.0)=\($0.1)" }.joined(separator: ","))
