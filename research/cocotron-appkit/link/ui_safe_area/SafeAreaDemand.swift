// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct SafeAreaDemand<Value> {
    public let layout: _SafeAreaRegionsIgnoringLayout
    public let writing: _EnvironmentKeyWritingModifier<Value>
    public var erased: any ViewModifier { writing }
    public static func regions(_ all: Bool) -> SafeAreaRegions { all ? .all : .container }
}
