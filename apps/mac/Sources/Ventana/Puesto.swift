import AppKit
import Comun

/// Una ventana de la app, con lo suyo: la de siempre o la de «Probar documentos». Pregunta antes de
/// perder algo y muestra los paneles del sistema.
@MainActor
final class Puesto: NSObject, NSWindowDelegate {
    let app: EstadoApp
    /// `nil` en la de siempre.
    let prueba: EstadoPrueba?
    let ventana: NSWindow
    private(set) var preguntando = false
    /// Ya decidió qué pasa con lo que no guardó.
    var puedeSalir = false

    /// Cierra esta ventana. En la de siempre, sale de la app.
    var alCerrarVentana: @MainActor () -> Void = {}
    /// `false`: de cerrarla se encarga otro.
    var alPedirCerrar: @MainActor () -> Bool = { true }
    var alIrse: @MainActor () -> Void = {}
    var alPasarAdelante: @MainActor (Puesto) -> Void = { _ in }
    var alArrepentirse: @MainActor () -> Void = {}

    init(app: EstadoApp, prueba: EstadoPrueba? = nil, letra: Letra) {
        self.app = app
        self.prueba = prueba
        ventana = crearVentana(app, letra, prueba: prueba)
        super.init()
        ventana.delegate = self
        app.alCerrar = { [weak self] in self?.cerrar() }
        app.alImprimir = { [weak self] documento in self?.imprimir(documento) }
        app.alPreguntar = { [weak self] destino in self?.preguntar(antesDe: destino) }
        app.alElegirRespaldo = { [weak self] in self?.elegirRespaldo() }
        prueba?.alElegirDonde = { [weak self] in self?.guardar($1, de: $0) }
    }

    private func cerrar() {
        // Con una hoja abierta, macOS no deja salir ni pregunta aquí. El cartel también es una.
        var hoja = app.cerrarYa ? ventana.attachedSheet : nil
        while let esta = hoja {
            esta.preventsApplicationTerminationWhenModal = false
            hoja = esta.attachedSheet
        }
        // En la de siempre, salir ya pregunta.
        guard prueba != nil else { return alCerrarVentana() }
        if sePuedeCerrar(despues: alCerrarVentana) { alCerrarVentana() }
    }

    func windowShouldClose(_ ventana: NSWindow) -> Bool {
        alPedirCerrar() && sePuedeCerrar(despues: alCerrarVentana)
    }

    func windowDidBecomeKey(_ aviso: Notification) { alPasarAdelante(self) }

    /// Un turno después: quien lo atiende suelta este puesto.
    func windowWillClose(_ aviso: Notification) { Task { alIrse() } }

    /// `false` si hay que esperar o si se le preguntó. `despues` corre cuando ya contestó que sí.
    func sePuedeCerrar(despues: @escaping @MainActor () -> Void) -> Bool {
        if app.cerrarYa { return true }
        if hayQueElegir() || app.cerrarEspera() { return false }
        if puedeSalir || !app.sinGuardar { return true }
        preguntar(antesDe: .cerrar, despues: despues)
        return false
    }

    /// Algo demora: que elija sabiendo qué arriesga. Si ya hay una pregunta abajo, se responde esa.
    func hayQueElegir() -> Bool { !puedeSalir && (preguntando || app.cerrarPideElegir()) }

    private func preguntar(
        antesDe destino: EstadoApp.Destino, despues: @escaping @MainActor () -> Void = {}
    ) {
        guard !preguntando else { return }
        // Con una hoja abierta, primero se decide ahí.
        guard ventana.attachedSheet == nil else {
            NSSound.beep()
            return
        }
        preguntando = true
        ventana.makeKeyAndOrderFront(nil)
        let cierra = destino == .cerrar
        let recupera = destino == .recuperar
        let pregunta = NSAlert()
        pregunta.messageText = "Hay cambios sin guardar"
        pregunta.informativeText = "Si \(cierra ? "cierras" : recupera ? "recuperas un respaldo" : "sales") sin guardar, se pierden."
        if app.espera?.esGuardar == true {
            pregunta.messageText = "Todavía se está guardando"
            pregunta.informativeText = "No se sabe si queda guardado. Si no esperas, revísalo después: lo que escribiste mientras tanto se pierde."
        }
        let guardar = pregunta.addButton(
            withTitle: cierra ? "Guardar y cerrar" : recupera ? "Guardar y seguir" : "Guardar y salir")
        pregunta.addButton(withTitle: "Seguir escribiendo").keyEquivalent = "\u{1b}"
        let perder = pregunta.addButton(
            withTitle: cierra ? "Cerrar sin guardar" : recupera ? "Seguir sin guardar" : "Salir sin guardar")
        perder.hasDestructiveAction = true
        // ⌘D, como en las demás apps de Mac.
        perder.keyEquivalent = "d"
        perder.keyEquivalentModifierMask = .command
        // Al cambiar los otros atajos, macOS deja al primero sin el suyo: se pone al final.
        guardar.keyEquivalent = "\r"
        Task {
            let respuesta = await pregunta.beginSheetModal(for: ventana)
            preguntando = false
            let sigue =
                switch respuesta {
                case .alertFirstButtonReturn: await app.guardar()
                case .alertThirdButtonReturn: true
                default: false
                }
            // Si no se pudo guardar, todo sigue abierto y dice por qué.
            guard sigue else { return alArrepentirse() }
            if cierra {
                puedeSalir = true
                despues()
            } else {
                app.hacer(destino)
            }
        }
    }

    /// El panel del sistema, que también guarda como PDF.
    private func imprimir(_ documento: Documento) {
        // Si está la vista previa, el panel baja desde ella.
        let donde = ventana.attachedSheet ?? ventana
        guard donde.attachedSheet == nil else { return }
        let operacion = operacionDeImprimir(documento)
        operacion.printPanel.options = [
            .showsCopies, .showsPageRange, .showsPaperSize, .showsOrientation, .showsPreview,
        ]
        operacion.runModal(for: donde, delegate: nil, didRun: nil, contextInfo: nil)
    }

    /// El PDF o el XML de un documento de prueba, con el nombre que le puso el motor.
    private func guardar(_ archivo: ArchivoDelDocumento, de documento: EstadoDocumento) {
        let donde = ventana.attachedSheet ?? ventana
        guard donde.attachedSheet == nil else { return }
        let panel = NSSavePanel()
        panel.nameFieldLabel = "Nombre:"
        panel.nameFieldStringValue = archivo.nombre
        panel.canCreateDirectories = true
        panel.message = "Es un documento de prueba: no vale."
        Task {
            guard await panel.beginSheetModal(for: donde) == .OK, let lugar = panel.url else { return }
            documento.guardar(archivo, en: lugar)
        }
    }

    private func elegirRespaldo() {
        let panel = panelDeRecuperar()
        Task {
            guard await panel.beginSheetModal(for: ventana) == .OK, let archivo = panel.url else {
                return
            }
            await app.revisarRespaldo(archivo)
        }
    }
}
