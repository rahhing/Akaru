import XCTest

struct Look {
  static let width = 64
  static let height = 36

  let greys: [UInt8]

  func difference(from other: Look) -> Double {
    let sum = zip(greys, other.greys).reduce(0) { $0 + abs(Int($1.0) - Int($1.1)) }

    return Double(sum) / Double(greys.count)
  }

  func changedPlaces(from other: Look) -> Int {
    zip(greys, other.greys).filter { abs(Int($0) - Int($1)) > 16 }.count
  }

  var isEmpty: Bool {
    guard let darkest = greys.min(), let brightest = greys.max() else { return true }

    return brightest - darkest < 8
  }

  var isDark: Bool {
    greys.filter { $0 > 24 }.count < greys.count / 4
  }
}

extension FingerTest {
  func look(at frame: CGRect, of whole: CGSize? = nil) -> Look {
    let picture = XCUIScreen.main.screenshot().image
    let whole = whole ?? screen.size
    let width = Look.width
    let height = Look.height
    var greys = [UInt8](repeating: 0, count: width * height)

    greys.withUnsafeMutableBytes { bytes in
      guard
        let context = CGContext(
          data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
          bitmapInfo: CGImageAlphaInfo.none.rawValue)
      else { return }

      context.translateBy(x: 0, y: CGFloat(height))
      context.scaleBy(x: CGFloat(width) / frame.width, y: -CGFloat(height) / frame.height)
      context.translateBy(x: -frame.minX, y: -frame.minY)
      UIGraphicsPushContext(context)
      picture.draw(in: CGRect(origin: .zero, size: whole))
      UIGraphicsPopContext()
    }

    return Look(greys: greys)
  }

  func moves(
    in frame: CGRect, of whole: CGSize? = nil, after seconds: TimeInterval = 1
  ) -> Bool {
    let before = look(at: frame, of: whole)

    rest(seconds)

    let after = look(at: frame, of: whole)

    return !before.isEmpty && !after.isEmpty && after.changedPlaces(from: before) > 2
  }
}
