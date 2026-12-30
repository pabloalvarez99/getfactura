import Comun
import Foundation
import Observation

/// De un borrador guardado a un documento de prueba.
@MainActor
@Observable
final class EstadoHacer {
    /// El tipo y cómo se paga, juntos: se elige una vez, y nada viene elegido.
    struct Eleccion: Equatable {
        let tipo: TipoDeDocumento
        let pago: FormaDePago?

        var nombre: String {
            switch pago {
            case .contado: "\(tipo.nombre), pagada al contado"
            case .credito: "\(tipo.nombre), a crédito"
            case nil: tipo.nombre
            }
        }
    }

    let documento: Documento
    /// Otro que ya salió de este mismo borrador.
    let anterior: DocumentoHecho?
    /// Por qué no se pudo mirar si ya salió otro.
    let noSeReviso: String?
    let opciones: [Eleccion]
    let emision: Emision
    /// La de hoy: la del borrador puede ser de antes de pedir los folios, y no serviría.
    let fecha = Fecha.hoy()
    private(set) var elegida: Int?
    /// Lo que va a decir el documento. `nil` mientras se calcula.
    private(set) var total: String?
    private(set) var problema: String?
    /// Las pruebas esperan aquí el total.
    @ObservationIgnored private(set) var calculando: Task<Void, Never>?

    private let puente: Puente
    private var items: [Item] = []

    init(
        documento: Documento, anterior: DocumentoHecho?, noSeReviso: String? = nil, prueba: EstadoPrueba,
        empresa: String
    ) {
        self.documento = documento
        self.anterior = anterior
        self.noSeReviso = noSeReviso
        puente = prueba.puente
        emision = Emision(prueba: prueba, empresa: empresa)
        let items = documento.borrador.contenido.items
        let exento = !items.isEmpty && items.allSatisfy { $0.impuesto == "exento" }
        let (factura, boleta): (TipoDeDocumento, TipoDeDocumento) =
            exento ? (.facturaExenta, .boletaExenta) : (.factura, .boleta)
        opciones = [
            Eleccion(tipo: factura, pago: .contado), Eleccion(tipo: factura, pago: .credito),
            Eleccion(tipo: boleta, pago: nil),
        ]
    }

    /// Pasar cada precio a uno con IVA puede cambiar el total en unos pesos: se dice antes.
    var cambio: String? {
        let suyo = documento.borrador.totales
        guard let total, total != suyo.total, let eleccion else { return nil }
        func dinero(_ valor: String) -> String { Numero.dinero(valor, moneda: suyo.moneda) }
        return "El borrador decía \(dinero(suyo.total)). La \(eleccion.tipo.nombre.lowercased()) queda en "
            + "\(dinero(total))."
    }

    var eleccion: Eleccion? { elegida.map { opciones[$0] } }
    var sePuede: Bool { eleccion != nil && total != nil && problema == nil && emision.seElige }

    func elegir(_ cual: Int) {
        guard emision.seElige, opciones.indices.contains(cual) else { return }
        elegida = cual
        emision.corregir()
        total = nil
        problema = nil
        let eleccion = opciones[cual]
        calculando?.cancel()
        calculando = Task {
            do {
                let (items, total) = try await loQueLleva(eleccion.tipo)
                guard !Task.isCancelled else { return }
                self.items = items
                self.total = total
            } catch {
                guard !Task.isCancelled else { return }
                problema = (error as? ErrorPuente ?? .interno).message
            }
        }
    }

    /// Lo que va en el documento, y su total.
    private func loQueLleva(_ tipo: TipoDeDocumento) async throws -> ([Item], String) {
        let contenido = documento.borrador.contenido
        if !tipo.esBoleta, contenido.clienteId == nil {
            throw ErrorPuente(
                code: "cliente", message: "Una factura lleva cliente. Vuelve al borrador y elígelo.")
        }
        guard tipo == .boleta else { return (contenido.items, documento.borrador.totales.total) }
        // En una boleta los precios ya llevan el IVA, y los del borrador no. Las cuentas las hace el
        // motor: cada precio con IVA es el total de vender uno.
        var items = contenido.items
        for lugar in items.indices where items[lugar].impuesto != "exento" {
            if items[lugar].descuento?.tipo == "monto" {
                throw ErrorPuente(
                    code: "descuento",
                    message: "Este borrador tiene un descuento en pesos sin IVA, y una boleta lleva los "
                        + "precios con IVA. Elige factura.")
            }
            var uno = items[lugar]
            uno.cantidad = "1"
            uno.descuento = nil
            items[lugar].precioUnitario = try await calcular([uno], nil)
        }
        // La boleta suma lo que se cobra, con el IVA ya adentro: aquí no se agrega otra vez.
        let cobrados = items.map { item in
            var item = item
            item.impuesto = "exento"
            return item
        }
        return (items, try await calcular(cobrados, contenido.descuentoGlobal))
    }

    private func calcular(_ items: [Item], _ descuento: String?) async throws -> String {
        try await puente.calcular(
            empresa: emision.empresa, borrador: Calculo(items: items, descuentoGlobal: descuento)
        ).total
    }

    func hacer() async {
        guard sePuede, let eleccion else { return }
        let contenido = documento.borrador.contenido
        await emision.hacer(total: total) {
            DocumentoNuevo(
                tipo: eleccion.tipo, fecha: fecha, clienteId: contenido.clienteId,
                formaDePago: eleccion.pago, descuentoGlobal: contenido.descuentoGlobal, items: items,
                borradorId: documento.borrador.id)
        }
    }
}
