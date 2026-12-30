import Comun
import SwiftUI

@main
struct Getfactura: App {
    @State private var sesion: Sesion

    init() {
        let ruta = rutaDeLaBase()
        prepararCarpeta(de: ruta)
        _sesion = State(initialValue: Sesion(ruta: ruta))
    }

    var body: some Scene {
        WindowGroup { PrimerBorrador(sesion: sesion) }
    }
}

/// Un rato más del sistema para terminar, cuando la app deja de verse. Hay que devolverlo siempre: si se
/// acaba y no se devolvió, el sistema mata la app.
@MainActor
final class RatoDeMas {
    private var permiso = UIBackgroundTaskIdentifier.invalid

    init() {
        permiso = UIApplication.shared.beginBackgroundTask(withName: "cerrar la base") { [self] in
            devolver()
        }
    }

    func devolver() {
        guard permiso != .invalid else { return }
        UIApplication.shared.endBackgroundTask(permiso)
        permiso = .invalid
    }
}

/// Library/Application Support/getfactura, dentro de la app: ninguna otra la ve. Lo que se crea ahí
/// queda cifrado hasta el primer desbloqueo después de prender el teléfono. Desde entonces se puede usar
/// aunque se bloquee: así un guardado en curso termina. Con la protección completa el sistema le quitaría
/// los archivos a SQLite a medio escribir.
/// Si algo de esto falla, lo dice el motor al abrir.
private func prepararCarpeta(de ruta: String) {
    let carpeta = URL(filePath: ruta).deletingLastPathComponent()
    let proteccion = [FileAttributeKey.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
    try? FileManager.default.createDirectory(
        at: carpeta, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
    try? FileManager.default.setAttributes(
        proteccion, ofItemAtPath: carpeta.path(percentEncoded: false))
}
