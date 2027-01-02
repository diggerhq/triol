import Foundation
import AppIntents

enum Mode: String, AppEnum {
    case compact, expanded

    static let persistentIdentifier = "test.mode"
    static var typeDisplayRepresentation: TypeDisplayRepresentation { .init(name: "Mode") }
    static var caseDisplayRepresentations: [Self: DisplayRepresentation] {
        [.compact: "Small", .expanded: .init(title: "Large")]
    }
}

struct Panel {
    @EntityProperty(title: "Caption") var caption: String
    @EntityProperty(title: "Count") var count: Int?
    @EntityProperty(title: "Mode") var mode: Mode
}

@inline(never)
func title<T: AppEnum>(_ value: T) -> String {
    precondition(T(rawValue: value.rawValue) == value)
    _ = T.defaultResolverSpecification
    return value.localizedStringResource.key
}

@main struct Client {
    static func main() {
        let panel = Panel()
        let other = Panel()
        panel.caption = String(repeating: "caption", count: 30)
        panel.count = nil
        precondition(panel.count == nil)
        panel.count = 41
        panel.mode = .compact
        other.caption = "Other"
        other.mode = .expanded
        precondition(panel.caption.count == 210 && other.caption == "Other")
        precondition(title(panel.mode) == "Small" && title(other.mode) == "Large")
        precondition(panel.count == 41 && Mode.allCases.count == 2)
        panel.count = nil
        panel.caption = "New"
        precondition(panel.count == nil && panel.caption == "New")
        print("PASS entity property assignment, independent storage, enum witnesses and titles")
    }
}
