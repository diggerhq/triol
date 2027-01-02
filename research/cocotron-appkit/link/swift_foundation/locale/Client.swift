// SPDX-License-Identifier: Apache-2.0
import LocaleTest
import class Foundation.NSLocale

for identifier in ["en_US", "fr_FR", "zh_Hant_TW", "de_DE@currency=EUR"] {
    let value = LocaleTest.Locale(identifier: identifier)
    let first = value._bridgeToObjectiveC()
    let second = value._bridgeToObjectiveC()
    precondition(value.identifier == identifier)
    precondition((first.object(forKey: .identifier) as? String) == identifier && (second.object(forKey: .identifier) as? String) == identifier)
}
print("PASS four explicit NSLocale identifiers")
