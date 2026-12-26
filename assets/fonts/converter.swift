// WOFF2 para TTF com o CoreText do macOS, sem instalar nada: swift converter.swift entrada.woff2 saida.ttf
// O egui só lê TTF e OTF. As tabelas saem iguais; muda só a embalagem.
import CoreGraphics
import Foundation

let arguments = CommandLine.arguments
let source = try Data(contentsOf: URL(fileURLWithPath: arguments[1]))
guard let font = CGFont(CGDataProvider(data: source as CFData)!) else { fatalError("fonte ilegível") }

func bytes(_ value: UInt32, _ count: Int) -> [UInt8] {
    (0..<count).reversed().map { UInt8(truncatingIfNeeded: value >> (8 * UInt32($0))) }
}
func checksum(_ data: [UInt8]) -> UInt32 {
    stride(from: 0, to: data.count, by: 4).reduce(0) { total, start in
        total &+ (0..<4).reduce(0) { $0 << 8 | UInt32(start + $1 < data.count ? data[start + $1] : 0) }
    }
}

let tableCount = CFArrayGetCount(font.tableTags!)
let tags = (0..<tableCount)
    .map { UInt32(truncatingIfNeeded: Int(bitPattern: CFArrayGetValueAtIndex(font.tableTags!, $0))) }
    .sorted()
let power = UInt32(tableCount).leadingZeroBitCount.distance(to: 31)
var header = bytes(0x0001_0000, 4) + bytes(UInt32(tableCount), 2) + bytes(16 << UInt32(power), 2)
header += bytes(UInt32(power), 2) + bytes(UInt32(tableCount * 16 - 16 << power), 2)
var body: [UInt8] = []
var headStart = 0
for tag in tags {
    var table = [UInt8](font.table(for: tag)! as Data)
    if tag == 0x6865_6164 {  // head: a soma do arquivo inteiro é refeita no fim
        headStart = 12 + tableCount * 16 + body.count
        table.replaceSubrange(8..<12, with: [0, 0, 0, 0])
    }
    header += bytes(tag, 4) + bytes(checksum(table), 4)
    header += bytes(UInt32(12 + tableCount * 16 + body.count), 4) + bytes(UInt32(table.count), 4)
    body += table + [UInt8](repeating: 0, count: (4 - table.count % 4) % 4)
}
var file = header + body
file.replaceSubrange(headStart + 8..<headStart + 12, with: bytes(0xB1B0_AFBA &- checksum(file), 4))
try Data(file).write(to: URL(fileURLWithPath: arguments[2]))
