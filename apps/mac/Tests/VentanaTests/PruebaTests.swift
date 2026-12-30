import Apoyo
import Foundation
import Security
import Testing

@testable import Comun
@testable import Ventana

/// La ventana de «Probar documentos». El llavero es siempre uno en memoria.
@MainActor
@Suite(.conTope) struct PruebaTests {
    let base: BaseDePrueba
    let llavero = LlaveroRoto()
    let prueba: EstadoPrueba

    init() throws {
        base = try BaseDePrueba()
        prueba = EstadoPrueba(ruta: base.ruta, llavero: llavero)
    }

    @Test func enLaPruebaNoSeRespaldaNiSeRecupera() async throws {
        await prueba.iniciar()
        #expect(prueba.app.esPrueba)
        #expect(!prueba.app.sePuedeRespaldar)
        #expect(!prueba.app.sePuedeRecuperar)
    }

    /// macOS pide permiso: el Llavero no contesta hasta que la persona responde.
    @Test func siElLlaveroDemoraSeDiceQueSeEsperaEso() async throws {
        let lento = LlaveroLento()
        let prueba = EstadoPrueba(ruta: base.ruta, llavero: lento)
        let plazo = Puerta()
        prueba.espera.plazo = { await plazo.pasar() }
        let abre = Task { await prueba.iniciar() }
        try await plazo.alguienEspera()
        #expect(!prueba.espera.seEspera, "todavía es normal")
        // Los que siguen contestan al tiro y no llegan al plazo.
        prueba.espera.plazo = { try? await Task.sleep(for: .seconds(60)) }
        plazo.abrir()
        try await esperar("que diga que espera el Llavero") { prueba.espera.seEspera }
        #expect(prueba.paso == .abriendo)

        lento.contestar()
        await abre.value
        #expect(prueba.paso == .listo)
        try await esperar("que deje de decirlo") { !prueba.espera.seEspera }
        await prueba.puente.cerrar()
    }

    /// Otra cosa demora, y el Llavero no tiene nada que ver.
    @Test func otraDemoraNoCulpaAlLlavero() async throws {
        await prueba.iniciar()
        await prueba.app.abriendo?.value
        try await esperar("que el Llavero quede libre") { !prueba.espera.seEspera }
        let plazos = Caja(0)
        prueba.espera.plazo = { plazos.valor += 1 }
        let motor = Puerta()
        await prueba.puente.retenerRespuesta { await motor.pasar() }
        let pide = Task { await prueba.pedirDocumento() }
        try await motor.alguienEspera()
        #expect(plazos.valor == 0 && !prueba.espera.seEspera)
        motor.abrir()
        await pide.value
    }

    @Test func siNoSeLeeLaLlaveLoDiceYSePuedeReintentar() async throws {
        llavero.alLeer = errSecMissingEntitlement
        await prueba.iniciar()
        guard case .noAbrio(let motivo) = prueba.paso else {
            Issue.record("Abrió sin poder leer la llave.")
            return
        }
        #expect(motivo.contains("falta la firma"))
        llavero.alLeer = nil
        await prueba.iniciar()
        if case .noAbrio(let motivo) = prueba.paso { Issue.record("No abrió: \(motivo)") }
    }

    @Test func alAbrirSePreparaSolaYElEjemploQuedaAbierto() async throws {
        await prueba.iniciar()
        #expect(prueba.falla == nil)
        #expect(prueba.paso == .listo)
        #expect(prueba.app.noticia?.contains("inventado") == true)
        await prueba.app.abriendo?.value
        let editor = try #require(prueba.app.editor)
        #expect(editor.aviso == .guardado)
        #expect(editor.cliente?.nombre == EstadoPrueba.cliente.nombre)
        #expect(llavero.guardo)
        try await estaUnaVez()
    }

    /// Una empresa, un rango por tipo y un borrador, también después de abrir de nuevo.
    private func estaUnaVez(borradores: Int = 1) async throws {
        await prueba.puente.cerrar()
        let otra = EstadoPrueba(ruta: base.ruta, llavero: llavero)
        await otra.iniciar()
        #expect(otra.paso == .listo)
        #expect(try await otra.puente.inicio().empresas.count == 1)
        let empresa = try #require(otra.app.empresa).id
        #expect(try await otra.puente.folios(empresa: empresa).rangos.map(\.tipo) == [.factura, .boleta])
        #expect(
            try await otra.puente.borradores(empresa: empresa, estado: nil, buscar: "", pagina: 1)
                .datos.count == borradores)
        #expect(
            try await otra.puente.clientes(empresa: empresa, buscar: "", pagina: 1).datos.count == 1)
        await otra.puente.cerrar()
    }

    @Test func siFallaDiceElMotivoYReintentarSigueDondeQuedo() async throws {
        llavero.alGuardar = errSecMissingEntitlement
        await prueba.iniciar()
        #expect(prueba.falla?.contains("falta la firma") == true)
        #expect(prueba.paso == .preparar)
        llavero.alGuardar = nil
        await prueba.preparar()
        #expect(prueba.falla == nil)
        #expect(prueba.paso == .listo)
        try await estaUnaVez()
    }

    /// Se cerró después de pedir los folios de factura: faltan los de boleta y el ejemplo.
    @Test func siSeCerroALaMitadTerminaAlAbrir() async throws {
        let puente = Puente(llavero: llavero)
        try await puente.abrir(base.ruta)
        let empresa = try await puente.mandar(
            PedidoEmpezar(empresa: EmpresaNueva(EstadoPrueba.empresa))).empresa.id
        try await puente.crearCertificado(empresa: empresa)
        try await puente.guardar(actividades: [EstadoPrueba.actividad], empresa: empresa)
        try await puente.pedirFolios(empresa: empresa, tipo: .factura, cuantos: 1000)
        await puente.cerrar()

        await prueba.iniciar()
        #expect(prueba.paso == .listo)
        await prueba.app.abriendo?.value
        #expect(prueba.app.editor != nil)
        try await estaUnaVez()
    }

    @Test func elEjemploDescartadoNoVuelve() async throws {
        await prueba.iniciar()
        await prueba.app.abriendo?.value
        await prueba.app.editor?.cambiarEstado(a: .descartado)
        try await estaUnaVez(borradores: 0)
    }
}

/// El primer uso queda detenido hasta que se le conteste, en el hilo del puente.
private final class LlaveroLento: Llavero, @unchecked Sendable {
    private let bueno = LlaveroEnMemoria()
    private let permiso = DispatchSemaphore(value: 0)
    // Solo lo toca el puente, que atiende de a uno.
    private var pidio = false

    func contestar() { permiso.signal() }

    func leer() -> Data? {
        if !pidio {
            pidio = true
            permiso.wait()
        }
        return bueno.leer()
    }

    func guardar(_ llave: Data) throws { try bueno.guardar(llave) }
}
