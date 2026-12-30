import Foundation
import Security

/// Dónde vive la llave de la base de prueba: 32 bytes. Contrato fiscal, secciones 5 y 9 bis.
public protocol Llavero: Sendable {
    /// `nil` solo si de verdad no hay ninguna. Si no se pudo leer es un error: con «no hay» se crearía
    /// otra, y lo ya cifrado no se abriría más.
    func leer() throws -> Data?
    /// Nunca pisa una que ya está.
    func guardar(_ llave: Data) throws
}

/// Qué pasó, para la persona. Nunca lleva la llave.
public struct FallaDelLlavero: Error, Equatable {
    public let mensaje: String

    public init(_ mensaje: String) { self.mensaje = mensaje }

    static let danada = FallaDelLlavero("La llave de tus documentos de prueba está dañada en el Llavero.")

    public init(estado: OSStatus) {
        switch estado {
        case errSecMissingEntitlement:
            mensaje = "Este equipo no deja guardar la llave de prueba en su Llavero, porque a esta copia "
                + "de getfactura le falta la firma (error \(estado)). Tus borradores no cambian."
        case errSecInteractionNotAllowed:
            mensaje = "El Llavero está bloqueado. Desbloquea este equipo y vuelve a intentarlo."
        case errSecDuplicateItem:
            mensaje = "Ya hay una llave de prueba en el Llavero, y no se cambió. Vuelve a intentarlo."
        default:
            mensaje = "No se pudo usar el Llavero de este equipo (error \(estado)). Vuelve a intentarlo."
        }
    }
}

/// El de verdad: el protegido, solo en este equipo y sin iCloud. Ninguna prueba lo usa.
public struct LlaveroProtegido: Llavero {
    public init() {}

    static var cual: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecUseDataProtectionKeychain: true,
            kSecAttrSynchronizable: false,
            kSecAttrService: "cl.getfactura.documentos-de-prueba",
            // La base, por su nombre: en el iPhone su carpeta cambia al actualizar la app.
            kSecAttrAccount: nombreDeLaBaseDePrueba,
        ]
    }

    static func paraGuardar(_ llave: Data) -> [CFString: Any] {
        cual.merging([
            kSecValueData: llave,
            kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ]) { _, nuevo in nuevo }
    }

    public func leer() throws -> Data? {
        var pregunta = Self.cual
        pregunta[kSecReturnData] = true
        pregunta[kSecMatchLimit] = kSecMatchLimitOne
        var hallado: CFTypeRef?
        let estado = SecItemCopyMatching(pregunta as CFDictionary, &hallado)
        if estado == errSecItemNotFound { return nil }
        guard estado == errSecSuccess else { throw FallaDelLlavero(estado: estado) }
        guard let llave = hallado as? Data else { throw FallaDelLlavero.danada }
        return llave
    }

    public func guardar(_ llave: Data) throws {
        // Agregar no pisa: si ya hay una, responde que está repetida.
        let estado = SecItemAdd(Self.paraGuardar(llave) as CFDictionary, nil)
        guard estado == errSecSuccess else { throw FallaDelLlavero(estado: estado) }
    }
}

/// Se pierde al cerrar la app. Para las pruebas, los recorridos y toda base puesta con GETFACTURA_BASE.
public final class LlaveroEnMemoria: Llavero, @unchecked Sendable {
    private let candado = NSLock()
    private var llave: Data?

    public init() {}

    public func leer() -> Data? { candado.withLock { llave } }

    public func guardar(_ nueva: Data) throws {
        try candado.withLock {
            guard llave == nil else { throw FallaDelLlavero(estado: errSecDuplicateItem) }
            llave = nueva
        }
    }
}

/// El que corresponde a la base que se va a abrir. Con otra base, nunca el de la persona.
public func llaveroDeLaBaseDePrueba() -> any Llavero {
    hayOtraBase() ? elDeOtraBase : LlaveroProtegido()
}

/// Uno solo: cerrar la ventana de prueba y abrirla de nuevo encuentra la misma llave.
private let elDeOtraBase = LlaveroEnMemoria()

/// Lo que llama el puente, desde cualquier hilo. Guarda por qué falló: a C solo le llega que falló.
final class LlaveroDelPuente: @unchecked Sendable {
    private static let largo = 32
    private let llavero: any Llavero
    private let candado = NSLock()
    private var ultima: String?

    init(_ llavero: any Llavero) { self.llavero = llavero }

    var falla: String? { candado.withLock { ultima } }
    func olvidar() { candado.withLock { ultima = nil } }

    private func anotar(_ error: any Error) {
        let mensaje = (error as? FallaDelLlavero)?.mensaje ?? "No se pudo usar el Llavero de este equipo."
        candado.withLock { ultima = mensaje }
    }

    /// Si se puede leer, haya o no una llave.
    func comprobar() throws {
        olvidar()
        do { _ = try llavero.leer() } catch {
            anotar(error)
            throw ErrorPuente(code: "llave_no_sirve", message: falla ?? "")
        }
    }

    /// 1: la encontró. 0: no hay ninguna. Otro: falló, y no se sabe.
    func leer(_ destino: UnsafeMutablePointer<UInt8>) -> Int32 {
        do {
            guard let llave = try llavero.leer() else { return 0 }
            guard llave.count == Self.largo else { throw FallaDelLlavero.danada }
            llave.copyBytes(to: destino, count: Self.largo)
            return 1
        } catch {
            anotar(error)
            return -1
        }
    }

    /// 0: quedó guardada. Otro: no.
    func guardar(_ llave: UnsafePointer<UInt8>) -> Int32 {
        do {
            try llavero.guardar(Data(bytes: llave, count: Self.largo))
            return 0
        } catch {
            anotar(error)
            return -1
        }
    }
}
