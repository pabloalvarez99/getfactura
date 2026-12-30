import UIKit
import XCTest

/// No prueba nada: abre la app y hace lo que le piden desde afuera, hasta «fin» o 30 minutos. La parte
/// `apps/iphone/mando.sh`. Quien manda solo ve fotos: nada de aquí le dice qué hay en la pantalla.
@MainActor
final class MandoTests: XCTestCase {
    func testEsperarOrdenes() throws {
        continueAfterFailure = true
        let ruta = try XCTUnwrap(ProcessInfo.processInfo.environment["GETFACTURA_MANDO"], "lo parte mando.sh")
        let sesion = URL(filePath: ruta, directoryHint: .isDirectory)
        let app = XCUIApplication()
        app.launch()
        try Data().write(to: sesion.appending(path: "listo"))

        let hasta = Date(timeIntervalSinceNow: 30 * 60)
        var numero = 1
        while Date() < hasta {
            // Aparece entera: quien la manda le pone el nombre al final.
            guard let orden = try? String(contentsOf: sesion.appending(path: "orden-\(numero)"), encoding: .utf8)
            else {
                Thread.sleep(forTimeInterval: 0.05)
                continue
            }
            let respuesta = hacer(orden, numero, app, sesion)
            try respuesta.write(
                to: sesion.appending(path: "respuesta-\(numero)"), atomically: true, encoding: .utf8)
            if orden == "fin" { return }
            numero += 1
        }
    }

    private func hacer(_ orden: String, _ numero: Int, _ app: XCUIApplication, _ sesion: URL) -> String {
        let partes = orden.split(separator: " ", maxSplits: 1).map(String.init)
        let resto = partes.count > 1 ? partes[1] : ""
        let numeros = resto.split(separator: " ").compactMap { Double($0) }
        let pantalla = UIScreen.main.bounds
        // En el inicio del teléfono, la app ya no está adelante.
        let adelante =
            app.state == .runningForeground
            ? app : XCUIApplication(bundleIdentifier: "com.apple.springboard")
        func punto(_ x: Double, _ y: Double) -> XCUICoordinate? {
            guard pantalla.contains(CGPoint(x: x, y: y)) else { return nil }
            return adelante.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
        }
        let fuera = "mal Ese punto está fuera de la pantalla."

        switch partes.first {
        case "foto":
            // Que termine de moverse lo que se movía.
            Thread.sleep(forTimeInterval: 0.6)
            let imagen = XCUIScreen.main.screenshot().image
            // Un punto por píxel: lo que se ve en (x, y) se toca en (x, y).
            let formato = UIGraphicsImageRendererFormat()
            formato.scale = 1
            let foto = UIGraphicsImageRenderer(size: pantalla.size, format: formato).pngData { _ in
                imagen.draw(in: CGRect(origin: .zero, size: pantalla.size))
            }
            guard (try? foto.write(to: sesion.appending(path: "fotos/\(numero).png"))) != nil else {
                return "mal No se pudo guardar la foto."
            }
            return "bien fotos/\(numero).png"
        case "tocar" where numeros.count == 2:
            guard let ahi = punto(numeros[0], numeros[1]) else { return fuera }
            ahi.tap()
            return "bien"
        case "deslizar" where numeros.count == 4:
            guard let desde = punto(numeros[0], numeros[1]), let hacia = punto(numeros[2], numeros[3]) else {
                return fuera
            }
            desde.press(forDuration: 0.05, thenDragTo: hacia)
            return "bien"
        case "escribir" where !resto.isEmpty:
            let teclado = app.keyboards.firstMatch
            guard adelante == app, teclado.exists else { return "mal No hay un teclado abierto." }
            // Con el dedo no se puede escribir una letra en el teclado de números.
            if teclado.keys.count < 20, let falta = resto.first(where: { !teclado.keys[String($0)].exists }) {
                return "mal Ese teclado no tiene «\(falta)»."
            }
            app.typeText(resto)
            return "bien"
        case "inicio":
            XCUIDevice.shared.press(.home)
            return "bien"
        case "fin":
            return "bien"
        default:
            return "mal No se entiende."
        }
    }
}
