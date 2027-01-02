// SPDX-License-Identifier: Apache-2.0
import Base
import Swift
precedencegroup AssignmentPrecedence { assignment: true }
extension Edge {
    public enum Corner {
        public struct Style {
            private let radius: Optional<Builtin.Int64>
            private let depth: Builtin.Int64

            @_silgen_name("$s7SwiftUI4EdgeOAAE6CornerO5StyleV14integerLiteralAGSi_tcfC")
            public init(integerLiteral value: Builtin.Int64) {
                radius = .some(value)
                depth = Builtin.zeroInitializer()
            }

            private init(minimum: Optional<Style>) {
                let zero: Builtin.Int64 = Builtin.zeroInitializer()
                let one: Builtin.Int64 = Builtin.zext_Int1_Int64(Builtin.cmp_eq_Int64(zero, zero))
                switch minimum {
                case .some(let style):
                    radius = style.radius
                    depth = Builtin.add_Int64(style.depth, one)
                case .none:
                    radius = .none
                    depth = one
                }
            }

            public static func concentric(minimum: Optional<Style>) -> Style {
                return Style(minimum: minimum)
            }
        }
    }
}
