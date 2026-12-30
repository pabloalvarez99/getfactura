import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

/// Con dos empresas y un primer borrador en la misma base, la app muestra solo lo de la abierta.
@MainActor
@Suite(.conTope) struct EmpresasTests {
    let base: BaseDePrueba
    let app: EstadoApp
    /// La que abrió la app, y la otra.
    let mia: Suya
    let ajena: Suya

    struct Suya {
        let ficha: Ficha
        let apellido: String
        let empresa: String
        let cliente: Cliente
        let borrador: String
        let descartado: String
    }

    /// Lo mismo en las dos, con otro apellido: si algo se mezcla, se nota.
    private static func llenar(_ base: BaseDePrueba, _ ficha: Ficha, _ apellido: String) async throws -> Suya {
        let empresa = try await base.conEmpresa(ficha)
        // El mismo RUT en las dos: es el mismo cliente para dos empresas distintas.
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(
                empresa: empresa,
                cliente: Ficha(identificador: "33333333-3", nombre: "Taller \(apellido)")))
        var ids: [String] = []
        for que in ["Harina", "Leña"] {
            let item = Item(
                descripcion: "\(que) \(apellido)", cantidad: "1", precioUnitario: "1000", impuesto: "iva")
            let visto = try await base.puente.mandar(
                PedidoConClave<BorradorVisto>(
                    empresa: empresa, borrador: Contenido(clienteId: cliente.id, items: [item])))
            ids.append(visto.id)
            if que == "Leña" {
                _ = try await base.puente.cambiarEstado(
                    empresa: empresa, id: visto.id, a: .descartado, version: visto.version)
            }
        }
        return Suya(
            ficha: ficha, apellido: apellido, empresa: empresa, cliente: cliente, borrador: ids[0], descartado: ids[1])
    }

    init() async throws {
        base = try BaseDePrueba()
        let una = try await Self.llenar(base, .inventada, "Norte")
        let otra = try await Self.llenar(base, .almacen, "Sur")
        let suelto = Item(
            descripcion: "Harina suelta", cantidad: "1", precioUnitario: "1000", impuesto: "iva")
        _ = try await base.puente.guardar(
            pais: "CL", borrador: Contenido(fecha: Fecha.hoy(), items: [suelto]), version: nil)
        let inicio = try await base.puente.inicio()
        try #require(inicio.empresas.count == 2 && inicio.inicial != nil)

        app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        // Cuál abre lo decide el motor.
        let abierta = try #require(app.empresa)
        mia = abierta.id == una.empresa ? una : otra
        ajena = abierta.id == una.empresa ? otra : una
        try #require(abierta.id == mia.empresa)
    }

    @Test func laListaYBuscarSoloTraenLoSuyo() async throws {
        let lista = try #require(app.lista)
        await lista.pidiendo?.value
        #expect(app.hayMasEmpresas && lista.datos.map(\.id) == [mia.borrador])

        lista.escribir(buscar: "harina")
        await lista.pidiendo?.value
        #expect(lista.datos.map(\.id) == [mia.borrador])
        for deLaOtra in [ajena.cliente.nombre, "Harina \(ajena.apellido)", "suelta"] {
            lista.escribir(buscar: deLaOtra)
            await lista.pidiendo?.value
            #expect(lista.datos.isEmpty && lista.falla == nil, "\(deLaOtra)")
        }
        lista.escribir(buscar: "")
        lista.mostrar(estado: .descartado)
        await lista.pidiendo?.value
        #expect(lista.datos.map(\.id) == [mia.descartado])
    }

    @Test func losClientesSonLosSuyos() async throws {
        app.ir(a: .nuevo)
        let clientes = try #require(app.editor).clientes
        // El mismo RUT está en las dos: sale el suyo.
        for buscar in ["", "taller", "33333333-3"] {
            clientes.escribir(buscar: buscar)
            clientes.cargar()
            await clientes.pidiendo?.value
            #expect(clientes.datos == [mia.cliente], "\(buscar)")
        }
        clientes.escribir(buscar: ajena.cliente.nombre)
        await clientes.pidiendo?.value
        #expect(clientes.datos.isEmpty && clientes.falla == nil)
    }

    @Test func laVistaPreviaEsLaSuyaYLoAjenoNoSeAbre() async throws {
        app.ir(a: .borrador(mia.borrador))
        await app.abriendo?.value
        await app.verPrevia()
        let previa = try #require(app.previa)
        #expect(previa.borrador.id == mia.borrador)
        #expect(previa.empresa.ficha == mia.ficha)
        #expect(previa.cliente?.nombre == mia.cliente.nombre)
        app.previa = nil

        app.ir(a: .lista)
        app.ir(a: .borrador(ajena.borrador))
        await app.abriendo?.value
        #expect(app.falla?.que == "el borrador" && app.editor == nil)
    }
}
