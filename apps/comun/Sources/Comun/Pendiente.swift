import Foundation

/// Lo escrito y todavía sin guardar, en un archivo al lado de la base. El iPhone puede cerrar una app
/// sin avisarle, y ahí no hay cómo preguntar: se conserva, y al abrir se devuelve como no guardado.
@MainActor
public final class Pendiente {
    private struct Escrito: Codable {
        var descripcion: String
        var precio: String
        var sinIva: Bool
        var exento: Bool?
    }

    private let archivo: URL
    /// Antes de devolver lo que había no se toca el archivo.
    private var devuelto = false
    /// Había algo y no se pudo leer. No se borró.
    public private(set) var noSeLeyo = false

    public init(base: String) { archivo = URL(filePath: base + ".sin-guardar") }

    /// Con el borrador recién abierto. Dice si había algo que no estaba guardado.
    public func devolver(a estado: EstadoBorrador) -> Bool {
        guard estado.seEscribe else { return false }
        guard FileManager.default.fileExists(atPath: archivo.path(percentEncoded: false)) else {
            devuelto = true
            return false
        }
        guard let datos = try? Data(contentsOf: archivo),
            let habia = try? JSONDecoder().decode(Escrito.self, from: datos)
        else {
            noSeLeyo = true
            // Si tampoco se puede apartar, no se toca: lo de ahora no se conserva, pero no lo pisa.
            devuelto = apartar()
            return false
        }
        devuelto = true
        estado.retomar(
            descripcion: habia.descripcion, precio: habia.precio, sinIva: habia.sinIva,
            exento: habia.exento)
        // Pudo alcanzar a guardarse justo antes de que se cerrara.
        anotar(estado)
        return estado.sinGuardar
    }

    /// Lo que no se pudo leer queda al lado, con otro nombre. No pisa otro ya apartado.
    private func apartar() -> Bool {
        let carpeta = archivo.deletingLastPathComponent()
        let aparte = carpeta.appending(path: "\(archivo.lastPathComponent)-que-no-se-leyo-\(UUID())")
        return (try? FileManager.default.moveItem(at: archivo, to: aparte)) != nil
    }

    /// Cada vez que cambia lo escrito, o se guarda.
    public func anotar(_ estado: EstadoBorrador) {
        guard devuelto, estado.seEscribe else { return }
        guard estado.sinGuardar else {
            try? FileManager.default.removeItem(at: archivo)
            return
        }
        let ahora = Escrito(
            descripcion: estado.descripcion, precio: estado.precio, sinIva: estado.ivaQuitado,
            exento: estado.exento)
        // Si no se puede, la pantalla igual dice que falta guardar.
        try? JSONEncoder().encode(ahora).write(
            to: archivo, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
