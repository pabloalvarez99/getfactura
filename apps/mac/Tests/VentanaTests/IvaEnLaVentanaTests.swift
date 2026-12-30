import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

/// Para quien acordó «$100.000 final». La cuenta es del motor: aquí se prueba qué se hace con ella.
@MainActor
@Suite(.conTope) struct IvaEnLaVentanaTests {
    private let base: BaseDePrueba

    init() throws { base = try BaseDePrueba() }

    private func editor(_ precios: String...) async throws -> EstadoEditor {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        for (lugar, precio) in precios.enumerated() {
            if lugar > 0 { _ = estado.agregarLinea() }
            estado.escribir(lugar, .descripcion, "Asesoría")
            estado.escribir(lugar, .precio, precio)
        }
        return estado
    }

    private func texto(_ estado: EstadoEditor, _ lugar: Int = 0) -> String? {
        let linea = estado.lineas[lugar]
        return linea.iva.texto(para: linea.precio, cadaUno: estado.cadaUno(linea))
    }

    /// El precio guardado ya es neto: ofrecerlo de nuevo invita a quitar el IVA dos veces.
    @Test func sobreUnPrecioGuardadoNoSeOfrece() async throws {
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.primero.escribir(descripcion: "Asesoría")
        app.primero.escribir(precio: "100.000")
        app.primero.quitarIva()
        await app.primero.quitandoIva?.value
        #expect(await app.guardar())

        let reabierta = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        await reabierta.iniciar()
        #expect(reabierta.precio == "84.034" && !reabierta.sePuedeQuitarIva)
        reabierta.escribir(descripcion: "Otra cosa")
        #expect(!reabierta.sePuedeQuitarIva, "el precio no se tocó")
        reabierta.escribir(precio: "119.000")
        #expect(reabierta.sePuedeQuitarIva)

        // Al pasar a la empresa, la frase sigue y todavía se deshace.
        app.agregarDatos()
        let ficha = try #require(app.ficha)
        ficha.escribir(.identificador, "11111111-1")
        ficha.escribir(.nombre, "Ejemplo SpA")
        #expect(await ficha.guardar())
        let editor = try #require(app.editor)
        #expect(texto(editor) == "$100.000 con IVA son $84.034 sin IVA.")
        #expect(!editor.sePuedeQuitarIva(editor.lineas[0]))

        // Al reabrirlo desde la lista ya no, y tampoco se ofrece.
        let otra = EstadoEditor(
            puente: base.puente, empresa: try #require(app.empresa?.id), visto: editor.visto)
        #expect(texto(otra) == nil && !otra.sePuedeQuitarIva(otra.lineas[0]))
        editor.deshacerIva(de: editor.lineas[0].id)
        #expect(editor.lineas[0].precio == "100.000")
        #expect(editor.sePuedeQuitarIva(editor.lineas[0]))
    }

    @Test func conLaEleccionAbiertaEnterNoGuarda() async throws {
        let otro = try await editor("34.000", "50.000")
        otro.quitarIva(de: otro.lineas[0].id)
        await otro.quitandoIva?.value
        await otro.enter()
        #expect(otro.visto == nil && otro.eligiendoIva)
        otro.noQuitarIva(de: otro.lineas[0].id)
        await otro.enter()
        #expect(otro.visto != nil && !otro.sinGuardar)
    }

    @Test func enElEditorCadaItemTieneLoSuyo() async throws {
        let estado = try await editor("100.000", "34.000", "34.000")
        estado.escribir(0, .cantidad, "3")
        estado.quitarIva(de: estado.lineas[0].id)
        await estado.quitandoIva?.value
        #expect(estado.lineas.map(\.precio) == ["84.034", "34.000", "34.000"])
        #expect(texto(estado) == "$100.000 con IVA son $84.034 sin IVA, cada uno.")
        estado.escribir(0, .cantidad, "1")
        #expect(texto(estado) == "$100.000 con IVA son $84.034 sin IVA.")

        // Se elige de a uno: abrir la segunda elección cierra la primera.
        for lugar in [1, 2] {
            estado.quitarIva(de: estado.lineas[lugar].id)
            await estado.quitandoIva?.value
        }
        #expect(estado.lineas.map(\.eligiendoIva) == [false, false, true])
        #expect(texto(estado, 2) == "No hay un precio que dé justo $34.000.")
        estado.escribir(2, .cantidad, "2")
        #expect(texto(estado, 2) == "Para uno solo, no hay un precio que dé justo $34.000.")
        #expect(estado.lineas[0].ivaQuitado, "la frase del primero sigue")
        guard case .elegir(let opciones) = estado.lineas[2].iva.paso(para: "34.000") else { return }
        estado.elegir(neto: opciones[1], en: estado.lineas[2].id)
        #expect(estado.lineas.map(\.precio) == ["84.034", "34.000", "28.572"])
        estado.deshacerIva(de: estado.lineas[0].id)
        #expect(estado.lineas.map(\.precio) == ["100.000", "34.000", "28.572"])
    }

    @Test func escCancelaLoUltimoQueSeAbrio() async throws {
        let estado = try await editor("34.000")
        let id = estado.lineas[0].id
        func quitar() async {
            estado.quitarIva(de: id)
            await estado.quitandoIva?.value
        }
        await quitar()
        // Sin cliente elegido, ese «Cancelar» no está.
        #expect(estado.escEsDelIva && !estado.escEsDelCliente)
        estado.noQuitarIva(de: id)
        estado.elegir(Cliente(id: "1", nombre: "Almacén", identificador: "1-9"))
        #expect(!estado.escEsDelIva && !estado.escEsDelCliente)

        estado.cambiarCliente()
        #expect(estado.escEsDelCliente)
        await quitar()
        #expect(estado.escEsDelIva && !estado.escEsDelCliente)
        // Cerrado ese, Esc es del que queda.
        estado.noQuitarIva(de: id)
        #expect(estado.escEsDelCliente && !estado.escEsDelIva)
        estado.noCambiarCliente()

        await quitar()
        estado.cambiarCliente()
        #expect(estado.escEsDelCliente && !estado.escEsDelIva)
        estado.noCambiarCliente()
        #expect(estado.escEsDelIva && !estado.escEsDelCliente)
    }

    @Test func aUnExentoNoSeLeQuitaNada() async throws {
        let empresa = try await base.conEmpresa()
        let item = Item(
            descripcion: "Exento", cantidad: "1", precioUnitario: "20000", impuesto: "exento")
        let visto = try await base.puente.mandar(
            PedidoConClave<BorradorVisto>(empresa: empresa, borrador: Contenido(items: [item])))
        let estado = EstadoEditor(puente: base.puente, empresa: empresa, visto: visto)
        #expect(!estado.sePuedeQuitarIva(estado.lineas[0]))
        estado.quitarIva(de: estado.lineas[0].id)
        await estado.quitandoIva?.value
        #expect(estado.lineas[0].precio == "20.000")
    }

    /// ⌘E: quita y deshace, en la línea donde se está escribiendo.
    @Test func elMenuSirveEnLasDosVentanas() async throws {
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        #expect(!app.sePuedeQuitarIva && !app.ivaQuitado)
        app.primero.escribir(precio: "100.000")
        #expect(app.sePuedeQuitarIva)
        app.cambiarIva()
        await app.primero.quitandoIva?.value
        #expect(app.primero.precio == "84.034" && app.ivaQuitado)
        app.cambiarIva()
        #expect(app.primero.precio == "100.000" && !app.ivaQuitado)

        let estado = try await editor("100.000", "119.000")
        #expect(estado.lineaDelMenu == nil, "con dos no se adivina")
        estado.lineaActiva = estado.lineas[1].id
        #expect(estado.lineaDelMenu?.id == estado.lineas[1].id)
        estado.quitarLinea(estado.lineas[1].id)
        #expect(estado.lineaDelMenu?.id == estado.lineas[0].id)
    }
}
