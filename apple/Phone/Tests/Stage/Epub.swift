import Foundation

struct Epub {
  let title: String
  let lines: [String]

  private var files: [(String, String)] {
    let paragraphs = lines.map { "<p>\($0)</p>" }.joined()

    return [
      ("mimetype", "application/epub+zip"),
      (
        "META-INF/container.xml",
        """
        <container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">\
        <rootfiles><rootfile full-path="package.opf" \
        media-type="application/oebps-package+xml"/></rootfiles></container>
        """
      ),
      (
        "package.opf",
        """
        <package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">\
        <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">\
        <dc:identifier id="id">urn:akaru:made-up</dc:identifier><dc:title>\(title)</dc:title>\
        <dc:language>en</dc:language></metadata><manifest><item id="chapter" \
        href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine>\
        <itemref idref="chapter"/></spine></package>
        """
      ),
      (
        "chapter.xhtml",
        """
        <html xmlns="http://www.w3.org/1999/xhtml"><head><title>\(title)</title></head><body>\
        <h2>The crossing</h2>\(paragraphs)</body></html>
        """
      ),
    ]
  }

  func write(to file: URL) throws {
    var archive = Data()
    var list = Data()

    for (name, text) in files {
      let place = UInt32(archive.count)
      let content = Data(text.utf8)
      var head = Data()

      head.add(UInt16(20), UInt16(0), UInt16(0), UInt16(0), UInt16(33))
      head.add(content.checksum, UInt32(content.count), UInt32(content.count))
      head.add(UInt16(name.utf8.count), UInt16(0))

      archive.add(UInt32(0x0403_4b50))
      archive.append(head)
      archive.append(Data(name.utf8))
      archive.append(content)

      list.add(UInt32(0x0201_4b50))
      list.add(UInt16(20))
      list.append(head)
      list.add(UInt16(0), UInt16(0), UInt16(0))
      list.add(UInt32(0), place)
      list.append(Data(name.utf8))
    }

    let count = UInt16(files.count)
    let start = UInt32(archive.count)

    archive.append(list)
    archive.add(UInt32(0x0605_4b50))
    archive.add(UInt16(0), UInt16(0), count, count)
    archive.add(UInt32(list.count), start)
    archive.add(UInt16(0))
    try archive.write(to: file)
  }
}

extension Data {
  fileprivate mutating func add<Number: FixedWidthInteger>(_ numbers: Number...) {
    for number in numbers {
      Swift.withUnsafeBytes(of: number.littleEndian) { append(contentsOf: $0) }
    }
  }

  fileprivate var checksum: UInt32 {
    ~reduce(UInt32.max) { sum, byte in
      (0..<8).reduce(sum ^ UInt32(byte)) { rest, _ in
        rest >> 1 ^ (rest & 1 == 1 ? 0xedb8_8320 : 0)
      }
    }
  }
}
