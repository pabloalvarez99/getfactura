import AppKit
import Comun

/// Un trozo que nunca se parte entre dos hojas.
struct Bloque {
    var izquierda: NSAttributedString
    var derecha: NSAttributedString?
    /// Cuánto del ancho es de la izquierda, si hay derecha.
    var parte: CGFloat = 0.62
    var antes: CGFloat = 0
    var raya = false
    /// Un título no queda solo al final de una hoja.
    var conElSiguiente = false

    var texto: String { izquierda.string + (derecha.map { "\n" + $0.string } ?? "") }
}

/// En el mismo orden y con los mismos textos que la vista previa de la web.
extension Documento {
    var bloques: [Bloque] {
        var todos: [Bloque] = []
        let fecha = borrador.contenido.fecha.map(Fecha.mostrar) ?? "sin fecha"
        todos.append(Bloque(izquierda: letra("Estado: \(borrador.estado.nombre) · Fecha: \(fecha)")))

        todos.append(
            Bloque(
                izquierda: titulo("De"), derecha: titulo("Para"), parte: 0.5, antes: 14,
                conElSiguiente: true))
        let de = datos(empresa.ficha)
        let para = cliente.map(datos) ?? [letra("Sin cliente")]
        for i in 0..<max(de.count, para.count) {
            todos.append(
                Bloque(
                    izquierda: i < de.count ? de[i] : letra(""),
                    derecha: i < para.count ? para[i] : letra(""), parte: 0.5, antes: 4))
        }

        todos.append(Bloque(izquierda: titulo("Detalle"), antes: 14, conElSiguiente: true))
        let items = borrador.contenido.items
        if items.isEmpty {
            todos.append(Bloque(izquierda: letra("Sin ítems")))
        } else {
            todos.append(
                Bloque(
                    izquierda: letra("Descripción", .bold),
                    derecha: letra("Importe sin IVA", .bold, alFinal: true), antes: 4, raya: true,
                    conElSiguiente: true))
        }
        for (item, linea) in zip(items, borrador.totales.lineas) { todos.append(fila(item, linea)) }

        if let rebaja = borrador.contenido.descuentoGlobal {
            todos.append(
                Bloque(izquierda: letra("Descuento global: \(Numero.mostrar(rebaja)) %"), antes: 8))
        }
        todos += totales

        let notas = borrador.contenido.notas
        if !notas.isEmpty {
            todos.append(Bloque(izquierda: titulo("Notas"), antes: 14, conElSiguiente: true))
            for linea in notas.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline) {
                todos.append(Bloque(izquierda: letra(linea.isEmpty ? " " : String(linea))))
            }
        }
        return todos
    }

    private func fila(_ item: Item, _ linea: Totales.Linea) -> Bloque {
        var partes = ["\(Numero.mostrar(item.cantidad)) × \(dinero(item.precioUnitario))"]
        if let descuento = item.descuento {
            let cuanto =
                descuento.tipo == "porcentaje" ? " \(Numero.mostrar(descuento.valor)) %" : ""
            partes.append("descuento\(cuanto) −\(dinero(linea.descuento))")
        }
        let impuesto = empresa.impuestos.first { $0.codigo == item.impuesto }
        partes.append(impuesto?.nombre ?? item.impuesto)
        let izquierda = NSMutableAttributedString(attributedString: letra(enUnaLinea(item.descripcion)))
        izquierda.append(letra("\n" + partes.joined(separator: " · "), tamano: 9.5, suave: true))
        return Bloque(
            izquierda: izquierda, derecha: letra(dinero(linea.importe), alFinal: true), antes: 5,
            raya: true)
    }

    private var totales: [Bloque] {
        let totales = borrador.totales
        // Solo las filas que dicen algo.
        var filas: [(String, String)] = []
        if !Numero.esCero(totales.descuentoGlobal) {
            filas.append(("Subtotal", dinero(totales.subtotal)))
            filas.append(("Descuento global", "−" + dinero(totales.descuentoGlobal)))
        }
        filas.append(("Neto", dinero(totales.neto)))
        if !Numero.esCero(totales.exento) { filas.append(("Exento", dinero(totales.exento))) }
        for impuesto in empresa.impuestos where impuesto.tasa != nil {
            if let suyo = totales.impuestos.first(where: { $0.codigo == impuesto.codigo }) {
                filas.append((impuesto.nombre, dinero(suyo.monto)))
            }
        }
        var bloques = filas.enumerated().map { lugar, fila in
            Bloque(
                izquierda: letra(fila.0, alFinal: true), derecha: letra(fila.1, alFinal: true),
                antes: lugar == 0 ? 12 : 3, conElSiguiente: true)
        }
        bloques.append(
            Bloque(
                izquierda: letra("Total", .bold, tamano: 14, alFinal: true),
                derecha: letra(dinero(totales.total), .bold, tamano: 14, alFinal: true), antes: 5))
        return bloques
    }

    private func dinero(_ valor: String) -> String {
        Numero.dinero(valor, moneda: borrador.totales.moneda)
    }

    /// Lo vacío no se nombra.
    private func datos(_ ficha: Ficha) -> [NSAttributedString] {
        let campos = [
            ("RUT", Rut.mostrar(ficha.identificador)), ("Razón social", ficha.nombre),
            ("Giro", ficha.actividad), ("Dirección", ficha.direccion), ("Comuna", ficha.localidad),
            ("Correo", ficha.correo), ("Teléfono", ficha.telefono),
        ]
        return campos.filter { !$0.1.isEmpty }.map { etiqueta, valor in
            let dato = NSMutableAttributedString(
                attributedString: letra(etiqueta + "\n", tamano: 9.5, suave: true))
            dato.append(letra(enUnaLinea(valor)))
            return dato
        }
    }
}

/// Solo las notas llevan saltos. En otro dato podría venir uno raro (U+2028), y muchos no cabrían.
private func enUnaLinea(_ texto: String) -> String {
    String(texto.map { $0.isNewline ? " " : $0 })
}

private func titulo(_ texto: String) -> NSAttributedString { letra(texto, .bold, tamano: 13) }

/// Siempre tinta sobre papel, también con la ventana oscura.
private func letra(
    _ texto: String, _ peso: NSFont.Weight = .regular, tamano: CGFloat = 10.5, suave: Bool = false,
    alFinal: Bool = false, color: NSColor = .black
) -> NSAttributedString {
    let parrafo = NSMutableParagraphStyle()
    parrafo.alignment = alFinal ? .right : .left
    return NSAttributedString(
        string: texto,
        attributes: [
            .font: NSFont.systemFont(ofSize: tamano, weight: peso),
            .foregroundColor: suave ? NSColor(white: 0.3, alpha: 1) : color,
            .paragraphStyle: parrafo,
        ])
}

/// El borrador en hojas. Es la misma vista en la pantalla, en el papel y en el PDF.
final class Hojas: NSView {
    struct Puesto {
        var bloque: Bloque
        var y: CGFloat
        var alto: CGFloat
    }

    /// 15 milímetros, como la web.
    static let margen: CGFloat = 42.5
    private static let hueco: CGFloat = 16
    private static let separacion: CGFloat = 16
    /// Oscuro, para que se note sin color. Rojo recordaría al recuadro de la factura electrónica.
    private static let gris = NSColor(white: 0.2, alpha: 1)

    let documento: Documento
    private(set) var hojas: [[Puesto]] = []
    private let bloques: [Bloque]
    private let enPantalla: Bool
    /// Donde se escribe: el papel sin sus márgenes.
    private var util = NSSize.zero
    /// En un papel muy chico todo se achica parejo: nada se corta.
    private var escala: CGFloat = 1

    /// `papel` completo. En la pantalla se ven sus márgenes; al imprimir los pone el sistema.
    init(_ documento: Documento, papel: NSSize, enPantalla: Bool) {
        self.documento = documento
        self.enPantalla = enPantalla
        bloques = documento.bloques
        super.init(frame: .zero)
        let margenes = 2 * Self.margen
        acomodar(NSSize(width: papel.width - margenes, height: papel.height - margenes))
        setFrameSize(tamano)
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel("Vista previa")
        setAccessibilityValue(texto)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("no se usa") }

    override var isFlipped: Bool { true }

    /// Lo que se lee, para quien escucha la pantalla.
    var texto: String {
        ([Documento.aviso, Documento.marca] + bloques.map(\.texto)).joined(separator: "\n")
    }

    var tamano: NSSize {
        guard let ultima = hojas.indices.last else { return .zero }
        let marco = self.marco(ultima)
        return NSSize(width: marco.maxX, height: marco.maxY)
    }

    // MARK: repartir en hojas

    private var ancho: CGFloat { util.width / escala }
    private var alto: CGFloat { util.height / escala }
    private let altoDeMarca: CGFloat = 58
    private let altoDelPie: CGFloat = 20
    /// Desde dónde y hasta dónde va lo escrito, sin la marca ni el número de hoja.
    var desde: CGFloat { altoDeMarca + 12 }
    var hasta: CGFloat { alto - altoDelPie }

    private func acomodar(_ nuevo: NSSize) {
        util = NSSize(
            width: max(nuevo.width.rounded(.down), 50), height: max(nuevo.height.rounded(.down), 50))
        escala = min(1, util.width / 500, util.height / 400)
        hojas = [[]]
        var y = desde
        var grupo: [Bloque] = []
        for bloque in bloques {
            grupo.append(bloque)
            if bloque.conElSiguiente { continue }
            let altos = grupo.map(medir)
            let todo = zip(grupo, altos).reduce(CGFloat(0)) { $0 + $1.0.antes + $1.1 }
            if y + todo > hasta, y > desde { (hojas, y) = (hojas + [[]], desde) }
            for (bloque, alto) in zip(grupo, altos) {
                // Un grupo más alto que una hoja se reparte, pero cada bloque sigue entero.
                if y + bloque.antes + alto > hasta, y > desde { (hojas, y) = (hojas + [[]], desde) }
                y += bloque.antes
                hojas[hojas.count - 1].append(Puesto(bloque: bloque, y: y, alto: alto))
                y += alto
            }
            grupo = []
        }
    }

    private func anchos(_ bloque: Bloque) -> (izquierda: CGFloat, derecha: CGFloat) {
        guard bloque.derecha != nil else { return (ancho, 0) }
        let izquierda = (ancho - Self.separacion) * bloque.parte
        return (izquierda, ancho - Self.separacion - izquierda)
    }

    private func medir(_ bloque: Bloque) -> CGFloat {
        let anchos = self.anchos(bloque)
        let izquierda = Self.alto(bloque.izquierda, anchos.izquierda)
        let derecha = bloque.derecha.map { Self.alto($0, anchos.derecha) } ?? 0
        return max(izquierda, derecha) + (bloque.raya ? 5 : 0)
    }

    private static let comoSeEscribe: NSString.DrawingOptions = [.usesLineFragmentOrigin, .usesFontLeading]

    private static func alto(_ texto: NSAttributedString, _ ancho: CGFloat) -> CGFloat {
        let cabe = NSSize(width: ancho, height: .greatestFiniteMagnitude)
        return texto.boundingRect(with: cabe, options: comoSeEscribe).height.rounded(.up)
    }

    // MARK: dibujar

    private func marco(_ hoja: Int) -> NSRect {
        let margen = enPantalla ? Self.margen : 0
        let tamano = NSSize(width: util.width + 2 * margen, height: util.height + 2 * margen)
        let paso = tamano.height + (enPantalla ? Self.hueco : 0)
        return NSRect(origin: NSPoint(x: 0, y: CGFloat(hoja) * paso), size: tamano)
    }

    override func draw(_ sucio: NSRect) {
        for hoja in hojas.indices where marco(hoja).intersects(sucio) {
            let marco = self.marco(hoja)
            if enPantalla {
                NSColor.white.setFill()
                marco.fill()
            }
            NSGraphicsContext.saveGraphicsState()
            let margen = enPantalla ? Self.margen : 0
            let mover = NSAffineTransform()
            mover.translateX(by: marco.minX + margen, yBy: marco.minY + margen)
            mover.scale(by: escala)
            mover.concat()
            dibujar(hoja)
            NSGraphicsContext.restoreGraphicsState()
        }
    }

    private func dibujar(_ hoja: Int) {
        Self.gris.setStroke()
        let caja = NSBezierPath(
            rect: NSRect(x: 0, y: 0, width: ancho, height: altoDeMarca).insetBy(dx: 1.5, dy: 1.5))
        caja.lineWidth = 3
        caja.stroke()
        centrar(letra(Documento.aviso, .bold, tamano: 20, color: Self.gris), y: 7, alto: 26)
        centrar(letra(Documento.marca, .bold, tamano: 12, color: Self.gris), y: 34, alto: 18)

        for puesto in hojas[hoja] {
            let anchos = self.anchos(puesto.bloque)
            puesto.bloque.izquierda.draw(
                with: NSRect(x: 0, y: puesto.y, width: anchos.izquierda, height: puesto.alto),
                options: Self.comoSeEscribe)
            puesto.bloque.derecha?.draw(
                with: NSRect(
                    x: ancho - anchos.derecha, y: puesto.y, width: anchos.derecha,
                    height: puesto.alto),
                options: Self.comoSeEscribe)
            if puesto.bloque.raya {
                NSColor(white: 0.75, alpha: 1).setFill()
                NSRect(x: 0, y: puesto.y + puesto.alto - 1, width: ancho, height: 0.5).fill()
            }
        }
        let numero = letra("Hoja \(hoja + 1) de \(hojas.count)", tamano: 9, suave: true)
        centrar(numero, y: alto - 13, alto: 13)
    }

    private func centrar(_ texto: NSAttributedString, y: CGFloat, alto: CGFloat) {
        let suyo = min(texto.size().width.rounded(.up) + 1, ancho)
        texto.draw(
            with: NSRect(x: (ancho - suyo) / 2, y: y, width: suyo, height: alto),
            options: Self.comoSeEscribe)
    }

    /// En la pantalla la agranda la letra elegida: el papel no cambia.
    override func setFrameSize(_ nuevo: NSSize) {
        super.setFrameSize(nuevo)
        if enPantalla, nuevo.width > 0, nuevo.height > 0 { setBoundsSize(tamano) }
    }

    // MARK: imprimir

    /// El panel llama aquí de nuevo si se cambia el papel o se pone de lado.
    override func knowsPageRange(_ rango: NSRangePointer) -> Bool {
        if let info = NSPrintOperation.current?.printInfo {
            acomodar(
                NSSize(
                    width: info.paperSize.width - info.leftMargin - info.rightMargin,
                    height: info.paperSize.height - info.topMargin - info.bottomMargin))
            setFrameSize(tamano)
        }
        rango.pointee = NSRange(location: 1, length: hojas.count)
        return true
    }

    override func rectForPage(_ hoja: Int) -> NSRect { marco(hoja - 1) }
}

/// Para el papel y para el PDF. Quien la pide decide si muestra el panel.
@MainActor
func operacionDeImprimir(_ documento: Documento) -> NSPrintOperation {
    // Una copia: lo de aquí no cambia lo que la app usa para imprimir otra cosa.
    let info = NSPrintInfo.shared.copy() as? NSPrintInfo ?? NSPrintInfo()
    info.leftMargin = Hojas.margen
    info.rightMargin = Hojas.margen
    info.topMargin = Hojas.margen
    info.bottomMargin = Hojas.margen
    info.isHorizontallyCentered = false
    info.isVerticallyCentered = false
    let hojas = Hojas(documento, papel: info.paperSize, enPantalla: false)
    let operacion = NSPrintOperation(view: hojas, printInfo: info)
    // Es el nombre que se propone al guardar como PDF.
    operacion.jobTitle = "Borrador, no es una factura"
    return operacion
}
