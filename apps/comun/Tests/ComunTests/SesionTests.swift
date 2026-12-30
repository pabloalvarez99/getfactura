import Apoyo
import Foundation
import Testing

@testable import Comun

/// Dejar la app y volver. El candado de la base dice si está cerrada: con otro puente se abre o no.
@MainActor
@Suite(.conTope) struct SesionTests {
    private let base: BaseDePrueba

    init() throws { base = try BaseDePrueba() }

    private func abierta(precio: String = "1.500") async -> Sesion {
        let sesion = Sesion(puente: base.puente, ruta: base.ruta)
        await sesion.partir()
        sesion.estado.escribir(descripcion: "Asesoría")
        sesion.estado.escribir(precio: precio)
        return sesion
    }

    private func estaCerrada() async -> Bool {
        let otro = Puente()
        do { try await otro.abrir(base.ruta) } catch { return false }
        await otro.cerrar()
        return true
    }

    private var hayPendiente: Bool { FileManager.default.fileExists(atPath: base.ruta + ".sin-guardar") }

    @Test func alSalirCierraYAlVolverSigueTodo() async throws {
        let sesion = await abierta()
        #expect(await !estaCerrada())
        await sesion.salir()
        #expect(await estaCerrada())
        #expect(hayPendiente)

        await sesion.volver()
        #expect(await !estaCerrada())
        let estado = sesion.estado
        #expect(estado.descripcion == "Asesoría" && estado.precio == "1.500" && estado.sinGuardar)
        estado.escribir(precio: "2.000")
        await estado.calculando?.value
        #expect(estado.totales?.total == "2380")
        #expect(await sesion.guardar())
        // Dos veces lo mismo no hace nada.
        await sesion.volver()
        await sesion.salir()
        await sesion.salir()
        #expect(!hayPendiente)
        #expect(await estaCerrada())
    }

    @Test func elGuardadoEnCursoTerminaAntesDeCerrar() async throws {
        let sesion = await abierta()
        let puerta = Puerta()
        sesion.estado.antesDeGuardar = { await puerta.pasar() }
        let guardado = Task { await sesion.guardar() }
        try await puerta.alguienEspera()
        let salida = Task { await sesion.salir() }
        try await esperar("que el cierre espere al guardado") { sesion.estado.cierreEspera }
        #expect(await !estaCerrada(), "no se cierra con un guardado a la mitad")
        #expect(hayPendiente, "lo escrito se anota sin esperar")
        puerta.abrir()
        #expect(await guardado.value)
        await salida.value
        #expect(await estaCerrada())
        #expect(sesion.estado.aviso == .guardado && !hayPendiente)
    }

    @Test func loQueSePideCerradaEsperaAQueVuelva() async throws {
        let sesion = await abierta(precio: "100.000")
        // Que el total no quede también esperando: abajo se cuentan los que esperan.
        await sesion.estado.calculando?.value
        await sesion.salir()
        let estado = sesion.estado
        estado.quitarIva()
        let guardado = Task { await sesion.guardar() }
        try await esperar("que quitar el IVA y guardar esperen a la base") { estado.esperan.count == 2 }
        #expect(estado.aviso == .guardando)
        #expect(await estaCerrada())
        await sesion.volver()
        await estado.quitandoIva?.value
        _ = await guardado.value
        #expect(estado.precio == "84.034")
        #expect(await sesion.guardar())
    }

    @Test func volverAntesDeTerminarDeSalir() async throws {
        let sesion = await abierta()
        for _ in 1...20 {
            async let sale: Void = sesion.salir()
            async let vuelve: Void = sesion.volver()
            _ = await (sale, vuelve)
        }
        await sesion.volver()
        #expect(sesion.estado.noVolvio == nil)
        #expect(await sesion.guardar())
    }

    @Test func siNoAbreAlVolverSeDiceYSeReintenta() async throws {
        let sesion = await abierta()
        await sesion.salir()
        let otro = Puente()
        try await otro.abrir(base.ruta)
        await sesion.volver()
        let estado = sesion.estado
        #expect(estado.noVolvio?.isEmpty == false)
        // Se puede seguir escribiendo, y guardar dice la verdad.
        estado.escribir(descripcion: "Asesoría larga")
        #expect(await !sesion.guardar())
        #expect(estado.aviso.falla?.hasPrefix("No quedó guardado.") == true)
        await sesion.volver()
        #expect(estado.noVolvio?.isEmpty == false)

        await otro.cerrar()
        await sesion.volver()
        #expect(estado.noVolvio == nil && estado.descripcion == "Asesoría larga")
        #expect(await sesion.guardar())
    }

    @Test func elTotalSeCalculaAlAbrirPorFin() async throws {
        let sesion = await abierta()
        await sesion.salir()
        let otro = Puente()
        try await otro.abrir(base.ruta)
        await sesion.volver()
        let estado = sesion.estado
        estado.escribir(precio: "2.000")
        await estado.calculando?.value
        #expect(estado.total.porQueNo?.hasPrefix("No se pudo calcular.") == true)

        await otro.cerrar()
        await sesion.volver()
        await estado.calculando?.value
        #expect(estado.totales?.total == "2380" && estado.total.porQueNo == nil)
        #expect(estado.sinGuardar, "calcular no guarda")
    }

    @Test func siAbrioYNoSePudoLeerTambienCierra() async throws {
        let sesion = Sesion(puente: base.puente, ruta: base.ruta)
        let deSiempre = sesion.estado.leerInicial
        sesion.estado.leerInicial = { throw ErrorPuente.interno }
        await sesion.partir()
        #expect(sesion.estado.noAbrio)
        #expect(await !estaCerrada())
        await sesion.salir()
        #expect(await estaCerrada())

        sesion.estado.leerInicial = deSiempre
        await sesion.volver()
        #expect(sesion.estado.noAbrio, "sigue ofreciendo Reintentar")
        await sesion.partir()
        #expect(sesion.estado.aviso == .nuevo)
    }

    @Test func siMuereEnSegundoPlanoVuelveLoQueCorresponde() async throws {
        await abierta().salir()
        let otra = Sesion(puente: base.puente, ruta: base.ruta)
        await otra.partir()
        #expect(otra.retomado && otra.estado.descripcion == "Asesoría" && otra.estado.sinGuardar)
        #expect(await otra.guardar())
        #expect(!otra.retomado)
        await otra.salir()
        let ultima = Sesion(puente: base.puente, ruta: base.ruta)
        await ultima.partir()
        #expect(!ultima.retomado && ultima.estado.aviso == .guardado)
    }

    @Test func siNoSePudoLeerSeAvisaHastaGuardar() async throws {
        try Data("cortado".utf8).write(to: URL(filePath: base.ruta + ".sin-guardar"))
        let sesion = await abierta()
        #expect(sesion.noSeLeyo && !sesion.retomado)
        #expect(await sesion.guardar())
        #expect(!sesion.noSeLeyo)
    }
}
