import Comun
import Foundation

/// El documento que se mandó a hacer, en un archivo al lado de la base mientras no se sepa cómo
/// terminó: la app puede cerrarse o morir antes. Repetir ese mismo pedido no hace otro.
@MainActor
final class PedidoAnotado {
    enum Habia {
        case nada
        /// Con el total que vio la persona, si se sabe.
        case pedido(PedidoConClave<DocumentoHecho>, total: String?)
        case danado
    }

    let archivo: String
    /// Ya se supo cómo terminó, y no se pudo borrar.
    private var sobra = false
    private var archivos: FileManager { .default }

    init(base: String) { archivo = base + ".emitir" }

    func leer() -> Habia {
        guard archivos.fileExists(atPath: archivo) else { return .nada }
        guard let texto = try? String(contentsOfFile: archivo, encoding: .utf8),
            // El pedido va en una sola línea, tal como se mandó. En la que sigue, el total.
            let primera = texto.split(separator: "\n", omittingEmptySubsequences: false).first,
            let pedido = PedidoConClave<DocumentoHecho>(anotado: String(primera))
        else { return .danado }
        var total: String?
        if case .valor(let leido) = Numero.leer(String(texto.dropFirst(primera.count + 1)), decimales: 0) {
            total = leido
        }
        return .pedido(pedido, total: total)
    }

    /// Queda entero o no queda, y nunca encima de otro: mover no pisa. Solo lo lee esta cuenta.
    func anotar(_ pedido: PedidoConClave<DocumentoHecho>, total: String?) throws {
        if sobra { olvidar() }
        guard !sobra else {
            throw ErrorPuente(
                code: "no_se_borro",
                message: "Lo anotado del documento anterior no se pudo borrar, y no se puede anotar otro. "
                    + "Revisa los permisos de la carpeta de getfactura.")
        }
        let nuevo = archivo + "-nuevo"
        do {
            guard
                archivos.createFile(
                    atPath: nuevo, contents: Data((pedido.texto + "\n" + (total ?? "")).utf8),
                    attributes: [.posixPermissions: 0o600])
            else { throw CocoaError(.fileWriteUnknown) }
            try asegurar(nuevo)
            try archivos.moveItem(atPath: nuevo, toPath: archivo)
            do {
                // También el nombre nuevo: si se corta la luz, no se pierde.
                try asegurar(URL(filePath: archivo).deletingLastPathComponent().path(percentEncoded: false))
            } catch {
                // No se va a mandar: que no quede como si estuviera sin revisar.
                olvidar()
                throw error
            }
        } catch {
            throw ErrorPuente(
                code: "no_se_anoto",
                message: "No se pudo escribir en la carpeta de getfactura. Revisa si queda espacio.")
        }
    }

    /// Solo con una respuesta segura: si quedó o si no.
    func olvidar() {
        try? archivos.removeItem(atPath: archivo)
        sobra = archivos.fileExists(atPath: archivo)
    }

    /// Que llegue al disco, un archivo o una carpeta. No todos los discos aceptan la forma más firme.
    private func asegurar(_ ruta: String) throws {
        let abierto = open(ruta, O_RDONLY)
        guard abierto >= 0 else { throw CocoaError(.fileReadUnknown) }
        defer { close(abierto) }
        guard fcntl(abierto, F_FULLFSYNC) == 0 || fsync(abierto) == 0 else {
            throw CocoaError(.fileWriteUnknown)
        }
    }

    /// Uno dañado no se borra: queda al lado, con otro nombre.
    func apartar() -> Bool {
        (try? archivos.moveItem(atPath: archivo, toPath: "\(archivo)-que-no-se-leyo-\(UUID())")) != nil
    }
}
