import Comun
import Foundation

// Solo para las pruebas: de aquí no se arma nada en las apps.

/// Una base nueva en una carpeta temporal, con el motor de verdad.
@MainActor
public final class BaseDePrueba {
    public let carpeta: URL
    public let puente = Puente()
    public var ruta: String { carpeta.appending(path: "getfactura.db").path(percentEncoded: false) }

    public init() throws {
        // `armar.sh` pone TMPDIR dentro de `target/`.
        let temporal = ProcessInfo.processInfo.environment["TMPDIR"].map { URL(filePath: $0) }
        carpeta = (temporal ?? FileManager.default.temporaryDirectory)
            .appending(path: "getfactura-\(UUID())")
        try FileManager.default.createDirectory(
            at: carpeta, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    }

    deinit { try? FileManager.default.removeItem(at: carpeta) }

    /// Abre la base y crea una empresa inventada. Devuelve su id.
    public func conEmpresa(_ ficha: Ficha = .inventada) async throws -> String {
        try await puente.abrir(ruta)
        return try await puente.mandar(PedidoEmpezar(empresa: EmpresaNueva(ficha))).empresa.id
    }
}

extension Ficha {
    public static let inventada = Ficha(
        identificador: "11111111-1", nombre: "Ejemplo SpA", actividad: "Diseño gráfico",
        direccion: "Calle Inventada 123", localidad: "Ñuñoa")
    public static let almacen = Ficha(
        identificador: "22222222-2", nombre: "Almacén Inventado Ltda.", actividad: "Almacén",
        direccion: "Pasaje Falso 45", localidad: "Maipú")
}

/// Algo que cambia mientras corre la prueba.
@MainActor
public final class Caja<Valor> {
    public var valor: Valor
    public init(_ valor: Valor) { self.valor = valor }
}

/// Ninguna espera de una prueba es sin fin: a los 60 segundos falla y dice qué esperaba. Todas corren a
/// la vez y tardan unos 30, así que con menos podría fallar una buena.
@MainActor
public func esperar(_ que: String, hasta listo: () -> Bool) async throws {
    let fin = ContinuousClock.now + .seconds(60)
    while !listo() {
        if ContinuousClock.now > fin { throw NuncaPaso(description: "Se esperó 60 segundos \(que).") }
        try await Task.sleep(for: .milliseconds(5))
    }
}

public struct NuncaPaso: Error, CustomStringConvertible {
    public let description: String
    public init(description: String) { self.description = description }
}

/// Detiene algo a la mitad hasta que la prueba lo suelta: así no depende de cuánto tarda.
@MainActor
public final class Puerta {
    private var espera: CheckedContinuation<Void, Never>?

    public init() {}

    public func pasar() async { await withCheckedContinuation { espera = $0 } }

    public func alguienEspera() async throws { try await esperar("que alguien llegue a la puerta") { espera != nil } }

    public func abrir() {
        espera?.resume()
        espera = nil
    }
}

/// Un llavero en memoria que falla con el código que se le diga, como el de verdad.
public final class LlaveroRoto: Llavero, @unchecked Sendable {
    // Las pruebas lo cambian entre un pedido y otro, nunca durante uno.
    public var alLeer: OSStatus?
    public var alGuardar: OSStatus?
    private let bueno = LlaveroEnMemoria()

    public init(alLeer: OSStatus? = nil, alGuardar: OSStatus? = nil) {
        self.alLeer = alLeer
        self.alGuardar = alGuardar
    }

    public var guardo: Bool { bueno.leer() != nil }

    public func leer() throws -> Data? {
        if let alLeer { throw FallaDelLlavero(estado: alLeer) }
        return bueno.leer()
    }

    public func guardar(_ llave: Data) throws {
        if let alGuardar { throw FallaDelLlavero(estado: alGuardar) }
        try bueno.guardar(llave)
    }
}
