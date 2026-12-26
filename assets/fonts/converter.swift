// WOFF2 para TTF com o CoreText do macOS, sem instalar nada: swift converter.swift entrada.woff2 saida.ttf
// O egui só lê TTF e OTF. As tabelas saem iguais; muda só a embalagem.
import CoreGraphics
import Foundation

let argumentos = CommandLine.arguments
let origem = try Data(contentsOf: URL(fileURLWithPath: argumentos[1]))
guard let fonte = CGFont(CGDataProvider(data: origem as CFData)!) else { fatalError("fonte ilegível") }

func bytes(_ valor: UInt32, _ quantos: Int) -> [UInt8] {
    (0..<quantos).reversed().map { UInt8(truncatingIfNeeded: valor >> (8 * UInt32($0))) }
}
func soma(_ dados: [UInt8]) -> UInt32 {
    stride(from: 0, to: dados.count, by: 4).reduce(0) { total, inicio in
        total &+ (0..<4).reduce(0) { $0 << 8 | UInt32(inicio + $1 < dados.count ? dados[inicio + $1] : 0) }
    }
}

let quantas = CFArrayGetCount(fonte.tableTags!)
let etiquetas = (0..<quantas)
    .map { UInt32(truncatingIfNeeded: Int(bitPattern: CFArrayGetValueAtIndex(fonte.tableTags!, $0))) }
    .sorted()
let potencia = UInt32(quantas).leadingZeroBitCount.distance(to: 31)
var cabecalho = bytes(0x0001_0000, 4) + bytes(UInt32(quantas), 2) + bytes(16 << UInt32(potencia), 2)
cabecalho += bytes(UInt32(potencia), 2) + bytes(UInt32(quantas * 16 - 16 << potencia), 2)
var corpo: [UInt8] = []
var inicioDaHead = 0
for etiqueta in etiquetas {
    var tabela = [UInt8](fonte.table(for: etiqueta)! as Data)
    if etiqueta == 0x6865_6164 {  // head: a soma do arquivo inteiro é refeita no fim
        inicioDaHead = 12 + quantas * 16 + corpo.count
        tabela.replaceSubrange(8..<12, with: [0, 0, 0, 0])
    }
    cabecalho += bytes(etiqueta, 4) + bytes(soma(tabela), 4)
    cabecalho += bytes(UInt32(12 + quantas * 16 + corpo.count), 4) + bytes(UInt32(tabela.count), 4)
    corpo += tabela + [UInt8](repeating: 0, count: (4 - tabela.count % 4) % 4)
}
var arquivo = cabecalho + corpo
arquivo.replaceSubrange(inicioDaHead + 8..<inicioDaHead + 12, with: bytes(0xB1B0_AFBA &- soma(arquivo), 4))
try Data(arquivo).write(to: URL(fileURLWithPath: argumentos[2]))
