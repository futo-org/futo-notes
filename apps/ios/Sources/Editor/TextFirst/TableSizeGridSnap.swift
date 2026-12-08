import UIKit

/// Where a dragged dot points: the size it selects and where it is drawn.
extension TableSizeGridView {
    /// The size whose corner is nearest the dot, holding `current` until the dot is clearly
    /// past halfway to a neighbour. Past the first and last corners the dot pulls on a
    /// rubber band rather than moving freely; the returned point is where it is drawn.
    func snap(dot point: CGPoint, current: Size) -> (size: Size, dot: CGPoint) {
        let first = corner(of: Size(rows: 1, columns: 1))
        let last = corner(
            of: Size(rows: TableSizePickerView.maxRows, columns: TableSizePickerView.maxColumns))
        let dot = CGPoint(
            x: Self.rubberBand(point.x, min: first.x, max: last.x, span: pitch.width),
            y: Self.rubberBand(point.y, min: first.y, max: last.y, span: pitch.height))
        func index(_ value: CGFloat, first: CGFloat, pitch: CGFloat, current: Int, max: Int) -> Int
        {
            let f = (value - first) / pitch + 1
            let n = abs(f - CGFloat(current)) > 0.5 + Feel.hysteresis ? Int(f.rounded()) : current
            return Swift.min(max, Swift.max(1, n))
        }
        let size = Size(
            rows: index(
                dot.y, first: first.y, pitch: pitch.height, current: current.rows,
                max: TableSizePickerView.maxRows),
            columns: index(
                dot.x, first: first.x, pitch: pitch.width, current: current.columns,
                max: TableSizePickerView.maxColumns))
        return (size, dot)
    }

    fileprivate static func rubberBand(_ x: CGFloat, min: CGFloat, max: CGFloat, span: CGFloat)
        -> CGFloat
    {
        func pull(_ d: CGFloat) -> CGFloat { (1 - 1 / (d * 0.55 / span + 1)) * span }
        if x < min { return min - pull(min - x) }
        if x > max { return max + pull(x - max) }
        return x
    }
}
