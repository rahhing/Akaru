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

      draw(frame, of: whole ?? screen.size, in: context)
    }

    return Look(greys: greys)
  }

  private func draw(_ frame: CGRect, of whole: CGSize, in context: CGContext) {
    let picture = XCUIScreen.main.screenshot().image
    let width = CGFloat(context.width)
    let height = CGFloat(context.height)

    context.translateBy(x: 0, y: height)
    context.scaleBy(x: width / frame.width, y: -height / frame.height)
    context.translateBy(x: -frame.minX, y: -frame.minY)
    UIGraphicsPushContext(context)
    picture.draw(in: CGRect(origin: .zero, size: whole))
    UIGraphicsPopContext()
  }

  func rowsOfWords(in frame: CGRect) -> [CGFloat] {
    let scale: CGFloat = 2
    let width = Int(frame.width * scale)
    let height = Int(frame.height * scale)
    var colours = [UInt8](repeating: 0, count: width * height * 4)

    colours.withUnsafeMutableBytes { bytes in
      guard
        let context = CGContext(
          data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { return }

      draw(frame, of: screen.size, in: context)
    }

    let rows = (0..<height).filter { row in
      let light = (0..<width).filter { column in
        let start = (row * width + column) * 4
        let red = colours[start]
        let green = colours[start + 1]
        let blue = colours[start + 2]
        let darkest = min(red, green, blue)

        return darkest > 150 && max(red, green, blue) - darkest < 16
      }

      return light.count > 3
    }

    return rows.map { frame.minY + CGFloat($0) / scale }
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
