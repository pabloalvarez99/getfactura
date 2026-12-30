import Apoyo
import Foundation
import Testing

@testable import Comun

/// Lo escrito sin guardar vuelve al abrir, y siempre como no guardado.
@MainActor
@Suite(.conTope) struct PendienteTests {
    private let base: BaseDePrueba

    init() throws { base = try BaseDePrueba() }

    /// Como abrir la app: nada queda de antes, salvo lo que hay en el disco.
    private func abrir() async -> (EstadoBorrador, Pendiente, habia: Bool) {
        await base.puente.cerrar()
        let estado = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        let pendiente = Pendiente(base: base.ruta)
        // Mientras abre no se borra lo que había.
        pendiente.anotar(estado)
        await estado.iniciar()
        pendiente.anotar(estado)
        return (estado, pendiente, pendiente.devolver(a: estado))
    }

    @Test func loEscritoVuelveSinGuardar() async throws {
        let (estado, pendiente, habia) = await abrir()
        #expect(!habia)
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "1.50")
        pendiente.anotar(estado)

        let (otra, otroPendiente, volvio) = await abrir()
        #expect(volvio && otra.sinGuardar && otra.aviso == .sinGuardar)
        #expect(otra.descripcion == "Asesoría" && otra.precio == "1.50")
        otra.escribir(precio: "1.500")
        #expect(await otra.guardar())
        otroPendiente.anotar(otra)

        let (ultima, _, queda) = await abrir()
        #expect(!queda && ultima.aviso == .guardado && ultima.precio == "1.500")
    }

    @Test func loExentoTambienVuelve() async throws {
        let (estado, pendiente, _) = await abrir()
        estado.escribir(descripcion: "Clase")
        estado.escribir(precio: "1.500")
        estado.marcar(exento: true)
        pendiente.anotar(estado)
        let (otra, otroPendiente, habia) = await abrir()
        #expect(habia && otra.exento)
        #expect(await otra.guardar())
        otroPendiente.anotar(otra)

        // Lo que anotó una app anterior no lo trae: queda como está guardado.
        let viejo = #"{"descripcion":"Clase larga","precio":"1.500","sinIva":false}"#
        try Data(viejo.utf8).write(to: URL(filePath: base.ruta + ".sin-guardar"))
        let (ultima, _, volvio) = await abrir()
        #expect(volvio && ultima.exento && ultima.descripcion == "Clase larga")
    }

    @Test func loQueAlcanzoAGuardarseNoVuelveComoPendiente() async throws {
        let (estado, pendiente, _) = await abrir()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "1.500")
        pendiente.anotar(estado)
        #expect(await estado.guardar())
        // Se cerró antes de borrar el archivo.
        let (otra, _, habia) = await abrir()
        #expect(!habia && otra.aviso == .guardado)
    }

    @Test func unaCorreccionSinGuardarTambienVuelve() async throws {
        let (estado, pendiente, _) = await abrir()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "1.500")
        #expect(await estado.guardar())
        estado.escribir(descripcion: "Asesoría larga")
        pendiente.anotar(estado)
        let (otra, _, habia) = await abrir()
        #expect(habia && otra.descripcion == "Asesoría larga" && otra.precio == "1.500")
        #expect(await otra.guardar())
    }

    /// Quitarlo dos veces cobraría de menos.
    @Test func elIvaYaQuitadoNoSeOfreceOtraVez() async throws {
        let (estado, pendiente, _) = await abrir()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "100.000")
        estado.quitarIva()
        await estado.quitandoIva?.value
        pendiente.anotar(estado)
        let (otra, _, _) = await abrir()
        #expect(otra.precio == "84.034" && !otra.sePuedeQuitarIva)
        otra.escribir(precio: "100.000")
        #expect(otra.sePuedeQuitarIva)
    }

    @Test func loQueNoSePuedeLeerSeAparta() async throws {
        let archivo = URL(filePath: base.ruta + ".sin-guardar")
        func apartados() throws -> [Data] {
            try FileManager.default.contentsOfDirectory(at: base.carpeta, includingPropertiesForKeys: nil)
                .filter { $0.lastPathComponent.contains("-que-no-se-leyo-") }
                .map { try Data(contentsOf: $0) }
        }
        for vez in 1...2 {
            try Data("cortado \(vez)".utf8).write(to: archivo)
            let (estado, pendiente, habia) = await abrir()
            #expect(!habia && !estado.sinGuardar)
            #expect(!FileManager.default.fileExists(atPath: archivo.path(percentEncoded: false)))
            // Lo de ahora se conserva como siempre, y lo apartado sigue entero.
            estado.escribir(descripcion: "Asesoría")
            pendiente.anotar(estado)
            let (otra, otroPendiente, volvio) = await abrir()
            #expect(volvio && otra.descripcion == "Asesoría")
            otra.escribir(descripcion: "")
            otroPendiente.anotar(otra)
        }
        #expect(Set(try apartados()) == [Data("cortado 1".utf8), Data("cortado 2".utf8)])
    }

    @Test func siNoSePuedeApartarNoSeToca() async throws {
        // Una carpeta de solo lectura: ni mover ni borrar. La base ya está creada.
        _ = await abrir()
        let archivo = URL(filePath: base.ruta + ".sin-guardar")
        try Data("cortado".utf8).write(to: archivo)
        await base.puente.cerrar()
        let estado = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        await estado.iniciar()
        let carpeta = base.carpeta.path(percentEncoded: false)
        try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: carpeta)
        let pendiente = Pendiente(base: base.ruta)
        let habia = pendiente.devolver(a: estado)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: carpeta)
        #expect(!habia)
        estado.escribir(descripcion: "Asesoría")
        pendiente.anotar(estado)
        #expect(try Data(contentsOf: archivo) == Data("cortado".utf8))
    }
}
