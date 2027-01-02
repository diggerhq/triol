import Foundation
import AppIntents

enum Mode: String, AppEnum {
    case compact, expanded
    static var typeDisplayRepresentation: TypeDisplayRepresentation { .init(name: "Mode") }
    static var caseDisplayRepresentations: [Self: DisplayRepresentation] {
        [.compact: "Small", .expanded: "Large"]
    }
}

struct Read: AppIntent {
    static var title: LocalizedStringResource { "Read" }
    var text: IntentParameter<String> { .init(title: "Text", default: "letter") }
    static var parameterSummary: IntentParameterSummary<Read> {
        let key: KeyPath<Read, IntentParameter<String>> = \Read.text
        return .init("Read \(key) now", table: "Actions")
    }
    func perform() async throws -> some IntentResult { .result(value: text.wrappedValue) }
}

@main struct Client {
    static func main() {
        let input = String.IntentInputOptions(keyboardType: .asciiCapable, capitalizationType: .none,
            multiline: true, autocorrect: false, smartQuotes: false, smartDashes: false)
        let text = IntentParameter<String?>(title: "Text", inputOptions: input)
        precondition(text.wrappedValue == nil && text.projectedValue === text)
        guard case .text(let options?) = text.options else { fatalError() }
        precondition(options.multiline && !options.smartDashes && options.keyboardType == .asciiCapable)
        text.projectedValue.wrappedValue = "changed"
        precondition(text.wrappedValue == "changed")
        text.wrappedValue = nil
        precondition(text.wrappedValue == nil)
        let flag = IntentParameter<Bool?>(title: "Flag", default: false)
        precondition(flag.wrappedValue == false)
        let count = IntentParameter<Double>(title: "Count", default: 2.5, inclusiveRange: (1, 5))
        guard case .number(.stepper, let range?) = count.options else { fatalError() }
        precondition(range.lowerBound == 1 && range.upperBound == 5 && count.wrappedValue == 2.5)
        let mode = IntentParameter<Mode>(title: "Layout", default: .compact, supportedValues: Mode.allCases)
        precondition(mode.wrappedValue == .compact)
        let summary = Read.parameterSummary
        let parts = summary.string.parts
        guard summary.table == "Actions", parts.count == 3, case .literal("Read ") = parts[0],
              case .parameter(let path) = parts[1], case .literal(" now") = parts[2],
              let parameter = Read()[keyPath: path] as? IntentParameter<String> else { fatalError() }
        precondition(parameter.wrappedValue == "letter")
        print("Parameter defaults, projection, options and key paths passed")
    }
}
