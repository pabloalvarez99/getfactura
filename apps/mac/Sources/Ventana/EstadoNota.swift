import Comun
import Foundation
import Observation

/// Una nota que anula o corrige un documento de prueba.
@MainActor
@Observable
final class EstadoNota {
    enum Que: Equatable {
        case anular, texto, rebajar, cobrar

        var nombre: String {
            switch self {
            case .anular: "Anularlo"
            case .texto: "Corregir un texto"
            case .rebajar: "Rebajar un monto"
            case .cobrar: "Cobrar más"
            }
        }
        var llevaMonto: Bool { self == .rebajar || self == .cobrar }
    }

    let documento: DocumentoHecho
    let opciones: [Que]
    let emision: Emision
    let fecha = Fecha.hoy()
    private(set) var elegida: Int?
    private(set) var razon = ""
    private(set) var monto = ""
    /// Aparte del otro, solo si el documento tiene de los dos.
    private(set) var montoExento = ""
    /// El de la nota. `nil` mientras falte algo.
    private(set) var total: String?
    /// Lo que está mal en el campo del monto.
    private(set) var problemaDelMonto: String?
    private(set) var problemaDelExento: String?
    private(set) var problema: String?
    /// Las pruebas esperan aquí el total.
    @ObservationIgnored private(set) var calculando: Task<Void, Never>?

    private let puente: Puente
    private var items: [Item] = []

    init(documento: DocumentoHecho, prueba: EstadoPrueba, empresa: String) {
        self.documento = documento
        puente = prueba.puente
        emision = Emision(prueba: prueba, empresa: empresa)
        // Una nota solo se anula, con la del otro tipo.
        let corregir = [Que.texto, .rebajar, .cobrar]
        opciones =
            documento.tipo.esNota ? [.anular] : documento.soloSeCorrige ? corregir : [.anular] + corregir
        if opciones.count == 1 { elegir(0) }
    }

    var eleccion: Que? { elegida.map { opciones[$0] } }

    var tipo: TipoDeDocumento? {
        eleccion.map { que in
            que == .cobrar || documento.tipo == .notaDeCredito ? .notaDeDebito : .notaDeCredito
        }
    }

    var sePuede: Bool {
        eleccion != nil && total != nil && problema == nil && !razon.sinOrillas.isEmpty && emision.seElige
    }

    /// Lo afecto y lo exento se cuentan aparte: cada uno se corrige con su monto.
    var hayDeLosDos: Bool { !exento && !Numero.esCero(documento.exento) }

    /// En una boleta los precios llevan el IVA; en una factura, no.
    var nombreDelMonto: String {
        if hayDeLosDos { return "Con IVA" }
        if documento.tipo == .boleta { return "Monto con IVA" }
        return exento ? "Monto" : "Monto sin IVA"
    }

    var ayudaDelMonto: String {
        guard hayDeLosDos else { return "" }
        return documento.tipo == .boleta
            ? "Escríbelo con el IVA incluido." : "Escríbelo sin el IVA: se suma solo."
    }

    private var exento: Bool { Numero.esCero(documento.neto) }

    func elegir(_ cual: Int) {
        guard emision.seElige, opciones.indices.contains(cual) else { return }
        elegida = cual
        calcular()
    }

    func escribir(razon nueva: String) {
        guard emision.seElige else { return }
        razon = nueva
        emision.corregir()
    }

    func escribir(monto nuevo: String) {
        guard emision.seElige, nuevo != monto else { return }
        monto = nuevo
        calcular()
    }

    func escribir(exento nuevo: String) {
        guard emision.seElige, nuevo != montoExento else { return }
        montoExento = nuevo
        calcular()
    }

    /// `nil` si está vacío o mal escrito.
    private func leer(_ texto: String) -> (valor: String?, problema: String?) {
        guard !texto.sinOrillas.isEmpty else { return (nil, nil) }
        switch Numero.leerMonto(texto, decimales: 0) {
        case .error(let motivo): return (nil, motivo)
        case .valor(let valor): return (valor, nil)
        }
    }

    private func calcular() {
        emision.corregir()
        calculando?.cancel()
        total = nil
        problema = nil
        problemaDelMonto = nil
        problemaDelExento = nil
        guard let eleccion else { return }
        var montos: [Item] = []
        if eleccion.llevaMonto {
            let uno = leer(monto)
            let otro = leer(hayDeLosDos ? montoExento : "")
            problemaDelMonto = uno.problema
            problemaDelExento = otro.problema
            guard uno.problema == nil, otro.problema == nil else { return }
            // Con uno basta: el otro puede ir vacío o en cero.
            for (valor, impuesto) in [(uno.valor, exento ? "exento" : "iva"), (otro.valor, "exento")] {
                guard let valor, !Numero.esCero(valor) else { continue }
                montos.append(
                    Item(
                        descripcion: eleccion.nombre, cantidad: "1", precioUnitario: valor, impuesto: impuesto))
            }
            guard !montos.isEmpty else {
                let problema = "Escribe un monto mayor que cero."
                if uno.valor != nil {
                    problemaDelMonto = problema
                } else if otro.valor != nil {
                    problemaDelExento = problema
                }
                return
            }
        }
        calculando = Task { [montos] in
            do {
                let (items, total) = try await loQueLleva(eleccion, montos)
                guard !Task.isCancelled else { return }
                self.items = items
                self.total = total
            } catch {
                guard !Task.isCancelled else { return }
                problema = (error as? ErrorPuente ?? .interno).message
            }
        }
    }

    private func loQueLleva(_ que: Que, _ montos: [Item]) async throws -> ([Item], String) {
        switch que {
        case .anular: return (try await losMismosMontos(), documento.total)
        case .texto:
            let item = Item(
                descripcion: que.nombre, cantidad: "1", precioUnitario: "0",
                impuesto: exento ? "exento" : "iva")
            return ([item], "0")
        case .rebajar, .cobrar:
            guard documento.tipo == .boleta else { return (montos, try await sumar(montos)) }
            // En una boleta lo que se escribe ya lleva el IVA: se suma tal cual.
            let tal = montos.map {
                Item(
                    descripcion: $0.descripcion, cantidad: "1", precioUnitario: $0.precioUnitario,
                    impuesto: "exento")
            }
            return (montos, try await sumar(tal))
        }
    }

    /// Anular exige los mismos montos, y el motor no entrega los ítems: va uno con lo afecto y otro
    /// con lo exento.
    private func losMismosMontos() async throws -> [Item] {
        // «Anula factura N° 12», como en el contrato.
        let suyo = documento.titulo.prefix(1).lowercased() + documento.titulo.dropFirst()
        func item(_ precio: String, _ impuesto: String) -> Item {
            Item(
                descripcion: "Anula \(suyo)", cantidad: "1", precioUnitario: precio,
                impuesto: impuesto)
        }
        let afecto: [Item]
        if exento {
            afecto = []
        } else if try await conIvaIncluido() {
            // Lo cobrado de la parte afecta: su neto más su IVA. Suma el motor.
            let cobrado = try await sumar([item(documento.neto, "exento"), item(documento.iva, "exento")])
            afecto = [item(cobrado, "iva")]
        } else {
            afecto = [item(documento.neto, "iva")]
        }
        // Una nota que corrigió un texto está en cero, y algún ítem tiene que llevar.
        if Numero.esCero(documento.exento), !afecto.isEmpty { return afecto }
        return afecto + [item(documento.exento, "exento")]
    }

    /// Si sus precios llevan el IVA: una boleta, o una nota de una boleta. De una nota solo lo dice el
    /// XML, con `MntBruto`.
    private func conIvaIncluido() async throws -> Bool {
        guard documento.tipo.esNota else { return documento.tipo == .boleta }
        let xml = try await puente.xml(empresa: emision.empresa, id: documento.id)
        return xml.contenido.range(of: Data("<MntBruto>".utf8)) != nil
    }

    private func sumar(_ items: [Item]) async throws -> String {
        try await puente.calcular(
            empresa: emision.empresa, borrador: Calculo(items: items, descuentoGlobal: nil)
        ).total
    }

    func hacer() async {
        guard sePuede, let eleccion, let tipo else { return }
        let correccion: Corrige.Correccion =
            switch eleccion {
            case .anular: .anula
            case .texto: .texto
            case .rebajar, .cobrar: .montos
            }
        let corrige = Corrige(documentoId: documento.id, correccion: correccion, razon: razon.sinOrillas)
        await emision.hacer(total: total) {
            DocumentoNuevo(
                tipo: tipo, fecha: fecha, clienteId: try await elMismoCliente(), items: items,
                corrige: corrige)
        }
    }

    /// El documento dice el RUT, y el motor pide la ficha.
    private func elMismoCliente() async throws -> String? {
        guard let rut = documento.cliente?.identificador else { return nil }
        let hay = try await puente.clientes(empresa: emision.empresa, buscar: rut, pagina: 1)
        guard let suyo = hay.datos.first(where: { $0.identificador == rut }) else {
            throw ErrorPuente(
                code: "cliente",
                message: "La nota lleva el mismo cliente, y ya no hay uno con RUT \(Rut.mostrar(rut)).")
        }
        return suyo.id
    }
}
