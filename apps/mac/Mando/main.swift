import AppKit
import Ventana

// La misma app, con alguien que la usa desde afuera mirando fotos. La parte `apps/mac/mando.sh`. Es un
// programa aparte: `getfactura`, el que se entrega, no lo trae.

/// Hace lo que le piden sobre las ventanas de esta app, hasta «fin» o 30 minutos. No pide permisos: los
/// clics y las teclas entran por la cola de la propia app. No usa nada de adentro de getfactura.
@MainActor
final class Mando {
    private let sesion: URL
    /// Lo que salió en la última foto, en la pantalla: ahí se toca.
    private var fotografiado: NSRect?

    init(sesion: URL) { self.sesion = sesion }

    func atender() async {
        while ventanas().isEmpty { await pausa(100) }
        await pausa(1000)
        try? Data().write(to: sesion.appending(path: "listo"))

        let hasta = Date(timeIntervalSinceNow: 30 * 60)
        var numero = 1
        while Date() < hasta {
            // Aparece entera: quien la manda le pone el nombre al final.
            guard let orden = try? String(contentsOf: sesion.appending(path: "orden-\(numero)"), encoding: .utf8)
            else {
                await pausa(50)
                continue
            }
            let respuesta = await hacer(orden, numero)
            try? respuesta.write(
                to: sesion.appending(path: "respuesta-\(numero)"), atomically: true, encoding: .utf8)
            if orden == "fin" { break }
            numero += 1
        }
        // Sin preguntar por lo que no se guardó: la base es de esta sesión.
        exit(0)
    }

    private func hacer(_ orden: String, _ numero: Int) async -> String {
        let partes = orden.split(separator: " ", maxSplits: 1).map(String.init)
        let resto = partes.count > 1 ? partes[1] : ""
        switch partes.first {
        case "foto":
            await pausa(600)
            guard let png = foto(),
                (try? png.write(to: sesion.appending(path: "fotos/\(numero).png"))) != nil
            else { return "mal No se pudo sacar la foto." }
            return "bien fotos/\(numero).png"
        case "tocar":
            let numeros = resto.split(separator: " ").compactMap { Double($0) }
            guard numeros.count == 2 else { return "mal No se entiende." }
            return await tocar(numeros[0], numeros[1])
        case "escribir":
            for letra in resto { await tecla(String(letra), codigo: 0) }
            return "bien"
        case "tecla":
            return await teclaConNombre(resto)
        case "fin":
            return "bien"
        default:
            return "mal No se entiende."
        }
    }

    // MARK: ventanas

    /// Las que se ven, de atrás adelante: una hoja va sobre la suya, y un menú sobre todas.
    private func ventanas() -> [NSWindow] {
        func hondo(_ ventana: NSWindow) -> Int {
            var cuantas = 0
            var madre = ventana.sheetParent
            while let esta = madre {
                cuantas += 1
                madre = esta.sheetParent
            }
            return ventana.level.rawValue * 100 + cuantas
        }
        return NSApp.windows
            .filter { $0.isVisible && $0.alphaValue > 0 && lugar($0).width > 1 && lugar($0).height > 1 }
            .sorted { hondo($0) < hondo($1) }
    }

    /// Lo de adentro, en la pantalla. La barra del título no sale: para cerrar está ⌘W.
    private func lugar(_ ventana: NSWindow) -> NSRect {
        guard let vista = ventana.contentView else { return .zero }
        return ventana.convertToScreen(vista.convert(vista.bounds, to: nil))
    }

    /// Un punto por píxel: lo que se ve en (x, y), contando desde arriba, se toca en (x, y).
    private func foto() -> Data? {
        let todas = ventanas()
        let marco = todas.map { lugar($0) }.reduce(NSRect.null) { $0.union($1) }.integral
        guard !marco.isEmpty,
            let hoja = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: Int(marco.width), pixelsHigh: Int(marco.height),
                bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
            let lienzo = NSGraphicsContext(bitmapImageRep: hoja)
        else { return nil }
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        NSGraphicsContext.current = lienzo
        lienzo.imageInterpolation = .high
        NSColor.gray.setFill()
        NSRect(origin: .zero, size: marco.size).fill()
        for ventana in todas {
            guard let vista = ventana.contentView else { continue }
            vista.layoutSubtreeIfNeeded()
            guard let dibujo = vista.bitmapImageRepForCachingDisplay(in: vista.bounds) else { return nil }
            vista.cacheDisplay(in: vista.bounds, to: dibujo)
            let aqui = lugar(ventana).offsetBy(dx: -marco.minX, dy: -marco.minY)
            // El fondo de una hoja lo pinta su ventana, no la vista.
            vista.effectiveAppearance.performAsCurrentDrawingAppearance {
                NSColor.windowBackgroundColor.setFill()
                aqui.fill()
            }
            _ = dibujo.draw(
                in: aqui, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
        }
        lienzo.flushGraphics()
        fotografiado = marco
        return hoja.representation(using: .png, properties: [:])
    }

    // MARK: clics y teclas

    private func tocar(_ x: Double, _ y: Double) async -> String {
        guard let fotografiado else { return "mal Primero hay que sacar una foto." }
        let punto = NSPoint(x: fotografiado.minX + x, y: fotografiado.maxY - y)
        guard let ventana = ventanas().last(where: { NSMouseInRect(punto, lugar($0), false) }) else {
            return "mal Ahí no hay ventana."
        }
        // Con una hoja encima, a la de abajo no le llega nada: como a una persona.
        guard ventana.attachedSheet == nil else { return "bien" }
        for tipo in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            guard
                let evento = NSEvent.mouseEvent(
                    with: tipo, location: ventana.convertPoint(fromScreen: punto), modifierFlags: [],
                    timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: ventana.windowNumber,
                    context: nil, eventNumber: 0, clickCount: 1, pressure: tipo == .leftMouseDown ? 1 : 0)
            else { return "mal No se pudo tocar." }
            // Por la cola: un menú o un botón esperan ahí mismo a que se suelte, y esto no se detiene.
            NSApp.postEvent(evento, atStart: false)
        }
        await pausa(200)
        return "bien"
    }

    private func teclaConNombre(_ nombre: String) async -> String {
        let flecha: NSEvent.ModifierFlags = [.function, .numericPad]
        func flechaDe(_ codigo: Int) -> String { UnicodeScalar(codigo).map { String(Character($0)) } ?? "" }
        switch nombre {
        case "enter": await tecla("\r", codigo: 36)
        case "tab": await tecla("\t", codigo: 48)
        case "mayus-tab": await tecla("\u{19}", codigo: 48, .shift)
        case "esc": await tecla("\u{1b}", codigo: 53)
        case "espacio": await tecla(" ", codigo: 49)
        case "borrar": await tecla("\u{7f}", codigo: 51)
        case "arriba": await tecla(flechaDe(NSUpArrowFunctionKey), codigo: 126, flecha)
        case "abajo": await tecla(flechaDe(NSDownArrowFunctionKey), codigo: 125, flecha)
        case "izquierda": await tecla(flechaDe(NSLeftArrowFunctionKey), codigo: 123, flecha)
        case "derecha": await tecla(flechaDe(NSRightArrowFunctionKey), codigo: 124, flecha)
        default:
            guard nombre.hasPrefix("cmd-"), nombre.count == 5, let letra = nombre.last,
                letra.lowercased() != "p"
            else {
                return "mal No existe esa tecla."
            }
            await tecla(String(letra), codigo: 0, .command)
        }
        await pausa(200)
        return "bien"
    }

    /// Como `Recorrido.tecla`: con la ventana adelante, por la cola, igual que una de verdad. Atrás, macOS
    /// no la reparte: se le entrega a la ventana.
    private func tecla(_ texto: String, codigo: UInt16, _ con: NSEvent.ModifierFlags = []) async {
        guard let destino = NSApp.keyWindow ?? ventanas().last else { return }
        for tipo in [NSEvent.EventType.keyDown, .keyUp] {
            // Si la tecla cerró la ventana, ya no hay a quién soltársela.
            if tipo == .keyUp, !destino.isVisible { break }
            guard
                let evento = NSEvent.keyEvent(
                    with: tipo, location: .zero, modifierFlags: con,
                    timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: destino.windowNumber,
                    context: nil, characters: texto, charactersIgnoringModifiers: texto, isARepeat: false,
                    keyCode: codigo)
            else { return }
            if destino.isKeyWindow {
                NSApp.postEvent(evento, atStart: false)
            } else {
                // Fuera de esta tarea: si la tecla abre un menú, no la deja detenida. Sigue en el hilo
                // principal, y nadie más usa este evento.
                nonisolated(unsafe) let suelto = evento
                RunLoop.main.perform(inModes: [.common]) {
                    MainActor.assumeIsolated {
                        if tipo == .keyDown {
                            if destino.performKeyEquivalent(with: suelto) { return }
                            if con.contains(.command) {
                                _ = NSApp.mainMenu?.performKeyEquivalent(with: suelto)
                                return
                            }
                        }
                        destino.sendEvent(suelto)
                    }
                }
            }
            await pausa(20)
        }
    }

    private func pausa(_ milisegundos: Int) async {
        try? await Task.sleep(for: .milliseconds(milisegundos))
    }
}

let entorno = ProcessInfo.processInfo.environment
guard let ruta = entorno["GETFACTURA_MANDO"], entorno["GETFACTURA_BASE"]?.isEmpty == false else {
    FileHandle.standardError.write(Data("Esto lo parte apps/mac/mando.sh.\n".utf8))
    exit(1)
}
/// El Mac es de otros: en este programa nada sale de la carpeta de la sesión, ni aparece un panel del
/// sistema. Imprimir y mostrar en el Finder no hacen nada, y el tamaño de la letra no queda anotado.
/// «Respaldar…» guarda en `respaldos`, dentro de la sesión, y «Recuperar…» toma el último de ahí.
@MainActor
func encerrar(en sesion: URL) {
    // Se anula en la clase del objeto que da macOS, que puede ser otra, derivada de la pública y con su
    // propia versión: anular solo en `NSPrintOperation` no detuvo el panel. Cuál era queda en el registro.
    func anular(_ objeto: AnyObject, _ orden: String, _ nueva: AnyObject) {
        let cual = NSSelectorFromString(orden)
        guard let clase = object_getClass(objeto), let metodo = class_getInstanceMethod(clase, cual) else {
            decir("macOS ya no tiene \(orden): el mando no parte.")
            exit(1)
        }
        class_replaceMethod(clase, cual, imp_implementationWithBlock(nueva), method_getTypeEncoding(metodo))
        decir("Anulado: \(NSStringFromClass(clase)) \(orden)")
    }
    func decir(_ texto: String) { FileHandle.standardError.write(Data((texto + "\n").utf8)) }

    let respaldos = sesion.appending(path: "respaldos", directoryHint: .isDirectory)
    guard (try? FileManager.default.createDirectory(at: respaldos, withIntermediateDirectories: true)) != nil
    else {
        decir("No se pudo crear \(respaldos.path): el mando no parte.")
        exit(1)
    }
    // Los nombres llevan la fecha y la hora: el último es el más nuevo.
    func ultimo() -> URL? {
        let nombres = (try? FileManager.default.contentsOfDirectory(atPath: respaldos.path)) ?? []
        return nombres.filter { $0.hasSuffix(".db") }.max().map { respaldos.appending(path: $0) }
    }

    _ = NSApplication.shared
    typealias Imprimir = @convention(block) (
        AnyObject, AnyObject?, AnyObject?, OpaquePointer?, UnsafeMutableRawPointer?
    ) -> Void
    let imprimir: Imprimir = { _, _, _, _, _ in }
    anular(
        NSPrintOperation(view: NSView(), printInfo: NSPrintInfo()),
        "runOperationModalForWindow:delegate:didRunSelector:contextInfo:",
        unsafeBitCast(imprimir, to: AnyObject.self))

    typealias Mostrar = @convention(block) (AnyObject, AnyObject?) -> Void
    let mostrar: Mostrar = { _, _ in }
    anular(NSWorkspace.shared, "activateFileViewerSelectingURLs:", unsafeBitCast(mostrar, to: AnyObject.self))

    typealias Anotar = @convention(block) (AnyObject, Int, AnyObject?) -> Void
    let anotar: Anotar = { _, _, _ in }
    anular(UserDefaults.standard, "setInteger:forKey:", unsafeBitCast(anotar, to: AnyObject.self))

    // El panel no se abre: contesta al tiro, como si la persona ya hubiera elegido.
    typealias Elegir = @convention(block) (AnyObject, AnyObject?, @convention(block) (Int) -> Void) -> Void
    typealias Elegido = @convention(block) (AnyObject) -> NSURL?
    let guardar: Elegir = { _, _, contestar in contestar(NSApplication.ModalResponse.OK.rawValue) }
    let guardado: Elegido = { panel in
        guard let nombre = (panel as? NSSavePanel)?.nameFieldStringValue else { return nil }
        // Solo el nombre: nunca otra carpeta.
        return respaldos.appending(path: (nombre as NSString).lastPathComponent) as NSURL
    }
    let abrir: Elegir = { _, _, contestar in
        let respuesta: NSApplication.ModalResponse = ultimo() == nil ? .cancel : .OK
        contestar(respuesta.rawValue)
    }
    let abierto: Elegido = { _ in ultimo() as NSURL? }
    let elegir = "beginSheetModalForWindow:completionHandler:"
    let panelDeGuardar = NSSavePanel()
    anular(panelDeGuardar, elegir, unsafeBitCast(guardar, to: AnyObject.self))
    anular(panelDeGuardar, "URL", unsafeBitCast(guardado, to: AnyObject.self))
    let panelDeAbrir = NSOpenPanel()
    anular(panelDeAbrir, elegir, unsafeBitCast(abrir, to: AnyObject.self))
    anular(panelDeAbrir, "URL", unsafeBitCast(abierto, to: AnyObject.self))
}

// Un programa parte en el hilo principal, pero en Swift 5 lo de aquí arriba no lo da por sabido.
MainActor.assumeIsolated {
    let sesion = URL(filePath: ruta, directoryHint: .isDirectory)
    encerrar(en: sesion)
    let mando = Mando(sesion: sesion)
    Task { await mando.atender() }
    partir()
}
