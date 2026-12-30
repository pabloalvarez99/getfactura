import AppKit
import PDFKit
import SwiftUI

/// Un PDF con todas sus hojas. Lo dibuja la app, y no `PDFView`, que en las fotos salía en blanco: lo que
/// se ve es lo mismo que mira el recorrido. Se agranda pellizcando.
struct VisorDePdf: NSViewRepresentable {
    let pdf: PDFDocument
    /// «PDF de la Factura N° 1», para quien escucha la pantalla.
    let nombre: String

    func makeNSView(context: Context) -> Visor { Visor(HojasDelPdf(pdf, nombre: nombre)) }
    func updateNSView(_ visor: Visor, context: Context) {}

    final class Visor: NSScrollView {
        private let hojas: HojasDelPdf

        init(_ hojas: HojasDelPdf) {
            self.hojas = hojas
            super.init(frame: .zero)
            documentView = hojas
            backgroundColor = .underPageBackgroundColor
            hasVerticalScroller = true
            hasHorizontalScroller = true
            autohidesScrollers = true
            allowsMagnification = true
            minMagnification = 1
            maxMagnification = 5
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("no se usa") }

        override func layout() {
            super.layout()
            // El lugar de la barra se deja siempre: si no, al salir taparía el borde de la hoja.
            hojas.ajustar(ancho: bounds.width - NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy))
        }
    }
}

/// Las hojas, una bajo la otra. Se dibujan como letras y líneas, no como una foto: agrandadas siguen
/// nítidas.
final class HojasDelPdf: NSView {
    private static let hueco: CGFloat = 12
    private let paginas: [PDFPage]

    init(_ pdf: PDFDocument, nombre: String) {
        paginas = (0..<pdf.pageCount).compactMap { pdf.page(at: $0) }
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel(nombre)
        setAccessibilityValue(pdf.string)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("no se usa") }

    override var isFlipped: Bool { true }
    /// Con las flechas también se baja.
    override var acceptsFirstResponder: Bool { true }

    func ajustar(ancho: CGFloat) {
        guard ancho > 2 * Self.hueco, ancho != frame.width else { return }
        setFrameSize(NSSize(width: ancho, height: frame.height))
        setFrameSize(NSSize(width: ancho, height: (marcos.last?.maxY ?? 0) + Self.hueco))
        needsDisplay = true
    }

    /// Dónde va cada hoja, a todo el ancho.
    var marcos: [NSRect] {
        var y = Self.hueco
        let ancho = bounds.width - 2 * Self.hueco
        return paginas.map { pagina in
            let papel = pagina.bounds(for: .mediaBox)
            let marco = NSRect(x: Self.hueco, y: y, width: ancho, height: ancho * papel.height / papel.width)
            y = marco.maxY + Self.hueco
            return marco
        }
    }

    override func draw(_ sucio: NSRect) {
        guard let lienzo = NSGraphicsContext.current?.cgContext else { return }
        for (pagina, marco) in zip(paginas, marcos) where marco.intersects(sucio) {
            lienzo.saveGState()
            lienzo.setFillColor(.white)
            lienzo.fill(marco)
            lienzo.clip(to: marco)
            // El PDF parte de abajo hacia arriba.
            lienzo.translateBy(x: marco.minX, y: marco.maxY)
            let escala = marco.width / pagina.bounds(for: .mediaBox).width
            lienzo.scaleBy(x: escala, y: -escala)
            pagina.draw(with: .mediaBox, to: lienzo)
            lienzo.restoreGState()
        }
    }
}
