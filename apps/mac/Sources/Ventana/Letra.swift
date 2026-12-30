import AppKit
import Observation
import SwiftUI

/// El tamaño de la letra. macOS no le pasa a otras apps el «Tamaño del texto» de Ajustes, así que
/// se elige aquí con ⌘+ y ⌘−, y la ventana lo recuerda.
@MainActor
@Observable
final class Letra {
    static let escalas: [CGFloat] = [1, 1.15, 1.3, 1.5, 1.75, 2]
    private static let nombre = "letra"

    private(set) var paso: Int
    /// `nil` en las pruebas y los ensayos: no leen ni escriben lo que eligió la persona.
    @ObservationIgnored private let memoria: UserDefaults?

    init(paso: Int = 0, memoria: UserDefaults? = nil) {
        self.memoria = memoria
        let elegido = memoria?.integer(forKey: Self.nombre) ?? paso
        self.paso = min(max(elegido, 0), Self.escalas.count - 1)
    }

    var escala: CGFloat { Self.escalas[paso] }
    /// El de la orilla de una ventana de Mac, agrandado.
    var margen: CGFloat { 20 * escala }

    func agrandar() { poner(paso + 1) }
    func achicar() { poner(paso - 1) }
    func normal() { poner(0) }

    /// La letra del sistema para ese uso, agrandada.
    func fuente(_ estilo: NSFont.TextStyle, _ peso: Font.Weight = .regular) -> Font {
        .system(size: tamano(estilo), weight: peso)
    }

    private func tamano(_ estilo: NSFont.TextStyle) -> CGFloat {
        NSFont.preferredFont(forTextStyle: estilo).pointSize * escala
    }

    var letraDeCampo: NSFont { .systemFont(ofSize: tamano(.body)) }

    /// Lo que ocupa una línea en un campo. Se calcula de la letra y no se le pregunta a SwiftUI: a
    /// ratos contesta el alto de otra letra que se usó antes.
    var altoDeCampo: CGFloat {
        let celda = NSTextFieldCell(textCell: "X")
        celda.font = letraDeCampo
        return ceil(celda.cellSize.height)
    }

    private func poner(_ nuevo: Int) {
        guard Self.escalas.indices.contains(nuevo) else { return }
        paso = nuevo
        memoria?.set(nuevo, forKey: Self.nombre)
    }
}
