import UIKit
import XCTest

/// La app usada con el dedo, en el simulador. Escribir no es un toque; todo lo demás se cuenta.
@MainActor
final class RecorridoTests: XCTestCase {
    private var toques = 0
    private var base = ""
    private var ultima: XCUIApplication?

    /// Si algo falla, queda dicho qué había: la foto y todo lo que se podía leer o tocar.
    override func tearDown() async throws {
        guard let corrida = testRun, corrida.totalFailureCount > 0, let app = ultima else { return }
        let nombre = self.name.filter { $0.isLetter || $0.isNumber }
        try? XCUIScreen.main.screenshot().pngRepresentation
            .write(to: fotos.appending(path: "falla-\(nombre).png"))
        print("Al fallar, la app: \(dice(app.state)). Candado: \(mirarCandado().dice).")
        if app.state == .runningForeground { print(app.debugDescription) }
    }

    /// El primer borrador: abrir, escribir, Siguiente, precio, Guardar. Con la app recién instalada.
    func testElPrimerBorradorEnDosToques() throws {
        let app = abrir()
        esperarTeclado(app, "al abrir, sin tocar nada")
        revisar(app, "0-abierta")
        app.typeText("Asesoría")
        revisar(app, "1-que-vendiste")
        tocar(app.buttons["principal"], "Siguiente")

        app.typeText("150000")
        esperar(app, "total", dice: "$178.500")
        // Con el dedo en el campo, solo las cifras; al salir, con sus puntos.
        XCTAssertEqual(precio(app), "150000")
        revisar(app, "2-precio")
        tocar(app.buttons["principal"], "Guardar")

        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertEqual(precio(app), "150.000")
        revisar(app, "3-guardado")
        // `armar.sh` lo lee: sin este archivo no hubo recorrido.
        try "\(toques)\n".write(to: fotos.appending(path: "toques.txt"), atomically: true, encoding: .utf8)
        XCTAssertLessThanOrEqual(toques, 2, "tienen que ser 2 toques o menos")

        app.terminate()
        app.launch()
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertEqual(descripcion(app), "Asesoría")
        XCTAssertEqual(precio(app), "150.000")
        esperar(app, "total", dice: "$178.500")
        revisar(app, "4-reabierta")
    }

    func testLoEscritoSinGuardarVuelve() throws {
        let app = abrir(base: "sin-guardar")
        esperarTeclado(app, "al abrir")
        app.typeText("Asesoría")
        tocar(app.buttons["principal"], "Siguiente")
        app.typeText("150000")
        esperar(app, "noticia", dice: "Sin guardar.")
        // La matan sin avisarle.
        app.terminate()
        app.launch()
        esperar(app, "mensaje", dice: "Todavía no está guardado.")
        XCTAssertEqual(descripcion(app), "Asesoría")
        XCTAssertEqual(precio(app), "150.000")
        revisar(app, "5-sin-guardar")
    }

    // MARK: dejar la app y volver

    func testIrAlInicioAMitadDeEscribirYVolver() throws {
        let app = abrir(base: "inicio")
        esperarTeclado(app, "al abrir")
        app.typeText("Ases")
        try irAlInicio(app)
        app.activate()
        // Sin tocar nada: el campo sigue siendo el mismo.
        esperarTeclado(app, "al volver")
        app.typeText("oría")
        XCTAssertEqual(descripcion(app), "Asesoría")
        tocar(app.buttons["principal"], "Siguiente")
        app.typeText("150")
        try irAlInicio(app)
        app.activate()
        esperarTeclado(app, "al volver, en el precio")
        app.typeText("000")
        esperar(app, "total", dice: "$178.500")
        XCTAssertEqual(precio(app), "150000")
        revisar(app, "11-al-volver")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertLessThanOrEqual(toques, 2)
    }

    func testGuardarEIrAlInicioAlTiro() throws {
        let app = abrir(base: "al-tiro")
        esperarTeclado(app, "al abrir")
        app.typeText("Asesoría")
        tocar(app.buttons["principal"], "Siguiente")
        app.typeText("150000")
        tocar(app.buttons["principal"], "Guardar")
        try irAlInicio(app)
        app.activate()
        esperar(app, "noticia", dice: "Guardado en este iPhone.")

        // Y si muere allá, también está guardado.
        try irAlInicio(app)
        app.terminate()
        app.launch()
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertEqual(descripcion(app), "Asesoría")
        XCTAssertEqual(precio(app), "150.000")
    }

    func testMorirEnSegundoPlanoSinGuardar() throws {
        let app = abrir(base: "muere")
        esperarTeclado(app, "al abrir")
        app.typeText("Asesoría")
        try irAlInicio(app)
        app.terminate()
        app.launch()
        esperar(app, "mensaje", dice: "Todavía no está guardado.")
        XCTAssertEqual(descripcion(app), "Asesoría")
    }

    func testSiAlVolverNoAbreSeReintenta() throws {
        let app = abrir(base: "ocupada")
        esperarTeclado(app, "al abrir")
        app.typeText("Asesoría")
        try irAlInicio(app)
        // Otro tiene la base.
        let otro = try XCTUnwrap(tomarCandado())
        app.activate()
        esperar(app, "mensaje", dice: "No se pudieron abrir tus datos.")
        XCTAssertEqual(descripcion(app), "Asesoría")
        revisar(app, "12-no-abrio-al-volver")
        close(otro)
        tocar(app.buttons["principal"], "Reintentar")
        tocar(app.buttons["principal"], "Siguiente")
        app.typeText("150000")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
    }

    func testCorregirYQuitarElIva() throws {
        let app = abrir(base: "iva")
        esperarTeclado(app, "al abrir")
        app.typeText("Asesoría")
        tocar(app.buttons["principal"], "Siguiente")
        // Sin precio no se guarda, y se dice cuál falta.
        tocar(app.buttons["principal"], "Guardar")
        XCTAssertTrue(app.staticTexts["No quedó guardado. Falta el precio sin IVA."].waitForExistence(timeout: 5))
        esperarTeclado(app, "sigue en el precio")
        revisar(app, "6-falta-el-precio")
        app.typeText("100000")
        tocar(app.buttons["¿Ya incluye IVA? Quitarlo"], "¿Ya incluye IVA? Quitarlo")
        esperar(app, "total", dice: "$100.000")
        XCTAssertEqual(precio(app), "84034")
        revisar(app, "7-iva-quitado")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertEqual(precio(app), "84.034")

        tocar(app.textFields["Qué vendiste"], nil)
        esperarTeclado(app, "al corregir")
        app.typeText(" larga")
        tocar(app.buttons["principal"], "Siguiente")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertTrue(descripcion(app).contains("larga"))
    }

    /// `armar.sh` pone el simulador en oscuro y la corre aparte: pedirlo desde aquí no tuvo efecto.
    func testLetraMasGrandeYOscuro() throws {
        let app = abrir(base: "grande", letra: "UICTContentSizeCategoryAccessibilityXXXL")
        esperarTeclado(app, "al abrir")
        // Primero, que de verdad esté así. En claro da cerca de 0,9; con la letra de siempre, el texto del
        // campo mide unos 25 puntos, y el campo 48.
        let clara = claridad(XCUIScreen.main.screenshot().image)
        XCTAssertLessThan(clara, 0.5, "no quedó en oscuro: claridad \(clara)")
        let alto = app.textFields["Qué vendiste"].frame.height
        XCTAssertGreaterThan(alto, 55, "no quedó con la letra más grande: el campo mide \(alto)")
        app.typeText("Asesoría")
        revisar(app, "8-grande-que-vendiste")
        tocar(app.buttons["principal"], "Siguiente")
        app.typeText("150000")
        esperar(app, "total", dice: "$178.500")
        revisar(app, "9-grande-precio")
        // Un total largo, y uno que no se puede calcular: el campo sigue entero.
        app.typeText("000")
        esperar(app, "total", dice: "$178.500.000")
        revisar(app, "9-grande-total-largo")
        app.typeText("000")
        XCTAssertTrue(
            app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'No se pudo calcular.'"))
                .firstMatch.waitForExistence(timeout: 5))
        revisar(app, "9-grande-no-se-calcula")
        app.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 6))
        esperar(app, "total", dice: "$178.500")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        revisar(app, "10-grande-guardado")
    }

    /// Corregir un precio ya guardado: al final, y después al principio, sin que el cursor se mueva solo.
    func testCorregirElPrecio() throws {
        let app = abrir(base: "corregir")
        esperarTeclado(app, "al abrir")
        app.typeText("Asesoría")
        tocar(app.buttons["principal"], "Siguiente")
        app.typeText("150000")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")

        let campo = app.textFields["Precio sin IVA"]
        tocar(campo, nil)
        esperarTeclado(app, "al corregir")
        esperarQuieta(app)
        XCTAssertEqual(precio(app), "150000")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        app.typeText("0")
        XCTAssertEqual(precio(app), "1500000")
        esperar(app, "total", dice: "$1.785.000")

        // Justo a la izquierda de la primera cifra.
        campo.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
            .withOffset(CGVector(dx: 13, dy: 0)).tap()
        esperarQuieta(app)
        app.typeText("98")
        XCTAssertEqual(precio(app), "981500000")
        tocar(app.buttons["principal"], "Guardar")
        esperar(app, "noticia", dice: "Guardado en este iPhone.")
        XCTAssertEqual(precio(app), "981.500.000")
    }

    /// Lo que Xcode sabe revisar para VoiceOver y para el dedo. No reemplaza oírla.
    func testAccesible() throws {
        let app = abrir(base: "accesible")
        esperarTeclado(app, "al abrir")
        var nuestros: [String] = []
        try app.performAccessibilityAudit(for: [.hitRegion, .sufficientElementDescription, .trait]) { falla in
            guard let cosa = falla.element else {
                nuestros.append("\(falla.compactDescription), sin decir de qué elemento")
                return true
            }
            let caminos = self.caminos(hasta: cosa, en: try app.snapshot())
            let dice = """
                \(falla.compactDescription): tipo \(cosa.elementType.rawValue), nombre «\(cosa.label)», \
                identificador «\(cosa.identifier)», marco \(cosa.frame), dentro de \
                \(caminos.map { $0.map(self.seña).joined(separator: " > ") })
                """
            // De Apple es solo lo que está en su teclado o en otra ventana que la nuestra. Si no se
            // encuentra dónde está, cuenta como nuestro.
            if !caminos.isEmpty, caminos.allSatisfy(self.esDeApple) {
                print("De Apple, se deja pasar: \(dice)")
            } else {
                nuestros.append(dice)
            }
            return true
        }
        XCTAssertTrue(nuestros.isEmpty, nuestros.joined(separator: "\n"))
    }

    /// Desde la app hasta cada elemento con el mismo tipo, nombre y marco.
    private func caminos(
        hasta cosa: XCUIElement, en raiz: any XCUIElementSnapshot
    ) -> [[any XCUIElementSnapshot]] {
        let (tipo, nombre, marco) = (cosa.elementType, cosa.label, cosa.frame)
        func buscar(_ uno: any XCUIElementSnapshot) -> [[any XCUIElementSnapshot]] {
            let esEste = uno.elementType == tipo && uno.label == nombre && uno.frame == marco
            return (esEste ? [[uno]] : []) + uno.children.flatMap(buscar).map { [uno] + $0 }
        }
        return buscar(raiz)
    }

    private func esDeApple(_ camino: [any XCUIElementSnapshot]) -> Bool {
        func tieneFranja(_ uno: any XCUIElementSnapshot) -> Bool {
            uno.identifier == "franja" || uno.children.contains(where: tieneFranja)
        }
        if camino.contains(where: { $0.elementType == .keyboard }) { return true }
        guard let ventana = camino.first(where: { $0.elementType == .window }) else { return false }
        return !tieneFranja(ventana)
    }

    private func seña(_ uno: any XCUIElementSnapshot) -> String {
        "\(uno.elementType.rawValue)«\(uno.identifier.isEmpty ? uno.label : uno.identifier)»"
    }

    // MARK: ayudas

    private var fotos: URL {
        let elegida = ProcessInfo.processInfo.environment["GETFACTURA_FOTOS"]
        return elegida.map { URL(filePath: $0) } ?? FileManager.default.temporaryDirectory
    }

    /// Sin `base` usa la carpeta de verdad de la app, que `armar.sh` deja vacía.
    private func abrir(base: String? = nil, letra: String? = nil) -> XCUIApplication {
        continueAfterFailure = false
        toques = 0
        let app = XCUIApplication()
        if let base {
            self.base = FileManager.default.temporaryDirectory
                .appending(path: "\(base)-\(UUID())/getfactura.db").path(percentEncoded: false)
            app.launchEnvironment["GETFACTURA_BASE"] = self.base
        }
        if let letra { app.launchArguments += ["-UIPreferredContentSizeCategoryName", letra] }
        ultima = app
        app.launch()
        return app
    }

    private func tocar(_ cosa: XCUIElement, _ dice: String?) {
        XCTAssertTrue(cosa.waitForExistence(timeout: 5), "no está \(dice ?? "\(cosa)")")
        if let dice {
            // Es el mismo botón que cambia de nombre: puede tardar un poco.
            let listo = XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "label == %@", dice), object: cosa)
            XCTAssertEqual(
                XCTWaiter.wait(for: [listo], timeout: 5), .completed, "dice «\(cosa.label)» y no «\(dice)»")
        }
        XCTAssertTrue(cosa.isHittable, "no se puede tocar \(cosa.label)")
        XCTAssertGreaterThanOrEqual(cosa.frame.height, 44, "\(cosa.label) es muy bajo")
        cosa.tap()
        toques += 1
    }

    /// El botón de inicio no cuenta: no es de la app. Espera a que suelte el candado: así se sabe que
    /// cerró la base. El simulador ve los mismos archivos que la prueba.
    private func irAlInicio(_ app: XCUIApplication) throws {
        // Si aquí ya estuviera libre, lo de después no diría nada.
        let antes = mirarCandado()
        if let libre = antes.tomado { close(libre) }
        XCTAssertTrue(antes.loTieneLaApp, "abierta, la app tiene que tener el candado: \(antes.dice)")

        XCUIDevice.shared.press(.home)
        let partio = Date()
        var candado = antes
        while Date().timeIntervalSince(partio) < 15 {
            // No `Thread.sleep`: deja parado el hilo por donde llega el cambio de `app.state`.
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
            candado = mirarCandado()
            if let libre = candado.tomado { close(libre) }
            if app.state != .runningForeground, candado.tomado != nil {
                print("Cerró la base a los \(Date().timeIntervalSince(partio)) s. La app: \(dice(app.state)).")
                return
            }
        }
        XCTFail("tras ir al inicio, 15 s después. La app: \(dice(app.state)). Candado: \(candado.dice).")
    }

    /// Se suelta con `close`.
    private func tomarCandado() -> Int32? { mirarCandado().tomado }

    private func mirarCandado() -> (tomado: Int32?, loTieneLaApp: Bool, dice: String) {
        let ruta = base + ".candado"
        let archivo = open(ruta, O_RDWR)
        guard archivo >= 0 else {
            return (nil, false, "no se pudo abrir \(ruta): \(String(cString: strerror(errno)))")
        }
        if flock(archivo, LOCK_EX | LOCK_NB) == 0 { return (archivo, false, "el archivo está, y libre") }
        let error = errno
        close(archivo)
        if error == EWOULDBLOCK { return (nil, true, "el archivo está, y tomado") }
        return (nil, false, "el archivo está, y no se pudo probar: \(String(cString: strerror(error)))")
    }

    private func dice(_ estado: XCUIApplication.State) -> String {
        switch estado {
        case .runningForeground: "a la vista"
        case .runningBackground: "en segundo plano"
        case .runningBackgroundSuspended: "suspendida"
        case .notRunning: "cerrada"
        default: "no se sabe (\(estado.rawValue))"
        }
    }

    private func esperarTeclado(_ app: XCUIApplication, _ cuando: String) {
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "no está el teclado \(cuando)")
    }

    private func pieza(_ app: XCUIApplication, _ nombre: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: nombre).firstMatch
    }

    private func esperar(_ app: XCUIApplication, _ nombre: String, dice texto: String) {
        let una = app.descendants(matching: .any).matching(identifier: nombre)
            .matching(NSPredicate(format: "label CONTAINS %@", texto)).firstMatch
        XCTAssertTrue(
            una.waitForExistence(timeout: 10), "\(nombre) no dice «\(texto)»: \(pieza(app, nombre).label)")
    }

    /// De 0, negro, a 1, blanco: el promedio de una foto achicada.
    private func claridad(_ imagen: UIImage) -> Double {
        let (ancho, alto) = (40, 80)
        guard let foto = imagen.cgImage,
            let lienzo = CGContext(
                data: nil, width: ancho, height: alto, bitsPerComponent: 8, bytesPerRow: ancho,
                space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)
        else { return 1 }
        lienzo.draw(foto, in: CGRect(x: 0, y: 0, width: ancho, height: alto))
        guard let puntos = lienzo.data?.assumingMemoryBound(to: UInt8.self) else { return 1 }
        let suma = (0..<ancho * alto).reduce(0) { $0 + Int(puntos[$1]) }
        return Double(suma) / Double(ancho * alto * 255)
    }

    private func descripcion(_ app: XCUIApplication) -> String {
        app.textFields["Qué vendiste"].value as? String ?? ""
    }

    private func precio(_ app: XCUIApplication) -> String {
        app.textFields["Precio sin IVA"].value as? String ?? ""
    }

    /// Que termine de subir o bajar el teclado: un segundo sin que nada fijo cambie de lugar. Si a los 15
    /// sigue moviéndose, falla.
    private func esperarQuieta(_ app: XCUIApplication) {
        // De una sola mirada: el teclado puede irse entre preguntar si está y pedir su lugar.
        func marcos(_ uno: any XCUIElementSnapshot) -> [CGRect] {
            let esFijo = ["franja", "total", "noticia", "principal"].contains(uno.identifier)
            return (esFijo || uno.elementType == .keyboard ? [uno.frame] : []) + uno.children.flatMap(marcos)
        }
        func lugares() -> [CGRect] { (try? app.snapshot()).map(marcos) ?? [] }
        let fin = Date(timeIntervalSinceNow: 15)
        var (antes, desde) = (lugares(), Date())
        while antes.isEmpty || Date().timeIntervalSince(desde) < 1 {
            if Date() > fin { return XCTFail("la pantalla no se queda quieta: \(antes)") }
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
            let ahora = lugares()
            if ahora != antes { (antes, desde) = (ahora, Date()) }
        }
    }

    /// La foto, y que lo fijo esté entero a la vista: dentro de la pantalla y sobre el teclado.
    private func revisar(_ app: XCUIApplication, _ foto: String) {
        esperarQuieta(app)
        let imagen = XCUIScreen.main.screenshot()
        XCTAssertNoThrow(
            try imagen.pngRepresentation.write(to: fotos.appending(path: "\(foto).png")), "no quedó la foto")

        var visible = app.windows.firstMatch.frame
        let teclado = app.keyboards.firstMatch
        if teclado.exists { visible.size.height = teclado.frame.minY - visible.minY }
        XCTAssertEqual(pieza(app, "franja").label, "Borrador. No es una factura.")
        for nombre in ["franja", "total", "noticia", "principal"] where pieza(app, nombre).exists {
            let marco = pieza(app, nombre).frame
            XCTAssertTrue(visible.contains(marco), "\(foto): \(nombre) queda tapado: \(marco) en \(visible)")
        }
        // El campo donde se escribe, entero entre la franja y lo de abajo.
        guard teclado.exists else { return }
        let campo = app.textFields.matching(NSPredicate(format: "hasKeyboardFocus == true")).firstMatch
        XCTAssertTrue(campo.exists, "\(foto): el teclado está y ningún campo lo tiene")
        let fijos = ["total", "noticia", "principal"].map { pieza(app, $0) }.filter(\.exists)
        let abajo = fijos.map(\.frame.minY).min() ?? visible.maxY
        XCTAssertGreaterThanOrEqual(campo.frame.minY, pieza(app, "franja").frame.maxY, "\(foto): el campo")
        XCTAssertLessThanOrEqual(campo.frame.maxY, abajo, "\(foto): el campo queda tapado abajo")
    }
}
