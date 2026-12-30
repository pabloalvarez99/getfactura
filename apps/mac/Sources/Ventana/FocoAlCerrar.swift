import AppKit

/// Al cerrar una hoja, SwiftUI puede dejar el teclado en ninguna parte: vuelve al campo donde estaba
/// o, si ya no está, al primero. Sirve para todas: fichas, vista previa, avisos y paneles, y también
/// para la pregunta que baja encima de una ficha.
@MainActor
final class FocoAlCerrar: NSObject {
    private var antes: [(ventana: NSWindow, campo: NSTextField?)] = []
    /// Las pruebas esperan aquí.
    private(set) var volviendo: Task<Void, Never>?

    init(_ centro: NotificationCenter = .default) {
        super.init()
        centro.addObserver(
            self, selector: #selector(baja), name: NSWindow.willBeginSheetNotification, object: nil)
        centro.addObserver(
            self, selector: #selector(sube), name: NSWindow.didEndSheetNotification, object: nil)
    }

    @objc private func baja(_ aviso: Notification) {
        // El panel de guardar es del sistema, con sus propios campos.
        guard let ventana = aviso.object as? NSWindow, !(ventana is NSSavePanel) else { return }
        antes.append((ventana, campoEnfocado(de: ventana)))
    }

    @objc private func sube(_ aviso: Notification) {
        guard let ventana = aviso.object as? NSWindow,
            let lugar = antes.lastIndex(where: { $0.ventana === ventana })
        else { return }
        let campo = antes.remove(at: lugar).campo
        // Un turno después: la vista ya cambió por lo que se hizo en la hoja.
        volviendo = Task {
            // Si algo ya tiene el teclado, no se le quita.
            guard ventana.attachedSheet == nil, ventana.firstResponder === ventana,
                let vista = ventana.contentView
            else { return }
            let campos = camposDeTexto(en: vista).filter(\.isEnabled)
            if let cual = campos.first(where: { $0 === campo }) ?? campos.first {
                ventana.makeFirstResponder(cual)
            }
        }
    }
}

/// Quien recibe las teclas es el editor de la ventana, a nombre del campo.
@MainActor
func campoEnfocado(de ventana: NSWindow) -> NSTextField? {
    (ventana.firstResponder as? NSText)?.delegate as? NSTextField
}
