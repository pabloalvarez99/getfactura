import AppKit
import Comun
import SwiftUI

/// El panel del sistema para elegir dónde queda el respaldo.
@MainActor
func panelDeRespaldo(sinGuardar: Bool, ahora: Date = .now) -> NSSavePanel {
    let panel = NSSavePanel()
    panel.title = "Respaldar"
    panel.prompt = "Respaldar"
    panel.nameFieldLabel = "Nombre:"
    panel.nameFieldStringValue = nombreDeRespaldo(ahora)
    panel.canCreateDirectories = true
    panel.message =
        "El archivo no lleva clave: quien lo tenga puede ver tus datos y los de tus clientes. "
        + "Guárdalo en un lugar seguro. No reemplaza otro archivo: usa un nombre nuevo."
        + (sinGuardar ? " Lo que todavía no guardas no va en el respaldo." : "")
    return panel
}

/// Con la hora: dos del mismo día no chocan.
func nombreDeRespaldo(_ ahora: Date) -> String {
    let partes = Calendar(identifier: .gregorian).dateComponents([.hour, .minute], from: ahora)
    let hora = String(format: "%02d%02d", partes.hour ?? 0, partes.minute ?? 0)
    return "respaldo-getfactura-\(Fecha.texto(ahora))-\(hora).db"
}

/// Cómo terminó el respaldo.
struct AvisoDeRespaldo: ViewModifier {
    @Bindable var app: EstadoApp

    func body(content: Content) -> some View {
        content.alert(
            titulo,
            isPresented: Binding(
                get: { app.respaldo != nil }, set: { if !$0 { app.respaldo = nil } }),
            presenting: app.respaldo
        ) { respaldo in
            Button("Listo", role: .cancel) {}
            if case .hecho(let archivo) = respaldo {
                Button("Mostrar en el Finder") {
                    NSWorkspace.shared.activateFileViewerSelecting([archivo])
                }
            }
        } message: { respaldo in
            switch respaldo {
            case .hecho(let archivo):
                Text(
                    "Quedó en «\(archivo.lastPathComponent)». No lleva clave: quien lo tenga puede "
                        + "ver tus datos y los de tus clientes.")
            case .noSePudo(let motivo): Text(motivo)
            }
        }
    }

    private var titulo: String {
        if case .hecho = app.respaldo { return "Respaldado" }
        return "No se pudo respaldar"
    }
}
