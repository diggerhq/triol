// SPDX-License-Identifier: Apache-2.0
// Reference-only reproducer. No Tirol imports or changes to the encoder.
import Foundation
import CoreFoundation

let values: [NSObject] = [NSNumber(value: false), NSNumber(value: 0), "$null" as NSString]
let data = try NSKeyedArchiver.archivedData(withRootObject: values, requiringSecureCoding: true)
let objects = try NSKeyedUnarchiver.unarchivedObject(
    ofClasses: [NSArray.self, NSNumber.self, NSString.self], from: data) as? [NSObject]
print("Reference secure archive [false, 0, \"$null\"] returned", objects as Any)
let types = objects?.compactMap { ($0 as? NSNumber).map { CFGetTypeID($0) == CFBooleanGetTypeID() } }
if objects?.count != 3 || types != [true, false] {
    print("UNSUPPORTED reference archive lost type or value. Boolean flags", types as Any)
}
