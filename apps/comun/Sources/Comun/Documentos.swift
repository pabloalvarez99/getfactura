import Foundation

/// Los documentos de prueba, por el puente. Contrato fiscal, secciones 3, 4, 6 y 9 bis. Solo existen en
/// la base de prueba: en la otra, el motor responde `base_normal`.

/// El número es el del SII.
public enum TipoDeDocumento: Int, Codable, CaseIterable, Sendable {
    case factura = 33
    case facturaExenta = 34
    case boleta = 39
    case boletaExenta = 41
    case notaDeDebito = 56
    case notaDeCredito = 61

    public var nombre: String {
        switch self {
        case .factura: "Factura"
        case .facturaExenta: "Factura exenta"
        case .boleta: "Boleta"
        case .boletaExenta: "Boleta exenta"
        case .notaDeDebito: "Nota de débito"
        case .notaDeCredito: "Nota de crédito"
        }
    }

    public var esBoleta: Bool { self == .boleta || self == .boletaExenta }
    public var esNota: Bool { self == .notaDeDebito || self == .notaDeCredito }
}

public enum FormaDePago: String, Encodable, Sendable { case contado, credito }

/// Lo que hace una nota con otro documento.
public struct Corrige: Encodable, Equatable, Sendable {
    public enum Correccion: String, Encodable, Sendable { case anula, texto, montos }

    public var documentoId: String
    public var correccion: Correccion
    public var razon: String

    public init(documentoId: String, correccion: Correccion, razon: String) {
        self.documentoId = documentoId
        self.correccion = correccion
        self.razon = razon
    }

    enum CodingKeys: String, CodingKey {
        case correccion, razon
        case documentoId = "documento_id"
    }
}

/// Lo que se pide para hacer uno. Los campos que no van se escriben como `null`: el motor los exige.
public struct DocumentoNuevo: Encodable, Equatable, Sendable {
    public var tipo: TipoDeDocumento
    public var fecha: String
    public var clienteId: String?
    public var formaDePago: FormaDePago?
    public var descuentoGlobal: String?
    public var items: [Item]
    public var borradorId: String?
    public var corrige: Corrige?

    public init(
        tipo: TipoDeDocumento, fecha: String, clienteId: String?, formaDePago: FormaDePago? = nil,
        descuentoGlobal: String? = nil, items: [Item], borradorId: String? = nil, corrige: Corrige? = nil
    ) {
        self.tipo = tipo
        self.fecha = fecha
        self.clienteId = clienteId
        self.formaDePago = formaDePago
        self.descuentoGlobal = descuentoGlobal
        self.items = items
        self.borradorId = borradorId
        self.corrige = corrige
    }

    enum CodingKeys: String, CodingKey {
        case tipo, fecha, items, corrige
        case clienteId = "cliente_id"
        case formaDePago = "forma_de_pago"
        case descuentoGlobal = "descuento_global"
        case borradorId = "borrador_id"
    }

    public func encode(to encoder: any Encoder) throws {
        var caja = encoder.container(keyedBy: CodingKeys.self)
        try caja.encode(tipo, forKey: .tipo)
        try caja.encode(fecha, forKey: .fecha)
        try caja.encode(clienteId, forKey: .clienteId)
        try caja.encode(formaDePago, forKey: .formaDePago)
        try caja.encode(descuentoGlobal, forKey: .descuentoGlobal)
        try caja.encode(items, forKey: .items)
        try caja.encode(borradorId, forKey: .borradorId)
        try caja.encode(corrige, forKey: .corrige)
    }
}

/// Uno ya hecho y firmado en este equipo. Nunca cambia.
public struct DocumentoHecho: Decodable, Equatable, Identifiable, Sendable {
    /// Como quedó en el documento, aunque después se corrija el cliente.
    public struct Comprador: Decodable, Equatable, Sendable {
        public var identificador: String
        public var nombre: String
    }

    public struct Nota: Decodable, Equatable, Sendable {
        public var tipo: TipoDeDocumento
        public var folio: Int
        /// A esa nota también la anularon: ya no vale.
        public var anulada: Bool
        /// Después se rebajó: el documento se debe de nuevo por esa parte. Nunca junto con `anulada`.
        public var rebajada: Bool
    }

    public var id: String
    public var tipo: TipoDeDocumento
    public var folio: Int
    /// Del motor: «Documento de prueba, firmado en este equipo. Sin enviar.»
    public var aviso: String
    public var fecha: String?
    public var borradorId: String?
    public var cliente: Comprador?
    public var moneda: String
    public var neto: String
    public var exento: String
    public var iva: String
    public var total: String
    public var anuladoPor: Nota?

    enum CodingKeys: String, CodingKey {
        case id, tipo, folio, aviso, fecha, cliente, moneda, neto, exento, iva, total
        case borradorId = "borrador_id"
        case anuladoPor = "anulado_por"
    }

    /// «Factura N° 12».
    public var titulo: String { Self.titulo(tipo, folio) }

    public var anulacion: String? {
        anuladoPor.map { nota in
            let despues = nota.anulada ? ", que después se anuló" : nota.rebajada ? ", que después se rebajó" : ""
            return "Anulada por la \(Self.titulo(nota.tipo, nota.folio))\(despues)."
        }
    }

    /// Se debe, entero o en parte: nadie lo anuló, o la nota que lo anuló después se anuló o se rebajó.
    public var sigueEnPie: Bool { anuladoPor.map { $0.anulada || $0.rebajada } ?? true }

    /// Se le puede hacer una nota. Si ya tuvo una que lo anuló, no otra igual: solo corregir, y a una nota
    /// aquí no se le hace más que anularla.
    public var llevaNota: Bool { anuladoPor == nil || (sigueEnPie && !tipo.esNota) }
    public var soloSeCorrige: Bool { anuladoPor != nil }

    private static func titulo(_ tipo: TipoDeDocumento, _ folio: Int) -> String {
        "\(tipo.nombre) N° \(Numero.conMiles(String(folio)))"
    }
}

/// El XML o el PDF, para mirarlo o guardarlo.
public struct ArchivoDelDocumento: Decodable, Equatable, Sendable {
    public var nombre: String
    /// Viene en base64, y `Data` lo lee así.
    public var contenido: Data
}

public struct Folios: Decodable, Equatable, Sendable {
    public struct Rango: Decodable, Equatable, Sendable {
        public var tipo: TipoDeDocumento
        public var quedan: Int
    }

    public var rangos: [Rango]
    /// Mientras hay una, se ve todo y no se hace ningún documento.
    public var pausa: Pausa?

    public func quedan(de tipo: TipoDeDocumento) -> Bool {
        rangos.contains { $0.tipo == tipo && $0.quedan > 0 }
    }
}

public struct Pausa: Decodable, Equatable, Sendable {
    /// Para reanudar hay que decir este folio, u otro mayor.
    public struct Conocido: Decodable, Equatable, Sendable {
        public var rut: String
        public var tipo: TipoDeDocumento
        public var folio: Int
    }

    public var mensaje: String
    public var conocidos: [Conocido]
}

/// El último folio que la persona dice que usó.
public struct FolioDicho: Encodable, Equatable, Sendable {
    public var rut: String
    public var tipo: TipoDeDocumento
    public var folio: Int

    public init(rut: String, tipo: TipoDeDocumento, folio: Int) {
        self.rut = rut
        self.tipo = tipo
        self.folio = folio
    }
}

public struct Reanudacion: Decodable, Equatable, Sendable {
    /// Folios que ya no se van a usar aquí.
    public struct Salto: Decodable, Equatable, Sendable {
        public var rut: String
        public var tipo: TipoDeDocumento
        public var desde: Int
        public var hasta: Int
    }

    public var reanudado: Bool
    public var seSaltan: [Salto]

    enum CodingKeys: String, CodingKey {
        case reanudado
        case seSaltan = "se_saltan"
    }
}

private struct DeEmpresa: Encodable { var empresa_id: String }

private struct Actividades: Decodable { var actividades: [String] }

private struct Nada: Decodable {}

extension Puente {
    /// Crea la llave si no hay. Repetirlo no crea otro certificado.
    public func crearCertificado(empresa: String) throws {
        let _: Nada = try pedir("crear_certificado", DeEmpresa(empresa_id: empresa))
    }

    public func actividades(empresa: String) throws -> [String] {
        let hay: Actividades = try pedir("actividades", DeEmpresa(empresa_id: empresa))
        return hay.actividades
    }

    public func guardar(actividades: [String], empresa: String) throws {
        struct Datos: Encodable {
            var empresa_id: String
            var actividades: [String]
        }
        let _: Actividades = try pedir(
            "guardar_actividades", Datos(empresa_id: empresa, actividades: actividades))
    }

    public func folios(empresa: String) throws -> Folios {
        try pedir("folios", DeEmpresa(empresa_id: empresa))
    }

    public func pedirFolios(empresa: String, tipo: TipoDeDocumento, cuantos: Int) throws {
        struct Pedido: Encodable {
            var tipo: TipoDeDocumento
            var cuantos: Int
        }
        struct Datos: Encodable {
            var empresa_id: String
            var pedido: Pedido
        }
        let _: Folios.Rango = try pedir(
            "pedir_folios", Datos(empresa_id: empresa, pedido: Pedido(tipo: tipo, cuantos: cuantos)))
    }

    /// Sin confirmar solo dice qué folios se saltarían.
    public func reanudar(empresa: String, folios: [FolioDicho], confirmar: Bool) throws -> Reanudacion {
        struct Respuestas: Encodable {
            var folios: [FolioDicho]
            var confirmar: Bool
        }
        struct Datos: Encodable {
            var empresa_id: String
            var reanudacion: Respuestas
        }
        let respuestas = Respuestas(folios: folios, confirmar: confirmar)
        return try pedir("reanudar", Datos(empresa_id: empresa, reanudacion: respuestas))
    }

    /// Del último al primero.
    public func documentos(empresa: String, pagina: Int) throws -> Pagina<DocumentoHecho> {
        struct Datos: Encodable {
            var empresa_id: String
            var pagina: Int
        }
        return try pedir("documentos", Datos(empresa_id: empresa, pagina: pagina))
    }

    public func hecho(empresa: String, id: String) throws -> DocumentoHecho {
        try pedir("documento", DeUno(empresa_id: empresa, documento_id: id))
    }

    /// Los bytes firmados, tal como se guardaron.
    public func xml(empresa: String, id: String) throws -> ArchivoDelDocumento {
        try pedir("documento_xml", DeUno(empresa_id: empresa, documento_id: id))
    }

    public func pdf(empresa: String, id: String) throws -> ArchivoDelDocumento {
        struct Datos: Encodable {
            var empresa_id: String
            var documento_id: String
            var hoja = "carta"
            var cedible = false
        }
        return try pedir("documento_pdf", Datos(empresa_id: empresa, documento_id: id))
    }
}

private struct DeUno: Encodable {
    var empresa_id: String
    var documento_id: String
}
