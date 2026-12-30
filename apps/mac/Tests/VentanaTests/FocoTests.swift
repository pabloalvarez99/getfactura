import AppKit
import Testing

@testable import Ventana

@MainActor
@Suite(.conTope) struct FocoTests {
    private let centro = NotificationCenter()
    private let foco: FocoAlCerrar
    private let ventana = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 200, height: 200), styleMask: [.titled],
        backing: .buffered, defer: false)
    private let arriba = NSTextField(frame: NSRect(x: 0, y: 120, width: 100, height: 22))
    private let abajo = NSTextField(frame: NSRect(x: 0, y: 40, width: 100, height: 22))

    init() {
        foco = FocoAlCerrar(centro)
        ventana.isReleasedWhenClosed = false
        ventana.contentView?.addSubview(arriba)
        ventana.contentView?.addSubview(abajo)
    }

    /// Una hoja que baja y se cierra. `mientras`: lo que pasa con ella abierta.
    private func hoja(_ mientras: () -> Void) async {
        centro.post(name: NSWindow.willBeginSheetNotification, object: ventana)
        mientras()
        centro.post(name: NSWindow.didEndSheetNotification, object: ventana)
        await foco.volviendo?.value
    }

    @Test func alCerrarUnaHojaVuelveADondeEstaba() async {
        ventana.makeFirstResponder(abajo)
        #expect(campoEnfocado(de: ventana) === abajo)
        await hoja { ventana.makeFirstResponder(nil) }
        #expect(campoEnfocado(de: ventana) === abajo)
    }

    /// Un clic en un botón ya lo había sacado del campo, o el campo ya no está.
    @Test func siNoVaAlPrimerCampo() async {
        ventana.makeFirstResponder(nil)
        await hoja {}
        #expect(campoEnfocado(de: ventana) === arriba)

        ventana.makeFirstResponder(abajo)
        await hoja {
            ventana.makeFirstResponder(nil)
            abajo.removeFromSuperview()
        }
        #expect(campoEnfocado(de: ventana) === arriba)
    }

    @Test func noLeQuitaElTecladoANadie() async {
        ventana.makeFirstResponder(arriba)
        await hoja { ventana.makeFirstResponder(abajo) }
        #expect(campoEnfocado(de: ventana) === abajo)
    }
}
