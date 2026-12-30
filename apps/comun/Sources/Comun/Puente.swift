import CGetfactura
import Foundation

public struct ErrorPuente: Error, Equatable, Codable {
    public var code: String
    public var message: String

    public init(code: String, message: String) {
        self.code = code
        self.message = message
    }

    public static let interno = ErrorPuente(
        code: "error_interno",
        message: "Algo falló en getfactura. Inténtalo de nuevo."
    )

    /// No se sabe si alcanzó a guardarse: contrato, sección 7. Se conserva lo escrito y la clave.
    public var esIncierto: Bool { [Self.interno.code, "sin_espacio", "disco_no_responde", "sin_terminar"].contains(code) }
}

/// Una base abierta. La suelta `Puente`, que atiende de a un pedido: se cierra una sola vez y nunca
/// con otro en curso.
private final class Base: @unchecked Sendable {
    // Se puede usar desde varios hilos: lo promete el contrato, sección 12.
    let puntero: OpaquePointer
    /// Vive tanto como la base: el puente la llama hasta que se cierra.
    let llavero: LlaveroDelPuente?

    init(_ puntero: OpaquePointer, _ llavero: LlaveroDelPuente?) {
        self.puntero = puntero
        self.llavero = llavero
    }
    deinit { getfactura_cerrar(puntero) }
}

/// El motor. Es un actor: su trabajo nunca corre en el hilo de la ventana.
public actor Puente {
    private var base: Base?
    private let llavero: LlaveroDelPuente?

    /// Con llavero abre la base de los documentos de prueba, que es otra. Sin él, la de siempre.
    public init(llavero: (any Llavero)? = nil) {
        self.llavero = llavero.map { LlaveroDelPuente($0) }
    }

    /// La carpeta la crea el motor, con sus permisos.
    public func abrir(_ ruta: String) throws {
        dispatchPrecondition(condition: .notOnQueue(.main))
        base = nil // Suelta la anterior antes de pedir otra: solo cabe una por archivo.
        var aviso: UnsafeMutablePointer<CChar>?
        let abierta: OpaquePointer?
        if let llavero {
            // Si no se puede leer, no se abre: el motor crearía la base ya en pausa.
            try llavero.comprobar()
            abierta = abrirPrueba(ruta, llavero, &aviso)
        } else {
            abierta = getfactura_abrir(ruta, &aviso)
        }
        let texto = tomar(aviso)
        guard let abierta else {
            let respuesta = texto.flatMap { try? leer(Respuesta<Inicio>.self, $0) }
            throw explicar(respuesta?.error ?? .interno)
        }
        base = Base(abierta, llavero)
        if llavero != nil { noRespaldar(testigoDe: ruta) }
    }

    /// Si falló el Llavero, el motor no sabe por qué: aquí sí.
    private func explicar(_ error: ErrorPuente) -> ErrorPuente {
        guard error.code == "llave_no_sirve", let porQue = llavero?.falla else { return error }
        return ErrorPuente(code: error.code, message: porQue)
    }

    /// Suelta la base, y con ella su candado.
    public func cerrar() { base = nil }

    public func inicio() throws -> Inicio {
        try pedir("inicio", [String: String]())
    }

    public func calcular(pais: String, borrador: Calculo) throws -> Totales {
        struct Datos: Encodable {
            var pais: String
            var borrador: Calculo
        }
        return try pedir("calcular", Datos(pais: pais, borrador: borrador))
    }

    public func quitarIva(pais: String, conIva: String) throws -> SinIva {
        struct Datos: Encodable {
            var pais: String
            var con_iva: String
        }
        return try pedir("quitar_iva", Datos(pais: pais, con_iva: conIva))
    }

    /// `version` es la que se leyó, o `nil` si el borrador es nuevo.
    public func guardar(pais: String, borrador: Contenido, version: Int64?) throws -> BorradorInicial {
        struct Datos: Encodable {
            var pais: String
            var borrador: Contenido
            var version: Int64?

            enum CodingKeys: CodingKey { case pais, borrador, version }

            func encode(to encoder: any Encoder) throws {
                var caja = encoder.container(keyedBy: CodingKeys.self)
                try caja.encode(pais, forKey: .pais)
                try caja.encode(borrador, forKey: .borrador)
                try caja.encode(version, forKey: .version)
            }
        }
        return try yaGuardado(
            pedir("guardar", Datos(pais: pais, borrador: borrador, version: version)))
    }

    /// Lo que crea algo. Se puede repetir el mismo pedido: no lo crea dos veces.
    public func mandar<R: Decodable & Sendable>(_ pedido: PedidoConClave<R>) throws -> R {
        try yaGuardado(responder(pedido.texto))
    }

    private func yaGuardado<R>(_ hecho: R) throws -> R {
        guard let falla = fallaAlResponder else { return hecho }
        fallaAlResponder = nil
        throw falla
    }

    /// Las pruebas lo usan: lo próximo que se cree, edite o cambie de estado queda guardado, y la
    /// respuesta es esta falla.
    public func fallarAlResponder(_ falla: ErrorPuente) { fallaAlResponder = falla }
    private var fallaAlResponder: ErrorPuente?

    #if DEBUG
    /// Solo en las pruebas, la app va sin esto. El próximo cambio de estado, ya guardado, o la próxima
    /// vista previa, antes de leerla, espera hasta que la prueba lo suelte.
    public func retenerRespuesta(_ hastaSoltar: @escaping @Sendable () async -> Void) {
        esperaAlResponder = hastaSoltar
    }
    private var esperaAlResponder: (@Sendable () async -> Void)?
    private func detenerse() async {
        guard let espera = esperaAlResponder else { return }
        esperaAlResponder = nil
        await espera()
    }
    #endif

    public func empresa(_ id: String) throws -> FichaGuardada {
        struct Datos: Encodable { var empresa_id: String }
        return try pedir("empresa", Datos(empresa_id: id))
    }

    public func editar(empresa id: String, ficha: Ficha, version: Int64) throws -> FichaGuardada {
        struct Datos: Encodable {
            var empresa_id: String
            var empresa: FichaEditada
        }
        let editada = FichaEditada(ficha: ficha, version: version)
        return try yaGuardado(pedir("editar_empresa", Datos(empresa_id: id, empresa: editada)))
    }

    public func clientes(empresa: String, buscar: String, pagina: Int) throws -> Pagina<Cliente> {
        struct Datos: Encodable {
            var empresa_id: String
            var buscar: String
            var pagina: Int
        }
        return try pedir("clientes", Datos(empresa_id: empresa, buscar: buscar, pagina: pagina))
    }

    public func cliente(empresa: String, id: String) throws -> FichaGuardada {
        struct Datos: Encodable {
            var empresa_id: String
            var cliente_id: String
        }
        return try pedir("cliente", Datos(empresa_id: empresa, cliente_id: id))
    }

    public func editar(
        empresa: String, cliente id: String, ficha: Ficha, version: Int64
    ) throws -> FichaGuardada {
        struct Datos: Encodable {
            var empresa_id: String
            var cliente_id: String
            var cliente: FichaEditada
        }
        let editada = FichaEditada(ficha: ficha, version: version)
        return try yaGuardado(
            pedir("editar_cliente", Datos(empresa_id: empresa, cliente_id: id, cliente: editada)))
    }

    /// Sin `estado`, los descartados no salen.
    public func borradores(
        empresa: String, estado: EstadoDeBorrador?, buscar: String, pagina: Int
    ) throws -> Pagina<BorradorResumido> {
        struct Datos: Encodable {
            var empresa_id: String
            var estado: String?
            var buscar: String
            var pagina: Int

            enum CodingKeys: CodingKey { case empresa_id, estado, buscar, pagina }

            func encode(to encoder: any Encoder) throws {
                var caja = encoder.container(keyedBy: CodingKeys.self)
                try caja.encode(empresa_id, forKey: .empresa_id)
                try caja.encode(estado, forKey: .estado)
                try caja.encode(buscar, forKey: .buscar)
                try caja.encode(pagina, forKey: .pagina)
            }
        }
        let datos = Datos(
            empresa_id: empresa, estado: estado?.rawValue, buscar: buscar, pagina: pagina)
        return try pedir("borradores", datos)
    }

    public func borrador(empresa: String, id: String) throws -> BorradorVisto {
        struct Datos: Encodable {
            var empresa_id: String
            var borrador_id: String
        }
        return try pedir("borrador", Datos(empresa_id: empresa, borrador_id: id))
    }

    /// Todo lo de la vista previa, leído de una vez.
    public func documento(empresa: String, id: String) async throws -> Documento {
        #if DEBUG
        await detenerse()
        #endif
        struct DeEmpresa: Encodable { var empresa_id: String }
        struct DeBorrador: Encodable {
            var empresa_id: String
            var borrador_id: String
        }
        let suya: EmpresaConPerfil = try pedir("empresa", DeEmpresa(empresa_id: empresa))
        let visto: BorradorConCliente = try pedir(
            "borrador", DeBorrador(empresa_id: empresa, borrador_id: id))
        return Documento(empresa: suya, borrador: visto.borrador, cliente: visto.cliente)
    }

    public func calcular(empresa: String, borrador: Calculo) throws -> Totales {
        struct Datos: Encodable {
            var empresa_id: String
            var borrador: Calculo
        }
        return try pedir("calcular_borrador", Datos(empresa_id: empresa, borrador: borrador))
    }

    public func editar(
        empresa: String, id: String, borrador: Contenido, version: Int64
    ) throws -> BorradorVisto {
        /// El contenido y la versión van al mismo nivel.
        struct Edicion: Encodable {
            var contenido: Contenido
            var version: Int64

            enum CodingKeys: CodingKey { case version }

            func encode(to encoder: any Encoder) throws {
                try contenido.encode(to: encoder)
                var caja = encoder.container(keyedBy: CodingKeys.self)
                try caja.encode(version, forKey: .version)
            }
        }
        struct Datos: Encodable {
            var empresa_id: String
            var borrador_id: String
            var borrador: Edicion
        }
        let edicion = Edicion(contenido: borrador, version: version)
        return try yaGuardado(
            pedir("editar_borrador", Datos(empresa_id: empresa, borrador_id: id, borrador: edicion)))
    }

    public func cambiarEstado(
        empresa: String, id: String, a estado: EstadoDeBorrador, version: Int64
    ) async throws -> BorradorVisto {
        struct Cambio: Encodable {
            var estado: String
            var version: Int64
        }
        struct Datos: Encodable {
            var empresa_id: String
            var borrador_id: String
            var cambio: Cambio
        }
        let cambio = Cambio(estado: estado.rawValue, version: version)
        let hecho: BorradorVisto = try yaGuardado(
            pedir("cambiar_estado", Datos(empresa_id: empresa, borrador_id: id, cambio: cambio)))
        #if DEBUG
        await detenerse()
        #endif
        return hecho
    }

    /// `archivo` es la ruta completa. Si ya existe, el motor no lo toca.
    public func respaldar(en archivo: String) throws {
        struct Datos: Encodable { var archivo: String }
        struct Nada: Decodable {}
        let _: Nada = try pedir("respaldar", Datos(archivo: archivo))
    }

    /// Qué trae un respaldo. No cambia nada, y sirve con la base abierta.
    public func revisar(respaldo: String, para ruta: String) throws -> RespaldoVisto {
        dispatchPrecondition(condition: .notOnQueue(.main))
        return try recibir(tomar(getfactura_revisar_respaldo(ruta, respaldo)))
    }

    /// Cambia la base por el respaldo. Primero hay que cerrarla.
    public func recuperar(respaldo: String, en ruta: String) throws -> Recuperado {
        dispatchPrecondition(condition: .notOnQueue(.main))
        return try recibir(tomar(getfactura_recuperar_respaldo(ruta, respaldo)))
    }

    /// Lo que hay en la base abierta, con la misma forma que lo que trae un respaldo.
    public func resumen() throws -> LoQueHay {
        try pedir("resumen", [String: String]())
    }

    func pedir<R: Decodable>(_ accion: String, _ datos: some Encodable) throws -> R {
        try responder(escribir(accion, datos))
    }

    private func responder<R: Decodable>(_ pedido: String) throws -> R {
        dispatchPrecondition(condition: .notOnQueue(.main))
        guard let base else { throw ErrorPuente.interno }
        llavero?.olvidar()
        do {
            return try recibir(tomar(getfactura_pedir(base.puntero, pedido)))
        } catch let error as ErrorPuente {
            throw explicar(error)
        }
    }

    private func recibir<R: Decodable>(_ texto: String?) throws -> R {
        guard let texto else { throw ErrorPuente.interno }
        let respuesta = try leer(Respuesta<R>.self, texto)
        guard let ok = respuesta.ok else { throw respuesta.error ?? ErrorPuente.interno }
        return ok
    }
}

/// Un pedido que crea algo, ya escrito y con su clave. Para reintentar se manda este mismo valor:
/// escribirlo de nuevo podría cambiar el orden de los campos, y el motor lo tomaría como otro
/// pedido con la misma clave.
public struct PedidoConClave<R: Decodable & Sendable>: Equatable, Sendable {
    public let texto: String
}

public typealias PedidoEmpezar = PedidoConClave<Empezado>

extension PedidoConClave where R == Empezado {
    public init(empresa: EmpresaNueva) throws {
        texto = try escribir(
            "empezar", DatosEmpezar(empresa: empresa, clave: UUID().uuidString))
    }
}

extension PedidoConClave where R == Empezado {
    /// Lo que quedó anotado en el disco. Solo vale si es de `empezar`: el archivo no manda otra cosa.
    public init?(anotado: String) {
        let accion = try? JSONDecoder().decode(SoloAccion.self, from: Data(anotado.utf8))
        guard accion?.accion == "empezar" else { return nil }
        texto = anotado
    }
}

private struct SoloAccion: Decodable { var accion: String }

extension PedidoConClave where R == DocumentoHecho {
    /// Lo que quedó anotado en el disco. Solo vale si está entero y es de `emitir`.
    public init?(anotado: String) {
        guard let leido = EmitirAnotado(anotado), leido.accion == "emitir", !leido.datos.clave.isEmpty
        else { return nil }
        texto = anotado
    }

    /// Qué documento pide.
    public var tipo: TipoDeDocumento? { EmitirAnotado(texto)?.datos.documento.tipo }
    public var fecha: String? { EmitirAnotado(texto)?.datos.documento.fecha }
}

private struct EmitirAnotado: Decodable {
    struct Datos: Decodable {
        struct Documento: Decodable {
            var tipo: TipoDeDocumento
            var fecha: String
        }
        var empresa_id: String
        var documento: Documento
        var clave: String
    }
    var accion: String
    var datos: Datos

    init?(_ texto: String) {
        guard let leido = try? JSONDecoder().decode(Self.self, from: Data(texto.utf8)) else { return nil }
        self = leido
    }
}

extension PedidoConClave where R == Cliente {
    public init(empresa: String, cliente: Ficha) throws {
        texto = try escribir(
            "crear_cliente",
            DatosCliente(empresa_id: empresa, cliente: cliente, clave: UUID().uuidString))
    }
}

extension PedidoConClave where R == BorradorVisto {
    public init(empresa: String, borrador: Contenido) throws {
        texto = try escribir(
            "crear_borrador",
            DatosBorrador(empresa_id: empresa, borrador: borrador, clave: UUID().uuidString))
    }
}

extension PedidoConClave where R == DocumentoHecho {
    /// Hace un documento de prueba. Repetirlo igual devuelve el mismo, para siempre.
    public init(empresa: String, documento: DocumentoNuevo) throws {
        texto = try escribir(
            "emitir",
            DatosDocumento(empresa_id: empresa, documento: documento, clave: UUID().uuidString))
    }
}

/// La ficha y la versión van al mismo nivel.
private struct FichaEditada: Encodable {
    var ficha: Ficha
    var version: Int64

    enum CodingKeys: CodingKey { case version }

    func encode(to encoder: any Encoder) throws {
        try ficha.encode(to: encoder)
        var caja = encoder.container(keyedBy: CodingKeys.self)
        try caja.encode(version, forKey: .version)
    }
}

private struct DatosEmpezar: Encodable {
    var empresa: EmpresaNueva
    var clave: String
}

private struct DatosCliente: Encodable {
    var empresa_id: String
    var cliente: Ficha
    var clave: String
}

private struct DatosDocumento: Encodable {
    var empresa_id: String
    var documento: DocumentoNuevo
    var clave: String
}

private struct DatosBorrador: Encodable {
    var empresa_id: String
    var borrador: Contenido
    var clave: String
}

private struct Respuesta<Valor: Decodable>: Decodable {
    var ok: Valor?
    var error: ErrorPuente?
}

private struct Pedido<Datos: Encodable>: Encodable {
    var accion: String
    var datos: Datos
}

private func escribir(_ accion: String, _ datos: some Encodable) throws -> String {
    let bytes = try JSONEncoder().encode(Pedido(accion: accion, datos: datos))
    return String(decoding: bytes, as: UTF8.self)
}

private func leer<T: Decodable>(_ tipo: T.Type, _ texto: String) throws -> T {
    do {
        return try JSONDecoder().decode(tipo, from: Data(texto.utf8))
    } catch {
        throw ErrorPuente.interno
    }
}

/// El único lugar que suelta textos del puente: copia y suelta, una vez, traiga dato o error.
private func tomar(_ texto: UnsafeMutablePointer<CChar>?) -> String? {
    guard let texto else { return nil }
    defer { getfactura_soltar(texto) }
    return String(cString: texto)
}

/// El puente copia lo que se le pasa, menos el llavero mismo: ese lo retiene `Base`.
private func abrirPrueba(
    _ ruta: String, _ llavero: LlaveroDelPuente, _ aviso: UnsafeMutablePointer<UnsafeMutablePointer<CChar>?>
) -> OpaquePointer? {
    var funciones = GetfacturaLlavero(
        contexto: Unmanaged.passUnretained(llavero).toOpaque(),
        leer: { contexto, llave in
            guard let contexto, let llave else { return -1 }
            return Unmanaged<LlaveroDelPuente>.fromOpaque(contexto).takeUnretainedValue().leer(llave)
        },
        guardar: { contexto, llave in
            guard let contexto, let llave else { return -1 }
            return Unmanaged<LlaveroDelPuente>.fromOpaque(contexto).takeUnretainedValue().guardar(llave)
        })
    return withExtendedLifetime(llavero) { getfactura_abrir_prueba(ruta, &funciones, aviso) }
}

/// Los folios que recuerda este equipo no van en Time Machine ni en la copia del teléfono. Si no se
/// puede marcar no se pierde nada: al volver de una copia, el motor igual pausa.
private func noRespaldar(testigoDe ruta: String) {
    var carpeta = URL(filePath: ruta + ".testigo", directoryHint: .isDirectory)
    var valores = URLResourceValues()
    valores.isExcludedFromBackup = true
    try? carpeta.setResourceValues(valores)
}

private let otraBase = "GETFACTURA_BASE"

func hayOtraBase() -> Bool { ProcessInfo.processInfo.environment[otraBase, default: ""].isEmpty == false }

let nombreDeLaBaseDePrueba = "getfactura-prueba.db"

/// La de los documentos de prueba, al lado de la de siempre y nunca la misma.
public func rutaDeLaBaseDePrueba() -> String {
    URL(filePath: rutaDeLaBase()).deletingLastPathComponent()
        .appending(path: nombreDeLaBaseDePrueba).path(percentEncoded: false)
}

/// Dónde vive la base. GETFACTURA_BASE la cambia para probar.
public func rutaDeLaBase() -> String {
    if let otra = ProcessInfo.processInfo.environment[otraBase], !otra.isEmpty {
        return otra
    }
    return URL.applicationSupportDirectory.appending(path: "getfactura/getfactura.db").path(percentEncoded: false)
}
