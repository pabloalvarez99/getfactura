import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

/// Un disco que no contesta: se dice, y nada se corta, se repite ni se pierde.
@MainActor
@Suite(.conTope) struct DemoraTests {
    let base: BaseDePrueba
    let app: EstadoApp
    let editor: EstadoEditor
    /// Al abrirla, ya pasó más de lo normal.
    let plazo = Puerta()

    init() async throws {
        base = try BaseDePrueba()
        let empresa = try await base.conEmpresa()
        // Con todo lo que hace falta para marcarlo como completo.
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        await app.lista?.pidiendo?.value
        app.ir(a: .nuevo)
        editor = try #require(app.editor)
        editor.escribir(0, .descripcion, "Asesoría")
        editor.escribir(0, .precio, "50.000")
        editor.elegir(cliente)
        #expect(await editor.guardar())
        app.pasaLoNormal = { [plazo] in await plazo.pasar() }
    }

    @Test func alLeerSeDiceYDespuesSeAbreIgual() async throws {
        let motor = Puerta()
        await base.puente.retenerRespuesta { await motor.pasar() }
        let pedida = Task { await app.verPrevia() }
        try await motor.alguienEspera()
        let vigila = Task { await app.vigilar() }
        try await plazo.alguienEspera()
        #expect(app.espera == .leer("la vista previa") && app.avisoDeDemora == nil, "todavía es normal")
        plazo.abrir()
        await vigila.value
        #expect(app.avisoDeDemora == "Está demorando más de lo normal. Puede ser el disco.")
        #expect(!app.cerrarEspera() && app.demora?.frenaElCierre == false)

        motor.abrir()
        await pedida.value
        #expect(app.demora == nil && app.previa != nil && app.falla == nil)
    }

    @Test func alGuardarDiceQueNoSeSabeYDejaCerrar() async throws {
        let cierres = Caja(0)
        let sinPreguntar = Caja(false)
        app.alCerrar = { [unowned app = self.app] in
            cierres.valor += 1
            sinPreguntar.valor = app.cerrarYa
        }
        app.cerrarSinEsperar()
        #expect(cierres.valor == 0 && !app.cerrarYa, "si nada demora, se cierra como siempre")
        #expect(!app.cerrarPideElegir() && !app.eligeSiCerrar)

        // El motor ya lo hizo, y la respuesta no llega.
        let motor = Puerta()
        await base.puente.retenerRespuesta { await motor.pasar() }
        let guardando = Task { await editor.cambiarEstado(a: .descartado) }
        try await motor.alguienEspera()
        let vigila = Task { await app.vigilar() }
        try await plazo.alguienEspera()
        #expect(app.espera == .guardar && app.demora == nil)
        plazo.abrir()
        await vigila.value
        #expect(app.avisoDeDemora?.contains("Todavía no se sabe si quedó guardado") == true)
        #expect(editor.aviso == .guardando, "sigue esperando la misma respuesta")
        // El botón rojo no cierra: pide elegir. Seguir esperando no toca nada.
        #expect(app.cerrarPideElegir() && app.eligeSiCerrar && cierres.valor == 0)
        app.eligeSiCerrar = false
        #expect(app.demora == .guardar && !app.cerrarYa)
        app.cerrarSinEsperar()
        #expect(cierres.valor == 1 && sinPreguntar.valor)
        // Si no alcanzó a cerrarse, se pregunta de nuevo.
        #expect(!app.cerrarYa && !app.eligeSiCerrar && app.cerrarPideElegir())

        motor.abrir()
        await guardando.value
        #expect(app.demora == nil && editor.estado == .descartado)
    }

    /// El primero demoró, y al tiro viene otro: el aviso no se hereda.
    @Test func dosGuardadosSeguidosNoSeSuman() async throws {
        let (uno, otro) = (Puerta(), Puerta())
        await base.puente.retenerRespuesta { await uno.pasar() }
        let primero = Task { await editor.cambiarEstado(a: .completo) }
        try await uno.alguienEspera()
        let vigila = Task { await app.vigilar() }
        try await plazo.alguienEspera()
        plazo.abrir()
        await vigila.value
        #expect(app.demora == .guardar)
        let antes = app.vuelta
        uno.abrir()
        await primero.value

        await base.puente.retenerRespuesta { await otro.pasar() }
        let segundo = Task { await editor.cambiarEstado(a: .borrador) }
        try await otro.alguienEspera()
        #expect(app.espera == .guardar && app.vuelta != antes && app.demora == nil)
        otro.abrir()
        await segundo.value
    }

    /// Contestó antes, o ya se espera otra cosa: el aviso viejo no aparece.
    @Test func siContestaAntesNoSeDiceNada() async throws {
        let motor = Puerta()
        await base.puente.retenerRespuesta { await motor.pasar() }
        let pedida = Task { await app.verPrevia() }
        try await motor.alguienEspera()
        let vigila = Task { await app.vigilar() }
        try await plazo.alguienEspera()
        motor.abrir()
        await pedida.value
        #expect(!app.cerrarPideElegir(), "ya contestó: se cierra como siempre")
        // Como la ventana cuando cambia lo que se espera.
        vigila.cancel()
        plazo.abrir()
        await vigila.value
        #expect(app.espera == nil && app.demora == nil && app.avisoDeDemora == nil)
    }

    /// Con muchos datos pasa sin nada malo: no se habla de algo anormal.
    @Test func respaldarYRecuperarNoAsustan() async throws {
        for espera in [Espera.respaldar, .revisar, .recuperar] {
            #expect(espera.siDemora.hasPrefix("Con muchos datos es normal que demore."))
        }
        #expect(Espera.recuperar.siDemora.contains("lo de hoy queda además en una copia al lado"))
        let disco = Puerta()
        app.hacerRespaldo = { _ in await disco.pasar() }
        let respaldo = Task { await app.respaldar(en: base.carpeta.appending(path: "copia.db")) }
        try await disco.alguienEspera()
        let vigila = Task { await app.vigilar() }
        try await plazo.alguienEspera()
        plazo.abrir()
        await vigila.value
        #expect(app.demora == .respaldar)

        // Guardar ahora solo espera su turno. Aquí el respaldo no ocupa al motor: se retiene igual.
        let motor = Puerta()
        await base.puente.retenerRespuesta { await motor.pasar() }
        let guardando = Task { await editor.cambiarEstado(a: .completo) }
        try await motor.alguienEspera()
        #expect(app.espera == .guardarDespues && app.demora == nil)
        #expect(Espera.guardarDespues.siDemora.hasPrefix("Primero tiene que terminar el respaldo"))
        disco.abrir()
        await respaldo.value
        // Le llegó el turno: se cuenta de nuevo.
        #expect(app.espera == .guardar && app.demora == nil)
        motor.abrir()
        await guardando.value
        #expect(app.demora == nil && app.respaldo != nil)
    }

    /// Mientras recupera no se cierra, salvo que demore: se vigila, y ahí se ofrece «Cerrar igual».
    @Test func mientrasRecuperaSeVigila() async throws {
        let archivo = base.carpeta.appending(path: "copia.db")
        try await base.puente.respaldar(en: archivo.path(percentEncoded: false))
        await app.revisarRespaldo(archivo)
        let vistos = Caja<[Bool]>([])
        app.antesDeReabrir = { [unowned app = self.app] in
            vistos.valor = [app.espera == .recuperar, app.cerrarEspera(), Espera.recuperar.frenaElCierre]
        }
        await app.recuperar()
        #expect(vistos.valor == [true, true, true])
        await app.lista?.pidiendo?.value
        #expect(app.espera == nil && !app.cerrarYa)
    }
}
