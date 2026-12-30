/// Lo que va y viene por el puente. Contrato, secciones 8, 11 y 12.
/// El motor exige todos los campos: los que pueden ir vacíos se escriben como `null`, y por eso
/// llevan su propio `encode`. Swift, por su cuenta, los omitiría.

public struct Descuento: Codable, Equatable, Sendable {
    public var tipo: String
    public var valor: String

    public init(tipo: String, valor: String) {
        self.tipo = tipo
        self.valor = valor
    }
}

public struct Item: Codable, Equatable, Sendable {
    public var descripcion: String
    public var cantidad: String
    public var precioUnitario: String
    public var descuento: Descuento?
    public var impuesto: String

    public init(
        descripcion: String, cantidad: String, precioUnitario: String, descuento: Descuento? = nil,
        impuesto: String
    ) {
        self.descripcion = descripcion
        self.cantidad = cantidad
        self.precioUnitario = precioUnitario
        self.descuento = descuento
        self.impuesto = impuesto
    }

    /// Los códigos del motor para Chile.
    public static let conIva = "iva"
    public static let exento = "exento"
    public var esExento: Bool { impuesto == Self.exento }

    enum CodingKeys: String, CodingKey {
        case descripcion, cantidad, descuento, impuesto
        case precioUnitario = "precio_unitario"
    }

    public func encode(to encoder: any Encoder) throws {
        var caja = encoder.container(keyedBy: CodingKeys.self)
        try caja.encode(descripcion, forKey: .descripcion)
        try caja.encode(cantidad, forKey: .cantidad)
        try caja.encode(precioUnitario, forKey: .precioUnitario)
        try caja.encode(descuento, forKey: .descuento)
        try caja.encode(impuesto, forKey: .impuesto)
    }
}

public struct Contenido: Codable, Equatable, Sendable {
    public var clienteId: String?
    public var fecha: String?
    public var notas = ""
    public var descuentoGlobal: String?
    public var items: [Item] = []

    public init(
        clienteId: String? = nil, fecha: String? = nil, notas: String = "",
        descuentoGlobal: String? = nil, items: [Item] = []
    ) {
        self.clienteId = clienteId
        self.fecha = fecha
        self.notas = notas
        self.descuentoGlobal = descuentoGlobal
        self.items = items
    }

    enum CodingKeys: String, CodingKey {
        case fecha, notas, items
        case clienteId = "cliente_id"
        case descuentoGlobal = "descuento_global"
    }

    public func encode(to encoder: any Encoder) throws {
        var caja = encoder.container(keyedBy: CodingKeys.self)
        try caja.encode(clienteId, forKey: .clienteId)
        try caja.encode(fecha, forKey: .fecha)
        try caja.encode(notas, forKey: .notas)
        try caja.encode(descuentoGlobal, forKey: .descuentoGlobal)
        try caja.encode(items, forKey: .items)
    }
}

extension Contenido {
    /// Si lo guardado es lo que se pidió guardar. El motor quita los espacios de las orillas.
    public func esLoMismo(que guardado: Contenido) -> Bool {
        var limpio = self
        limpio.notas = notas.sinOrillas
        for i in limpio.items.indices { limpio.items[i].descripcion = items[i].descripcion.sinOrillas }
        return limpio == guardado
    }
}

/// El `borrador` de `calcular`: solo estos dos campos.
public struct Calculo: Encodable, Sendable {
    public var items: [Item]
    public var descuentoGlobal: String?

    public init(items: [Item], descuentoGlobal: String?) {
        self.items = items
        self.descuentoGlobal = descuentoGlobal
    }

    enum CodingKeys: String, CodingKey {
        case items
        case descuentoGlobal = "descuento_global"
    }

    public func encode(to encoder: any Encoder) throws {
        var caja = encoder.container(keyedBy: CodingKeys.self)
        try caja.encode(items, forKey: .items)
        try caja.encode(descuentoGlobal, forKey: .descuentoGlobal)
    }
}

/// Los calcula el motor.
public struct Totales: Decodable, Equatable, Sendable {
    public struct Impuesto: Decodable, Equatable, Sendable {
        public var codigo: String
        public var nombre: String
        public var monto: String
    }

    public struct Linea: Decodable, Equatable, Sendable {
        public var descuento: String
        public var importe: String
    }

    public var moneda: String
    public var lineas: [Linea]
    public var subtotal: String
    public var descuentoGlobal: String
    public var neto: String
    public var exento: String
    public var impuestos: [Impuesto]
    public var total: String

    enum CodingKeys: String, CodingKey {
        case moneda, lineas, subtotal, neto, exento, impuestos, total
        case descuentoGlobal = "descuento_global"
    }
}

public struct BorradorInicial: Decodable, Equatable, Sendable {
    public var version: Int64
    public var contenido: Contenido
    public var totales: Totales
}

public struct EmpresaResumida: Decodable, Equatable, Sendable {
    public var id: String
    public var nombre: String
    public var identificador: String

    public init(id: String, nombre: String, identificador: String) {
        self.id = id
        self.nombre = nombre
        self.identificador = identificador
    }
}

public struct Inicio: Decodable, Sendable {
    public var empresas: [EmpresaResumida]
    public var inicial: BorradorInicial?
}

/// Los datos de una empresa o de un cliente: son los mismos.
public struct Ficha: Codable, Equatable, Sendable {
    public var identificador = ""
    public var nombre = ""
    public var actividad = ""
    public var direccion = ""
    public var localidad = ""
    public var correo = ""
    public var telefono = ""

    public init(
        identificador: String = "", nombre: String = "", actividad: String = "",
        direccion: String = "", localidad: String = "", correo: String = "", telefono: String = ""
    ) {
        self.identificador = identificador
        self.nombre = nombre
        self.actividad = actividad
        self.direccion = direccion
        self.localidad = localidad
        self.correo = correo
        self.telefono = telefono
    }
}

extension Ficha {
    /// Como en `Contenido`. El motor también quita los puntos del RUT.
    public func esLoMismo(que guardada: Ficha) -> Bool {
        func limpia(_ ficha: Ficha) -> Ficha {
            Ficha(
                identificador: ficha.identificador.sinOrillas.filter { $0 != "." }.uppercased(),
                nombre: ficha.nombre.sinOrillas, actividad: ficha.actividad.sinOrillas,
                direccion: ficha.direccion.sinOrillas, localidad: ficha.localidad.sinOrillas,
                correo: ficha.correo.sinOrillas, telefono: ficha.telefono.sinOrillas)
        }
        return limpia(self) == limpia(guardada)
    }
}

/// Una ficha que ya está guardada. Sus datos vienen al mismo nivel que lo demás.
public struct FichaGuardada: Decodable, Equatable, Sendable {
    public var id: String
    public var version: Int64
    public var ficha: Ficha

    enum CodingKeys: String, CodingKey { case id, version }

    public init(from decoder: any Decoder) throws {
        let caja = try decoder.container(keyedBy: CodingKeys.self)
        id = try caja.decode(String.self, forKey: .id)
        version = try caja.decode(Int64.self, forKey: .version)
        ficha = try Ficha(from: decoder)
    }
}

/// La empresa con los impuestos de su país, para la vista previa.
public struct EmpresaConPerfil: Decodable, Equatable, Sendable {
    public struct Impuesto: Decodable, Equatable, Sendable {
        public var codigo: String
        public var nombre: String
        public var tasa: String?
    }

    public var ficha: Ficha
    public var impuestos: [Impuesto]

    private enum CodingKeys: CodingKey { case perfil }
    private struct Perfil: Decodable { var impuestos: [Impuesto] }

    public init(from decoder: any Decoder) throws {
        let caja = try decoder.container(keyedBy: CodingKeys.self)
        impuestos = try caja.decode(Perfil.self, forKey: .perfil).impuestos
        ficha = try Ficha(from: decoder)
    }
}

/// El cuerpo de `POST /empresas`.
public struct EmpresaNueva: Encodable, Sendable {
    public var pais = "CL"
    public var identificador: String
    public var nombre: String
    public var actividad = ""
    public var direccion = ""
    public var localidad = ""
    public var correo = ""
    public var telefono = ""

    public init(
        pais: String = "CL", identificador: String, nombre: String, actividad: String = "",
        direccion: String = "", localidad: String = "", correo: String = "", telefono: String = ""
    ) {
        self.pais = pais
        self.identificador = identificador
        self.nombre = nombre
        self.actividad = actividad
        self.direccion = direccion
        self.localidad = localidad
        self.correo = correo
        self.telefono = telefono
    }
}

extension EmpresaNueva {
    public init(_ ficha: Ficha) {
        self.init(
            identificador: ficha.identificador, nombre: ficha.nombre, actividad: ficha.actividad,
            direccion: ficha.direccion, localidad: ficha.localidad, correo: ficha.correo,
            telefono: ficha.telefono)
    }
}

/// De un cliente, lo que muestra la ventana.
public struct Cliente: Decodable, Equatable, Identifiable, Sendable {
    public var id: String
    public var nombre: String
    public var identificador: String

    public init(id: String, nombre: String, identificador: String) {
        self.id = id
        self.nombre = nombre
        self.identificador = identificador
    }
}

public enum EstadoDeBorrador: String, Decodable, CaseIterable, Sendable {
    case borrador, completo, descartado

    public var nombre: String {
        switch self {
        case .borrador: "Borrador"
        case .completo: "Borrador completo"
        case .descartado: "Descartado"
        }
    }
}

public struct Faltante: Decodable, Equatable, Sendable {
    public var campo: String
    public var mensaje: String
}

/// Un borrador de una empresa. El contenido viene al mismo nivel que lo demás.
public struct BorradorVisto: Decodable, Equatable, Sendable {
    public var id: String
    public var estado: EstadoDeBorrador
    public var version: Int64
    public var cliente: Cliente?
    public var contenido: Contenido
    public var totales: Totales
    public var faltantes: [Faltante]

    enum CodingKeys: String, CodingKey { case id, estado, version, cliente, totales, faltantes }

    public init(from decoder: any Decoder) throws {
        let caja = try decoder.container(keyedBy: CodingKeys.self)
        id = try caja.decode(String.self, forKey: .id)
        estado = try caja.decode(EstadoDeBorrador.self, forKey: .estado)
        version = try caja.decode(Int64.self, forKey: .version)
        cliente = try caja.decodeIfPresent(Cliente.self, forKey: .cliente)
        contenido = try Contenido(from: decoder)
        totales = try caja.decode(Totales.self, forKey: .totales)
        faltantes = try caja.decode([Faltante].self, forKey: .faltantes)
    }
}

/// Un borrador con todos los datos de su cliente.
public struct BorradorConCliente: Decodable, Sendable {
    public var borrador: BorradorVisto
    public var cliente: Ficha?

    private enum CodingKeys: CodingKey { case cliente }

    public init(from decoder: any Decoder) throws {
        let caja = try decoder.container(keyedBy: CodingKeys.self)
        cliente = try caja.decodeIfPresent(Ficha.self, forKey: .cliente)
        borrador = try BorradorVisto(from: decoder)
    }
}

/// Una fila de la lista de borradores.
public struct BorradorResumido: Decodable, Equatable, Identifiable, Sendable {
    public var id: String
    public var estado: EstadoDeBorrador
    public var cliente: Cliente?
    public var fecha: String?
    /// La descripción del primer ítem o, al buscar, la del primero que calza.
    public var vendido: String?
    public var items: Int
    public var total: String
    public var moneda: String

    /// Va aparte de lo vendido: aunque eso se corte, cuántos más hay queda a la vista.
    public var otros: String { items > 1 ? " y \(items - 1) más" : "" }
}

public struct Pagina<Dato: Decodable & Sendable>: Decodable, Sendable {
    public var datos: [Dato]
    public var pagina: Int
    public var hayMas: Bool

    enum CodingKeys: String, CodingKey {
        case datos, pagina
        case hayMas = "hay_mas"
    }
}

public struct Empezado: Decodable, Equatable, Sendable {
    public var empresa: EmpresaResumida
    public var borrador: BorradorVisto?
}

extension Totales {
    /// Con todo exento no hay IVA que nombrar.
    public var titulo: String {
        Numero.esCero(neto) && !Numero.esCero(exento) ? "Total" : "Total con IVA"
    }

    /// De dónde sale el total. El descuento se nombra solo si hay.
    public var detalle: [String] {
        func linea(_ nombre: String, _ monto: String, menos: Bool = false) -> String {
            "\(nombre): \(menos ? "−" : "")\(Numero.dinero(monto, moneda: moneda))"
        }
        var lineas: [String] = []
        if !Numero.esCero(descuentoGlobal) {
            lineas.append(linea("Subtotal", subtotal))
            lineas.append(linea("Descuento global", descuentoGlobal, menos: true))
        }
        lineas.append(linea("Neto", neto))
        if !Numero.esCero(exento) { lineas.append(linea("Exento", exento)) }
        for impuesto in impuestos { lineas.append(linea(impuesto.nombre, impuesto.monto)) }
        return lineas
    }
}

/// Lo que se compara antes de recuperar un respaldo.
public struct LoQueHay: Decodable, Equatable, Sendable {
    public struct Empresa: Decodable, Equatable, Sendable {
        public var nombre: String
        public var clientes: Int
        /// En todos los estados.
        public var borradores: Int
    }

    public var empresas: [Empresa]
    public var primerBorrador: Bool
    public var ultimoCambio: String?

    enum CodingKeys: String, CodingKey {
        case empresas
        case primerBorrador = "primer_borrador"
        case ultimoCambio = "ultimo_cambio"
    }

    /// Si lo último que cambió aquí fue antes. Sin alguna de las dos fechas no se sabe.
    public func esMasViejo(que otro: LoQueHay) -> Bool {
        guard let mio = ultimoCambio.flatMap({ Fecha.instante($0) }),
            let suyo = otro.ultimoCambio.flatMap({ Fecha.instante($0) })
        else { return false }
        return mio < suyo
    }

    public var clientes: Int { empresas.reduce(0) { $0 + $1.clientes } }
    public var borradores: Int { empresas.reduce(0) { $0 + $1.borradores } }
}

/// Ya se cambió la base.
public struct Recuperado: Decodable, Equatable, Sendable {
    /// Dónde quedó la base que había.
    public var anterior: String?
}

/// Lo que trae un respaldo.
public struct RespaldoVisto: Decodable, Equatable, Sendable {
    public var trae: LoQueHay
    /// Sin huella no se puede comprobar que esté intacto.
    public var conHuella: Bool

    enum CodingKeys: String, CodingKey {
        case conHuella = "con_huella"
    }

    public init(from decoder: any Decoder) throws {
        // Todo viene en el mismo nivel.
        trae = try LoQueHay(from: decoder)
        let caja = try decoder.container(keyedBy: CodingKeys.self)
        conHuella = try caja.decode(Bool.self, forKey: .conHuella)
    }
}

/// Lo que muestra la vista previa: todo viene del motor, y aquí no se suma nada.
public struct Documento: Equatable, Identifiable, Sendable {
    /// La del contrato, sección 4, y la que se entiende de una mirada.
    public static let marca = "BORRADOR, sin validez tributaria"
    public static let aviso = "Borrador. No es una factura."

    public var empresa: EmpresaConPerfil
    public var borrador: BorradorVisto
    public var cliente: Ficha?

    public var id: String { borrador.id }
}
