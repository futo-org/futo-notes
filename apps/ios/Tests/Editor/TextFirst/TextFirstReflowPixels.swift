#if DEBUG
    import Foundation
    import UIKit

    @testable import FutoNotesNative

    /// Pixel measures for the block drag preview's tests: the box of an image's ink and how many
    /// pixels of two images differ.
    enum TextFirstReflowPixels {
        /// The box of an image's ink (dark pixels) in `rows` (points from the top), in pixels:
        /// top, bottom, left, right.
        static func ink(_ image: CGImage, rows: Range<CGFloat>, scale: CGFloat? = nil) -> [Int] {
            let p = bytes(image)
            let scale = scale ?? CGFloat(image.width) / UIScreen.main.bounds.width
            var box = [Int.max, -1, Int.max, -1]
            for r in max(
                0, Int(rows.lowerBound * scale))..<min(image.height, Int(rows.upperBound * scale))
            {
                for c in 0..<image.width where p[(r * image.width + c) * 4] < 100 {
                    box = [min(box[0], r), max(box[1], r), min(box[2], c), max(box[3], c)]
                }
            }
            return box
        }

        /// How many pixels of two same-sized images differ by more than `threshold` in a channel,
        /// in all rows or `rows` (points from the top).
        static func differing(
            _ a: CGImage, _ b: CGImage, rows: Range<CGFloat>? = nil, threshold: Int = 24
        ) -> Int {
            let (pa, pb) = (bytes(a), bytes(b))
            guard pa.count == pb.count else { return Int.max }
            let scale = CGFloat(a.width) / UIScreen.main.bounds.width
            let row = a.width * 4
            let from = rows.map { max(0, Int($0.lowerBound * scale)) * row } ?? 0
            let to = rows.map { min(a.height, Int($0.upperBound * scale)) * row } ?? pa.count
            var count = 0
            for i in stride(from: from, to: max(from, to), by: 4) {
                for c in 0..<3 where abs(Int(pa[i + c]) - Int(pb[i + c])) > threshold {
                    count += 1
                    break
                }
            }
            return count
        }

        fileprivate static func bytes(_ image: CGImage) -> [UInt8] {
            var out = [UInt8](repeating: 0, count: image.width * image.height * 4)
            out.withUnsafeMutableBytes { raw in
                let context = CGContext(
                    data: raw.baseAddress, width: image.width, height: image.height,
                    bitsPerComponent: 8, bytesPerRow: image.width * 4,
                    space: CGColorSpace(name: CGColorSpace.sRGB)!,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
                context?.draw(
                    image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            }
            return out
        }
    }
#endif
