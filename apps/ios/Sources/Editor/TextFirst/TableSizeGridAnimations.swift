import QuartzCore

/// The Core Animation pieces the table picker's grid builds its motion from.
extension TableSizeGridView {
    static func spring(
        _ keyPath: String, from: Any, to: Any, delay: Double = 0, damping: CGFloat
    ) -> CASpringAnimation {
        let a = CASpringAnimation(keyPath: keyPath)
        a.fromValue = from
        a.toValue = to
        a.mass = 1
        a.stiffness = Feel.stiffness
        a.damping = damping
        a.duration = a.settlingDuration
        a.beginTime = CACurrentMediaTime() + delay
        a.fillMode = .backwards
        return a
    }

    static func basic(
        _ keyPath: String, from: Any, to: Any, duration: Double, delay: Double = 0
    ) -> CABasicAnimation {
        let a = CABasicAnimation(keyPath: keyPath)
        a.fromValue = from
        a.toValue = to
        a.duration = duration
        a.beginTime = CACurrentMediaTime() + delay
        a.fillMode = .backwards
        a.timingFunction = CAMediaTimingFunction(name: .easeOut)
        return a
    }

    static func fadeColors(from presentation: CALayer, delay: Double) -> CAAnimationGroup {
        let bg = CABasicAnimation(keyPath: "backgroundColor")
        bg.fromValue = presentation.backgroundColor
        let border = CABasicAnimation(keyPath: "borderColor")
        border.fromValue = presentation.borderColor
        let group = CAAnimationGroup()
        group.animations = [bg, border]
        group.duration = Feel.colorFade
        group.beginTime = CACurrentMediaTime() + delay
        group.fillMode = .backwards
        return group
    }
}
