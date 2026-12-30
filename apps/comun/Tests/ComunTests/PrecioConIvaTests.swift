import Apoyo
import Foundation
import Testing

@testable import Comun

/// Para quien acordó «$100.000 final». La cuenta es del motor: aquí se prueba qué se hace con ella.
@MainActor
@Suite(.conTope) struct PrecioConIvaTests {
    private let base: BaseDePrueba

    init() throws { base = try BaseDePrueba() }

    private func primero(_ precio: String) async -> EstadoBorrador {
        let estado = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        await estado.iniciar()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: precio)
        return estado
    }

    private func texto(_ estado: EstadoBorrador) -> String? {
        estado.iva.texto(para: estado.precio, cadaUno: estado.cadaUno)
    }

    @Test func seOfreceSoloConUnPrecioQueSeEntiende() async throws {
        let estado = await primero("")
        #expect(!estado.sePuedeQuitarIva)
        for precio in ["1.5", "150,000", "abc", "0", "0,00"] {
            estado.escribir(precio: precio)
            #expect(!estado.sePuedeQuitarIva, "\(precio)")
        }
        for precio in ["100.000", "$ 100.000.-", "100000"] {
            estado.escribir(precio: precio)
            #expect(estado.sePuedeQuitarIva, "\(precio)")
        }
    }

    @Test func unPrecioGuardadoNoDejaUnHueco() async throws {
        let estado = await primero("")
        // Su lugar, desde antes de escribir: después nada se corre.
        #expect(estado.iva.ocupaLugar(con: ""))
        estado.escribir(precio: "1.5")
        #expect(estado.iva.ocupaLugar(con: estado.precio))
        estado.escribir(precio: "50.000")
        #expect(await estado.guardar())

        let otraVez = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        await otraVez.iniciar()
        #expect(otraVez.precio == "50.000" && !otraVez.iva.ocupaLugar(con: otraVez.precio))
        otraVez.escribir(precio: "50.0001")
        #expect(otraVez.iva.ocupaLugar(con: otraVez.precio))
    }

    @Test func conNetoJustoElCampoPasaAlNeto() async throws {
        let estado = await primero("$ 100.000.-")
        estado.quitarIva()
        // Apretarlo dos veces es una sola.
        #expect(!estado.sePuedeQuitarIva)
        estado.quitarIva()
        await estado.quitandoIva?.value
        #expect(estado.precio == "84.034")
        #expect(texto(estado) == "$100.000 con IVA son $84.034 sin IVA.")
        await estado.calculando?.value
        #expect(estado.totales?.total == "100000")
        // Con el IVA ya quitado no se ofrece, y pedirlo no hace nada.
        #expect(!estado.sePuedeQuitarIva)
        estado.quitarIva()
        await estado.quitandoIva?.value
        #expect(estado.precio == "84.034")

        // Al guardar la frase sigue, y todavía se puede volver.
        #expect(await estado.guardar())
        #expect(estado.ivaQuitado && !estado.sePuedeQuitarIva)
        estado.deshacerIva()
        #expect(estado.precio == "$ 100.000.-" && texto(estado) == nil && estado.sinGuardar)
        #expect(estado.sePuedeQuitarIva)
    }

    @Test func sinNetoJustoEligeLaPersona() async throws {
        let estado = await primero("34.000")
        estado.quitarIva()
        await estado.quitandoIva?.value
        #expect(estado.precio == "34.000", "no se cambia nada")
        #expect(texto(estado) == "No hay un precio que dé justo $34.000.")
        guard case .elegir(let opciones) = estado.iva.paso(para: estado.precio) else {
            Issue.record("tiene que quedar por elegir")
            return
        }
        #expect(opciones.map(\.total) == ["33999", "34001"])
        estado.noQuitarIva()
        #expect(estado.precio == "34.000" && texto(estado) == nil && estado.sePuedeQuitarIva)

        estado.quitarIva()
        await estado.quitandoIva?.value
        estado.elegir(neto: opciones[0])
        #expect(estado.precio == "28.571")
        #expect(texto(estado) == "$33.999 con IVA son $28.571 sin IVA.")
        await estado.calculando?.value
        #expect(estado.totales?.total == "33999")
        estado.deshacerIva()
        #expect(estado.precio == "34.000")
    }

    @Test func conLaEleccionAbiertaEnterNoGuarda() async throws {
        let estado = await primero("34.000")
        estado.quitarIva()
        await estado.quitandoIva?.value
        await estado.enter()
        #expect(estado.sinGuardar && estado.eligiendoIva && estado.precio == "34.000")
        estado.noQuitarIva()
        await estado.enter()
        #expect(!estado.sinGuardar)
    }

    @Test func editarElPrecioQuitaLaFrase() async throws {
        let estado = await primero("100.000")
        estado.quitarIva()
        await estado.quitandoIva?.value
        estado.escribir(descripcion: "Asesoría larga")
        #expect(texto(estado) != nil, "la descripción no tiene que ver")
        estado.escribir(precio: "84.0345")
        #expect(texto(estado) == nil)
        estado.escribir(precio: "84.034")
        #expect(texto(estado) == nil && estado.sePuedeQuitarIva)
        estado.deshacerIva()
        #expect(estado.precio == "84.034")
    }

    @Test func unaRespuestaViejaNoPisaLoNuevo() async throws {
        let estado = await primero("100.000")
        estado.quitarIva()
        let vieja = estado.quitandoIva
        estado.escribir(precio: "50.000")
        await vieja?.value
        #expect(estado.precio == "50.000" && texto(estado) == nil)

        // Aunque se vuelva a escribir lo mismo, o se pida otra vez.
        estado.escribir(precio: "100.000")
        estado.quitarIva()
        let otra = estado.quitandoIva
        estado.escribir(precio: "34.000")
        estado.quitarIva()
        await otra?.value
        await estado.quitandoIva?.value
        #expect(estado.precio == "34.000" && estado.eligiendoIva)
    }

    @Test func unaFallaSeDiceYDejaLoEscrito() async throws {
        // Este lo rechaza el motor: en pesos no hay decimales.
        let estado = await primero("100,5")
        estado.quitarIva()
        await estado.quitandoIva?.value
        #expect(estado.precio == "100,5")
        #expect(texto(estado)?.hasPrefix("El precio ") == true)
        // Se puede intentar de nuevo.
        #expect(estado.sePuedeQuitarIva)

        estado.escribir(precio: "100.000")
        await base.puente.cerrar()
        estado.quitarIva()
        await estado.quitandoIva?.value
        #expect(estado.precio == "100.000" && texto(estado) == ErrorPuente.interno.message)
    }
}
