// Compile-only declarations for the external Foundation module.
// No implementation or link input is produced from this interface.
public struct LocalizedStringResource {}
public protocol CustomLocalizedStringResourceConvertible {
    var localizedStringResource: LocalizedStringResource { get }
}
