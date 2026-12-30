import AppKit
import Comun
import SwiftUI

/// Lo único que llama `main.swift`.
@MainActor
public func partir() {
    // Si no, una falla interna podría cerrar la app cuando ya nadie lee su salida de errores.
    signal(SIGPIPE, SIG_IGN)
    let app = NSApplication.shared
    let delegado = Delegado(ensayo: Ensayo(CommandLine.arguments))
    app.delegate = delegado
    app.setActivationPolicy(.regular)
    // `delegate` no lo retiene: tiene que vivir mientras la app corre.
    withExtendedLifetime(delegado) { app.run() }
}

@MainActor
private final class Delegado: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    private let ensayo: Ensayo?
    private let letra: Letra
    private let foco = FocoAlCerrar()
    private lazy var siempre = Puesto(
        app: EstadoApp(puente: Puente(), ruta: rutaDeLaBase()), letra: letra)
    /// La ventana de «Probar documentos», mientras está abierta.
    private var prueba: Puesto?
    /// Su base se está cerrando: hasta que termina no se puede abrir otra vez.
    private var cerrandoPrueba: Task<Void, Never>?
    /// La última ventana que estuvo adelante.
    private weak var ultimo: Puesto?

    init(ensayo: Ensayo?) {
        self.ensayo = ensayo
        letra = Letra(memoria: ensayo == nil ? UserDefaults.standard : nil)
    }

    /// El de la ventana de adelante. Una hoja es de la suya.
    private var actual: Puesto {
        var adelante = NSApp.keyWindow ?? NSApp.mainWindow
        while let suya = adelante?.sheetParent { adelante = suya }
        guard let prueba else { return siempre }
        return (adelante.map { $0 === prueba.ventana } ?? (ultimo === prueba)) ? prueba : siempre
    }
    private var app: EstadoApp { actual.app }
    private var ventana: NSWindow { actual.ventana }

    func applicationDidFinishLaunching(_ aviso: Notification) {
        if case .capturas(let carpeta) = ensayo {
            Task { await sacarCapturas(en: carpeta) }
            return
        }
        if case .sembrarGrande = ensayo {
            Task {
                do { try await BaseGrande.sembrar(en: rutaDeLaBase()) } catch {
                    fallar("No se pudo armar la base grande: \(error)")
                }
                exit(0)
            }
            return
        }
        NSApp.mainMenu = menu()
        siempre.alCerrarVentana = { NSApp.terminate(nil) }
        // Con la de prueba abierta, cerrar esta sale de la app: antes se pregunta por las dos.
        siempre.alPedirCerrar = { [weak self] in
            guard self?.prueba != nil else { return true }
            NSApp.terminate(nil)
            return false
        }
        conectar(siempre)
        let (app, ventana) = (siempre.app, siempre.ventana)
        ventana.center()
        ventana.makeKeyAndOrderFront(nil)
        NSApp.activate()
        Task {
            if case .recorrer(let parte, _) = ensayo { await parte.sembrar(en: rutaDeLaBase()) }
            await app.iniciar()
            switch ensayo {
            case .medir(let partida): await medir(app.primero, ventana, desde: partida)
            case .recorrer(let parte, let carpeta) where parte.esDeDocumentos:
                await recorrerDocumentos(parte, carpeta)
            case .recorrer(let parte, let carpeta):
                await Recorrido(parte, app, letra, ventana, carpeta).hacer()
            case .medirGrande(let partida):
                await Rapidez(app: app, ventana: ventana, partida: partida).medir()
            case .capturas, .sembrarGrande, nil: break
            }
        }
    }

    private func conectar(_ puesto: Puesto) {
        puesto.alPasarAdelante = { [weak self] este in self?.ultimo = este }
        puesto.alArrepentirse = { [weak self] in self?.olvidarQueSeSalia() }
    }

    /// Siguió escribiendo en una ventana: lo que se decidió en la otra ya no vale.
    private func olvidarQueSeSalia() {
        siempre.puedeSalir = false
        prueba?.puedeSalir = false
    }

    // MARK: «Probar documentos»

    @objc private func probarDocumentos() {
        if let prueba {
            prueba.ventana.makeKeyAndOrderFront(nil)
            return
        }
        let estado = EstadoPrueba(ruta: rutaDeLaBaseDePrueba(), llavero: llaveroDeLaBaseDePrueba())
        let puesto = Puesto(app: estado.app, prueba: estado, letra: letra)
        puesto.alCerrarVentana = { [weak puesto] in puesto?.ventana.close() }
        puesto.alIrse = { [weak self] in
            self?.prueba = nil
            self?.cerrandoPrueba = Task { await estado.app.puente.cerrar() }
        }
        conectar(puesto)
        prueba = puesto
        ultimo = puesto
        let otra = siempre.ventana.frame
        puesto.ventana.setFrameTopLeftPoint(NSPoint(x: otra.minX + 40, y: otra.maxY - 40))
        puesto.ventana.makeKeyAndOrderFront(nil)
        Task { [cerrandoPrueba] in
            await cerrandoPrueba?.value
            await estado.iniciar()
        }
    }

    /// La abre desde el menú, como la persona. La segunda vez le falta el testigo: tiene que pausar.
    private func recorrerDocumentos(_ parte: Recorrido.Parte, _ carpeta: URL) async {
        let deSiempre = Recorrido(parte, siempre.app, letra, siempre.ventana, carpeta)
        // Fijo: si no, las fotos salen como esté el Mac.
        NSApp.appearance = NSAppearance(named: parte == .documentosOscuro ? .darkAqua : .aqua)
        if parte == .documentosGrande { while letra.paso + 1 < Letra.escalas.count { letra.agrandar() } }
        for vez in 1...2 {
            await deSiempre.elegirEnElMenu("Probar documentos")
            guard let puesto = prueba, let estado = puesto.prueba else {
                deSiempre.noPaso("se abre la ventana de prueba")
            }
            let suyo = Recorrido(parte, puesto.app, letra, puesto.ventana, carpeta, prueba: estado)
            if vez == 1 { await suyo.hacer() } else { await suyo.pausa() }
            await suyo.tecla("w", codigo: 13, .command)
            await deSiempre.esperar("⌘W cierra solo la de prueba") {
                self.prueba == nil && !puesto.ventana.isVisible && siempre.ventana.isVisible
            }
            await cerrandoPrueba?.value
            if vez == 1 {
                do {
                    try FileManager.default.removeItem(atPath: rutaDeLaBaseDePrueba() + ".testigo")
                } catch { fallar("No se pudo quitar el testigo: \(error)") }
            }
        }
        // `armar.sh` mira esta foto: si la app se cierra antes, no está.
        await deSiempre.foto("\(deSiempre.nombreDeFoto)-9-la-de-siempre")
        print("Documentos: de punta a punta con teclas.")
        fflush(nil)
        exit(0)
    }

    // MARK: salir

    // Cerrar la ventana y salir preguntan lo mismo: nada escrito se pierde callado.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        for puesto in [prueba, siempre].compactMap({ $0 }) {
            guard puesto.sePuedeCerrar(despues: { NSApp.terminate(nil) }) else {
                // Hay que esperar: la próxima vez se pregunta todo de nuevo.
                if !puesto.preguntando { olvidarQueSeSalia() }
                return .terminateCancel
            }
        }
        return .terminateNow
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        // Las capturas guardan una ventana y muestran otra.
        if case .capturas = ensayo { return false }
        return true
    }

    // MARK: menú

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        let libre = ventana.attachedSheet == nil
        // La vista previa es una hoja, y desde ella se imprime. Con el panel ya abierto, no.
        let enPrevia = app.previa != nil && ventana.attachedSheet?.attachedSheet == nil
        let enFicha = actual.prueba?.documento != nil && ventana.attachedSheet?.attachedSheet == nil
        if item.action == #selector(cambiarIva) { item.state = app.ivaQuitado ? .on : .off }
        if item.action == #selector(hacerNota) {
            // El mismo nombre que el botón de la ficha.
            let solo = actual.prueba?.documento?.documento.soloSeCorrige == true
            item.title = solo ? VistaDocumento.soloCorregir : VistaDocumento.nota
        }
        if item.action == #selector(cambiarExento) { item.state = app.exento == true ? .on : .off }
        return switch item.action {
        case #selector(guardar), #selector(cerrar): libre
        case #selector(nuevo): libre && app.sePuedeHacerOtro
        case #selector(volver): libre && app.editor != nil
        case #selector(misDatos): libre && app.sePuedenVerMisDatos
        case #selector(verPrevia): libre && app.sePuedeVerPrevia
        case #selector(pedirImprimir): (libre || enPrevia) && app.sePuedeImprimir
        case #selector(respaldar): libre && app.sePuedeRespaldar
        case #selector(recuperar): libre && app.sePuedeRecuperar
        case #selector(mostrarLoAnterior): app.copiaAnterior != nil
        case #selector(descartar): libre && app.editor?.sePuedeDescartar == true
        case #selector(completar): libre && app.editor?.sePuedeCompletar == true
        case #selector(cambiarIva): libre && (app.ivaQuitado || app.sePuedeQuitarIva)
        case #selector(cambiarExento): libre && app.exento != nil
        case #selector(verCliente): libre && app.sePuedeVerElCliente
        case #selector(hacerDocumento): libre && actual.prueba?.sePuedeHacer == true
        case #selector(verDocumentos): libre && actual.prueba?.sePuedenVerDocumentos == true
        // La ficha es una hoja, y desde ella se trabaja. Con el panel ya abierto, no.
        case #selector(hacerNota):
            enFicha && actual.prueba?.documento?.sePuedeCorregir == true && actual.prueba?.pausa == nil
        case #selector(guardarPdf): enFicha && actual.prueba?.documento?.pdf != nil
        case #selector(guardarXml): enFicha
        case #selector(crearCliente): libre && app.sePuedeCrearCliente
        default: true
        }
    }

    // Con dos ventanas, la de adelante puede cambiar: se toma antes de esperar.
    @objc private func guardar() {
        let app = self.app
        Task { await app.guardar() }
    }
    /// Con una hoja abierta, `terminate` no pregunta nada: si algo demora, se elige antes.
    @objc private func salir() { if !actual.hayQueElegir() { NSApp.terminate(nil) } }
    @objc private func cerrar() { ventana.performClose(nil) }
    @objc private func nuevo() { app.hacerOtro() }
    @objc private func volver() { app.ir(a: .lista) }
    @objc private func misDatos() { app.misDatos() }
    @objc private func verPrevia() {
        let app = self.app
        Task { await app.verPrevia() }
    }
    @objc private func pedirImprimir() {
        let app = self.app
        Task { await app.imprimir() }
    }
    @objc private func respaldar() {
        let (app, ventana) = (self.app, self.ventana)
        let panel = panelDeRespaldo(sinGuardar: app.sinGuardar)
        Task {
            guard await panel.beginSheetModal(for: ventana) == .OK, let archivo = panel.url else {
                return
            }
            await app.respaldar(en: archivo)
        }
    }
    @objc private func recuperar() { app.pedirRecuperar() }
    @objc private func mostrarLoAnterior() {
        guard let copia = app.copiaAnterior else { return }
        NSWorkspace.shared.activateFileViewerSelecting(FinDeRecuperar.partes(de: copia))
    }
    @objc private func hacerDocumento() {
        guard let prueba = actual.prueba else { return }
        Task { await prueba.pedirDocumento() }
    }
    @objc private func verDocumentos() { actual.prueba?.verDocumentos() }
    @objc private func hacerNota() { actual.prueba?.hacerNota() }
    @objc private func guardarPdf() { actual.prueba?.guardarPdf() }
    @objc private func guardarXml() {
        guard let prueba = actual.prueba else { return }
        Task { await prueba.guardarXml() }
    }
    @objc private func descartar() { app.porDescartar = app.editor }
    @objc private func completar() {
        guard let editor = app.editor else { return }
        Task { await editor.completar() }
    }
    @objc private func cambiarIva() { app.cambiarIva() }
    @objc private func cambiarExento() { app.cambiarExento() }
    @objc private func verCliente() { app.verCliente() }
    @objc private func crearCliente() { app.crearCliente() }
    @objc private func agrandar() { letra.agrandar() }
    @objc private func achicar() { letra.achicar() }
    @objc private func normal() { letra.normal() }

    private func accion(_ titulo: String, _ que: Selector, _ tecla: String) -> NSMenuItem {
        let accion = NSMenuItem(title: titulo, action: que, keyEquivalent: tecla)
        accion.target = self
        return accion
    }

    /// Sin menú no funcionan ⌘C, ⌘V ni ⌘Q.
    private func menu() -> NSMenu {
        // En muchos teclados «+» pide mayúscula: ⌘= hace lo mismo, sin salir en el menú.
        let agrandarSinMayuscula = accion("Agrandar la letra", #selector(Delegado.agrandar), "=")
        agrandarSinMayuscula.isHidden = true
        agrandarSinMayuscula.allowsKeyEquivalentWhenHidden = true
        let rehacer = NSMenuItem(title: "Rehacer", action: Selector(("redo:")), keyEquivalent: "z")
        rehacer.keyEquivalentModifierMask = [.command, .shift]
        let menus: [(String, [NSMenuItem])] = [
            ("getfactura", [
                accion("Salir de getfactura", #selector(Delegado.salir), "q")
            ]),
            ("Archivo", [
                accion("Borrador nuevo", #selector(Delegado.nuevo), "n"),
                accion("Volver a la lista", #selector(Delegado.volver), "l"),
                .separator(),
                accion("Mis datos…", #selector(Delegado.misDatos), "d"),
                accion("Datos del cliente…", #selector(Delegado.verCliente), "i"),
                accion("Crear cliente…", #selector(Delegado.crearCliente), "k"),
                .separator(),
                accion("Guardar borrador", #selector(Delegado.guardar), "s"),
                accion("Vista previa…", #selector(Delegado.verPrevia), "y"),
                accion(VistaPrevia.imprimir, #selector(Delegado.pedirImprimir), "p"),
                accion("Marcar como completo", #selector(Delegado.completar), "t"),
                accion("Descartar…", #selector(Delegado.descartar), ""),
                .separator(),
                accion("Respaldar…", #selector(Delegado.respaldar), ""),
                accion("Recuperar un respaldo…", #selector(Delegado.recuperar), ""),
                accion(
                    "Mostrar lo que tenía antes de recuperar", #selector(Delegado.mostrarLoAnterior), ""),
                .separator(),
                accion("Cerrar", #selector(Delegado.cerrar), "w"),
            ]),
            ("Prueba", [
                accion("Probar documentos", #selector(Delegado.probarDocumentos), ""),
                .separator(),
                accion("\(VistaEditor.hacerDocumento)…", #selector(Delegado.hacerDocumento), "r"),
                accion(VistaDocumentos.titulo, #selector(Delegado.verDocumentos), "o"),
                accion(VistaDocumento.nota, #selector(Delegado.hacerNota), "u"),
                accion(VistaDocumento.guardarPdf, #selector(Delegado.guardarPdf), ""),
                accion(VistaDocumento.guardarXml, #selector(Delegado.guardarXml), ""),
            ]),
            ("Edición", [
                NSMenuItem(title: "Deshacer", action: Selector(("undo:")), keyEquivalent: "z"),
                rehacer,
                NSMenuItem(title: "Cortar", action: #selector(NSText.cut(_:)), keyEquivalent: "x"),
                NSMenuItem(title: "Copiar", action: #selector(NSText.copy(_:)), keyEquivalent: "c"),
                NSMenuItem(title: "Pegar", action: #selector(NSText.paste(_:)), keyEquivalent: "v"),
                NSMenuItem(
                    title: "Seleccionar todo", action: #selector(NSText.selectAll(_:)),
                    keyEquivalent: "a"),
                .separator(),
                accion("El precio ya incluye IVA", #selector(Delegado.cambiarIva), "e"),
                accion(SinIvaExento.nombre, #selector(Delegado.cambiarExento), "j"),
            ]),
            ("Visualización", [
                accion("Agrandar la letra", #selector(Delegado.agrandar), "+"),
                agrandarSinMayuscula,
                accion("Achicar la letra", #selector(Delegado.achicar), "-"),
                accion("Letra normal", #selector(Delegado.normal), "0"),
            ]),
        ]
        let barra = NSMenu()
        for (titulo, acciones) in menus {
            let menu = NSMenu(title: titulo)
            for accion in acciones { menu.addItem(accion) }
            let lugar = NSMenuItem()
            lugar.submenu = menu
            barra.addItem(lugar)
        }
        return barra
    }
}

@MainActor
func crearVentana(_ app: EstadoApp, _ letra: Letra, prueba: EstadoPrueba? = nil) -> NSWindow {
    // El primer borrador no se estira: mide siempre lo que necesita.
    let ventana = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 440, height: 360),
        styleMask: [.titled, .closable, .miniaturizable],
        backing: .buffered,
        defer: false
    )
    ventana.title = "getfactura: borradores"
    ventana.isReleasedWhenClosed = false
    if let prueba {
        ventana.title = "getfactura: PRUEBA"
        let vista = NSHostingView(rootView: VistaPrueba(prueba: prueba, letra: letra))
        vista.sizingOptions = []
        ventana.contentView = vista
        estirar(ventana, letra)
        return ventana
    }
    let vista = NSHostingView(
        rootView: VistaApp(
            app: app, letra: letra,
            alMedir: { [weak ventana] medida in
                // Después de este dibujo: cambiar la ventana a la mitad lo haría empezar de nuevo.
                guard let ventana else { return }
                Task {
                    guard app.enPrimero else { return }
                    // Al recuperar se puede volver aquí desde la lista, que sí se estira.
                    ventana.styleMask.remove(.resizable)
                    ventana.contentMinSize = .zero
                    ajustar(ventana, a: medida)
                }
            },
            alEntrar: { [weak ventana] in
                guard let ventana else { return }
                Task { estirar(ventana, letra) }
            }))
    // El tamaño lo ponen `ajustar` y la persona, y nadie más.
    vista.sizingOptions = []
    ventana.contentView = vista
    return ventana
}

/// La lista y el borrador completo piden más lugar, y la persona elige cuánto.
@MainActor
private func estirar(_ ventana: NSWindow, _ letra: Letra) {
    guard !ventana.styleMask.contains(.resizable) else { return }
    ventana.styleMask.insert(.resizable)
    ventana.contentMinSize = NSSize(width: 480, height: 420)
    let veces = min(letra.escala, 1.5)
    ajustar(ventana, a: CGSize(width: 640 * veces, height: 640 * veces))
}

/// Le da a la ventana ese tamaño, con la barra de título quieta y sin salirse de la pantalla.
@MainActor
private func ajustar(_ ventana: NSWindow, a medida: CGSize) {
    guard medida.height > 0 else { return }
    var marco = ventana.frameRect(forContentRect: NSRect(origin: .zero, size: medida))
    let pantalla = (ventana.screen ?? NSScreen.main)?.visibleFrame
    if let pantalla {
        marco.size.height = min(marco.height, pantalla.height)
        marco.size.width = min(marco.width, pantalla.width)
    }
    marco.origin = NSPoint(x: ventana.frame.minX, y: ventana.frame.maxY - marco.height)
    if let pantalla {
        marco.origin.y = max(marco.minY, pantalla.minY)
        marco.origin.x = max(min(marco.minX, pantalla.maxX - marco.width), pantalla.minX)
    }
    if marco != ventana.frame { ventana.setFrame(marco, display: true) }
}
