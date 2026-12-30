import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

/// El total del editor. Lo demás se prueba en `apps/comun`.
@MainActor
@Suite(.conTope) struct TotalDelEditorTests {
    @Test func siNoSePuedeDicePorQue() async throws {
        let base = try BaseDePrueba()
        let empresa = try await base.conEmpresa()
        let editor = EstadoEditor(puente: base.puente, empresa: empresa)
        editor.escribir(0, .descripcion, "Asesoría")
        #expect(editor.total.porQueNo == "Falta un precio o una cantidad.")
        editor.escribir(0, .precio, "99.999.999.999")
        await editor.calculando?.value
        #expect(editor.totales == nil)
        #expect(editor.total.porQueNo?.hasPrefix("No se pudo calcular. El precio") == true)
        // Mientras se escribe no se marca nada en rojo.
        #expect(editor.errores.isEmpty)
    }
}
