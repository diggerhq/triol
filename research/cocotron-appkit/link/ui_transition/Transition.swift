// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

// A single retained reference, including for a compound transition.
@frozen public struct AnyTransition {
    enum Step {
        case opacity
        case move(Edge)
        case scale(Double, Double, Double)
    }

    @usableFromInline final class Storage {
        let steps: [Step]
        init(_ steps: [Step]) { self.steps = steps }
    }

    private let storage: Storage
    private init(_ steps: [Step]) { storage = Storage(steps) }

    public static var opacity: Self { Self([.opacity]) }
    public static func move(edge: Edge) -> Self { Self([.move(edge)]) }
    public static func scale(scale: CGFloat, anchor: UnitPoint = .center) -> Self {
        Self([.scale(scale.native, anchor.x.native, anchor.y.native)])
    }
    public func combined(with other: Self) -> Self {
        Self(storage.steps + other.storage.steps)
    }

    // Transform in declaration order, in the original layer's coordinates.
    // Interpolate each step before composition. Fading applies to the group.
    struct Transform {
        var scale = 1.0, dx = 0.0, dy = 0.0, alpha = 1.0
    }

    func transform(_ fraction: Double, _ width: Double, _ height: Double) -> Transform? {
        guard fraction.isFinite else { return nil }
        let visible = max(0, min(1, fraction))
        let active = 1 - visible
        var t = Transform()
        for step in storage.steps {
            switch step {
            case .opacity: t.alpha *= visible
            case .move(let edge):
                switch edge {
                case .leading: t.dx -= active * width
                case .trailing: t.dx += active * width
                case .top: t.dy -= active * height
                case .bottom: t.dy += active * height
                }
            case let .scale(factor, x, y):
                let k = active * factor + visible
                t.dx = k * t.dx + (1 - k) * x * width
                t.dy = k * t.dy + (1 - k) * y * height
                t.scale *= k
            }
        }
        guard t.scale.isFinite, t.dx.isFinite, t.dy.isFinite else { return nil }
        return t
    }
}

@usableFromInline struct TransitionTraitKey: _ViewTraitKey {
    @usableFromInline static var defaultValue: AnyTransition { .opacity }
}

extension View {
    @_alwaysEmitIntoClient public func transition(_ transition: AnyTransition) -> some View {
        _trait(TransitionTraitKey.self, transition)
    }
}

// A host supplies visibility, increasing on insertion and decreasing on removal.
private enum Visibility: EnvironmentKey {
    static var defaultValue: Double { 1 }
}

extension EnvironmentValues {
    @_spi(Tirol) public var transitionVisibility: Double {
        get { self[Visibility.self] }
        set { self[Visibility.self] = newValue }
    }
}

extension _TraitWritingModifier {
    private func rule(_ inputs: _ViewInputs) -> Geometry {
        guard Trait.self == TransitionTraitKey.self, let transition = value as? AnyTransition
        else { return geometry() }
        let fraction = inputs.environment.transitionVisibility
        return fraction == 1 ? .trait : .effect(.transition(transition, fraction))
    }

    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        .init(.layout(modifier.value.rule(inputs), [body(inputs).node]))
    }

    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let effect = modifier.value.rule(inputs.view)
        return .init(body(inputs).items.map { .init(.layout(effect, [$0.node])) })
    }
}
