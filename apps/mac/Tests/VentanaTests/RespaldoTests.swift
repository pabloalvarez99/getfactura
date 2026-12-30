import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

@MainActor
@Suite(.conTope) struct RespaldoTests {
    private let base: BaseDePrueba
    private let app: EstadoApp

    init() async throws {
        base = try BaseDePrueba()
        _ = try await base.conEmpresa()
        app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
    }

    @Test func quedaYSeAbreConLoMismo() async throws {
        let archivo = base.carpeta.appending(path: "mi respaldo ñandú.db")
        await app.respaldar(en: archivo)
        #expect(app.respaldo == .hecho(archivo))
        let copia = Puente()
        try await copia.abrir(archivo.path(percentEncoded: false))
        #expect(try await copia.inicio().empresas.map(\.nombre) == ["Ejemplo SpA"])
    }

    /// Aunque en el panel se haya dicho «Reemplazar».
    @Test func unArchivoQueYaEstaNoSeToca() async throws {
        let archivo = base.carpeta.appending(path: "notas.db")
        try Data("mis notas".utf8).write(to: archivo)
        await app.respaldar(en: archivo)
        guard case .noSePudo(let motivo) = app.respaldo else {
            Issue.record("\(String(describing: app.respaldo))")
            return
        }
        #expect(motivo.contains("notas.db") && !motivo.contains(base.carpeta.lastPathComponent))
        #expect(motivo.contains("no se toca") && motivo.contains("Elige otro nombre"))
        #expect(try Data(contentsOf: archivo) == Data("mis notas".utf8))
    }

    @Test func cerrarEsperaAQueTermine() async throws {
        let puente = base.puente
        let carpeta = base.carpeta.path(percentEncoded: false)
        let archivo = base.carpeta.appending(path: "copia.db")
        let cierres = Caja(0)
        let pedidos = Caja(0)
        #expect(!app.cerrarEspera())
        // Se pide cerrar desde adentro del respaldo: no depende de cuánto tarde.
        app.hacerRespaldo = { [unowned app = self.app] ruta in
            #expect(app.cerrarEspera())
            pedidos.valor += 1
            try await puente.respaldar(en: ruta)
        }
        app.alCerrar = { [unowned app = self.app] in
            #expect(!app.respaldando)
            let quedan = (try? FileManager.default.contentsOfDirectory(atPath: carpeta)) ?? []
            #expect(quedan.contains("copia.db"))
            #expect(!quedan.contains { $0.hasSuffix(".a-medias") })
            cierres.valor += 1
        }
        await app.respaldar(en: archivo)
        #expect(pedidos.valor == 1 && cierres.valor == 1)
        #expect(!app.respaldando && app.respaldo == nil)

        // Ahora ya existe: no se puede, y se queda abierta para decirlo.
        await app.respaldar(en: archivo)
        #expect(pedidos.valor == 2 && cierres.valor == 1)
        guard case .noSePudo = app.respaldo else {
            Issue.record("\(String(describing: app.respaldo))")
            return
        }
        // Y el siguiente intento de cerrar ya no espera.
        #expect(!app.cerrarAlTerminar && !app.cerrarEspera())
    }

    /// Por ejemplo, un disco de red que no responde.
    @Test func alSegundoIntentoSeOfreceCerrarIgual() async throws {
        let puerta = Puerta()
        app.hacerRespaldo = { _ in await puerta.pasar() }
        let cierres = Caja(0)
        app.alCerrar = { [unowned app = self.app] in
            // Como la ventana: si todavía hay que esperar, no cierra.
            if !app.cerrarEspera() { cierres.valor += 1 }
        }
        let tarea = Task { await app.respaldar(en: base.carpeta.appending(path: "copia.db")) }
        try await puerta.alguienEspera()
        #expect(app.cerrarEspera() && !app.insistio)
        #expect(app.cerrarEspera() && app.insistio)
        #expect(cierres.valor == 0)
        app.cerrarSinRespaldar()
        #expect(cierres.valor == 1)
        // Si al cerrar prefirió seguir escribiendo, después no se cierra solo.
        puerta.abrir()
        await tarea.value
        #expect(cierres.valor == 1 && !app.insistio && app.respaldo != nil)
    }

    @Test func siSigueEscribiendoSabeQueQuedoHecho() async throws {
        app.ir(a: .nuevo)
        try #require(app.editor).escribir(0, .descripcion, "Algo")
        app.hacerRespaldo = { [unowned app = self.app] _ in _ = app.cerrarEspera() }
        await app.respaldar(en: base.carpeta.appending(path: "copia.db"))
        #expect(app.respaldo == nil)
        #expect(app.noticia == "El respaldo quedó hecho en «copia.db».")
    }

    @Test func sinCarpetaDiceQueHacer() async {
        await app.respaldar(en: base.carpeta.appending(path: "no-existe/copia.db"))
        guard case .noSePudo(let motivo) = app.respaldo else {
            Issue.record("\(String(describing: app.respaldo))")
            return
        }
        #expect(motivo.contains("Revisa que esa carpeta exista"))
    }

    @Test func elNombreLlevaLaFechaYLaHora() throws {
        let hora = try #require(
            Calendar(identifier: .gregorian).date(
                from: DateComponents(year: 2026, month: 12, day: 24, hour: 9, minute: 5)))
        #expect(nombreDeRespaldo(hora) == "respaldo-getfactura-2026-12-24-0905.db")
    }
}
