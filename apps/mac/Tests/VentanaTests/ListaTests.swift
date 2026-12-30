import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

@MainActor
@Suite(.conTope) struct ListaTests {
    let base: BaseDePrueba
    let empresa: String

    init() async throws {
        base = try BaseDePrueba()
        empresa = try await base.conEmpresa()
    }

    private func nuevaLista() -> EstadoBusqueda<BorradorResumido> {
        let puente = base.puente
        let empresa = self.empresa
        return EstadoBusqueda { buscar, estado, pagina in
            try await puente.borradores(
                empresa: empresa, estado: estado, buscar: buscar, pagina: pagina)
        }
    }

    private func crear(_ cuantos: Int, cliente: String? = nil) async throws {
        for _ in 0..<cuantos {
            _ = try await base.puente.mandar(
                PedidoConClave<BorradorVisto>(
                    empresa: empresa, borrador: Contenido(clienteId: cliente, fecha: "2026-12-24")))
        }
    }

    @Test func seBuscaPorClienteYPorRut() async throws {
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        try await crear(1, cliente: cliente.id)
        try await crear(2)
        let lista = nuevaLista()
        lista.cargar()
        await lista.pidiendo?.value
        #expect(lista.datos.count == 3)
        #expect(!lista.estaFiltrando)
        for texto in ["ALMACEN", "22.222.222", " inventado "] {
            lista.escribir(buscar: texto)
            await lista.pidiendo?.value
            #expect(lista.datos.map(\.cliente?.id) == [cliente.id], "\(texto)")
        }
        lista.escribir(buscar: "nadie")
        await lista.pidiendo?.value
        #expect(lista.datos.isEmpty)
        #expect(lista.estaFiltrando)
        #expect(!lista.cargando)
    }

    @Test func sinNingunoLoDice() async {
        let lista = nuevaLista()
        lista.cargar()
        await lista.pidiendo?.value
        #expect(lista.porQueVacia(hayDescartados: false).hasPrefix("Todavía no tienes"))
        lista.mostrar(estado: .completo)
        await lista.pidiendo?.value
        #expect(lista.porQueVacia(hayDescartados: false).hasPrefix("No hay ninguno en «Borrador completo»"))
        lista.escribir(buscar: "nadie")
        await lista.pidiendo?.value
        #expect(lista.porQueVacia(hayDescartados: false).hasPrefix("Nada calza"))
    }

    @Test func diceQueSeVendioYSeBuscaPorEso() async throws {
        func item(_ que: String) -> Item {
            Item(descripcion: que, cantidad: "1", precioUnitario: "1000", impuesto: "iva")
        }
        for items in [[], [item("Leña seca")], [item("Pan amasado"), item("Queso"), item("Té")]] {
            _ = try await base.puente.mandar(
                PedidoConClave<BorradorVisto>(empresa: empresa, borrador: Contenido(items: items)))
        }
        let lista = nuevaLista()
        lista.cargar()
        await lista.pidiendo?.value
        let filas = Set(lista.datos.map { ($0.vendido ?? "nada") + $0.otros })
        #expect(filas == ["nada", "Leña seca", "Pan amasado y 2 más"])
        // Si calza uno que no es el primero, se ve ese: así se sabe por qué salió.
        for (texto, vendido) in [("LENA", "Leña seca"), ("queso", "Queso y 2 más")] {
            lista.escribir(buscar: texto)
            await lista.pidiendo?.value
            #expect(lista.datos.map { ($0.vendido ?? "nada") + $0.otros } == [vendido], "\(texto)")
        }
    }

    @Test func seFiltraPorEstado() async throws {
        try await crear(1)
        let lista = nuevaLista()
        lista.mostrar(estado: .completo)
        await lista.pidiendo?.value
        #expect(lista.datos.isEmpty)
        lista.mostrar(estado: .borrador)
        await lista.pidiendo?.value
        #expect(lista.datos.count == 1)
    }

    @Test func vaDeA50PorPagina() async throws {
        try await crear(51)
        let lista = nuevaLista()
        lista.cargar()
        await lista.pidiendo?.value
        #expect(lista.datos.count == 50)
        #expect(lista.hayMas)
        lista.pasar(a: 2)
        await lista.pidiendo?.value
        #expect(lista.datos.count == 1)
        #expect(!lista.hayMas)
        // Una página que quedó vacía no es una búsqueda que no calza.
        lista.pasar(a: 3)
        await lista.pidiendo?.value
        #expect(lista.datos.isEmpty)
        #expect(lista.porQueVacia(hayDescartados: false).hasPrefix("En esta página ya no hay"))
        // Buscar vuelve a la primera.
        lista.escribir(buscar: "x")
        #expect(lista.pagina == 1)
    }

    @Test func soloValeLaUltimaRespuesta() async throws {
        let esperas = Caja<[CheckedContinuation<Void, Never>]>([])
        let lista = EstadoBusqueda<Cliente> { buscar, _, _ in
            if buscar == "a" { await withCheckedContinuation { esperas.valor.append($0) } }
            return Pagina(
                datos: [Cliente(id: buscar, nombre: buscar, identificador: "1-9")], pagina: 1,
                hayMas: false)
        }
        lista.escribir(buscar: "a")
        let vieja = lista.pidiendo
        try await esperar("que llegue la primera búsqueda") { !esperas.valor.isEmpty }
        lista.escribir(buscar: "ab")
        await lista.pidiendo?.value
        esperas.valor[0].resume()
        await vieja?.value
        #expect(lista.datos.map(\.id) == ["ab"])
    }

    /// Decir «no tienes» sin saberlo haría creer que se perdieron.
    @Test func noHayNadaSoloSiSeSabe() async {
        let falla = Caja(true)
        let hay = Caja(false)
        let lista = EstadoBusqueda<Cliente> { buscar, _, _ in
            if falla.valor { throw ErrorPuente.interno }
            let uno = Cliente(id: "1", nombre: "Almacén", identificador: "1-9")
            return Pagina(datos: hay.valor && buscar.isEmpty ? [uno] : [], pagina: 1, hayMas: false)
        }
        #expect(!lista.noHayNada, "sin preguntar")
        lista.cargar()
        #expect(!lista.noHayNada, "cargando")
        await lista.pidiendo?.value
        #expect(!lista.noHayNada, "falló")
        #expect(lista.falla != nil)
        // «Reintentar»: lo mismo otra vez, sin cambiar lo escrito.
        falla.valor = false
        lista.cargar()
        await lista.pidiendo?.value
        #expect(lista.noHayNada && lista.falla == nil)
        hay.valor = true
        lista.escribir(buscar: "zzz")
        await lista.pidiendo?.value
        #expect(lista.datos.isEmpty && !lista.noHayNada, "buscando")
        lista.escribir(buscar: "")
        #expect(!lista.noHayNada, "al borrar, el buscador no se va")
        await lista.pidiendo?.value
        #expect(!lista.noHayNada && lista.datos.count == 1)
    }

    @Test func conLasFlechasSeEntraALasFilas() async {
        let lista = EstadoBusqueda<Cliente> { buscar, _, _ in
            let datos = ["1", "2", "3"].map { Cliente(id: $0, nombre: "Uno \($0)", identificador: "1-9") }
            return Pagina(
                datos: buscar == "nada" ? [] : buscar.isEmpty ? datos : [datos[2]], pagina: 1,
                hayMas: false)
        }
        lista.cargar()
        lista.mover(1)
        #expect(lista.marcado == nil, "todavía cargando")
        await lista.pidiendo?.value
        #expect(lista.elDeEnter == nil, "hay tres: Enter no adivina")
        lista.mover(1)
        #expect(lista.elDeEnter?.id == "1")
        lista.mover(1)
        lista.mover(1)
        lista.mover(1)
        #expect(lista.elDeEnter?.id == "3", "la última no da la vuelta")
        lista.mover(-1)
        #expect(lista.elDeEnter?.id == "2")
        lista.mover(1, aLaVista: 2)
        #expect(lista.elDeEnter?.id == "2", "no pasa de lo que se ve")
        lista.mover(-1)
        lista.mover(-1)
        #expect(lista.marcado == nil && lista.elDeEnter == nil, "vuelve al buscador")

        // Al escribir, la marca no queda en algo que ya no se ve.
        lista.mover(1)
        lista.escribir(buscar: "uno 3")
        #expect(lista.marcado == nil && lista.elDeEnter == nil)
        await lista.pidiendo?.value
        #expect(lista.elDeEnter?.id == "3", "queda uno: Enter lo elige")
        lista.escribir(buscar: "nada")
        await lista.pidiendo?.value
        lista.mover(1)
        #expect(lista.marcado == nil && lista.elDeEnter == nil)
    }

    @Test func siFallaLoDiceYSePuedeReintentar() async {
        let falla = Caja(true)
        let lista = EstadoBusqueda<Cliente> { _, _, _ in
            if falla.valor { throw ErrorPuente.interno }
            return Pagina(datos: [], pagina: 1, hayMas: false)
        }
        lista.cargar()
        await lista.pidiendo?.value
        #expect(lista.falla == ErrorPuente.interno.message)
        falla.valor = false
        lista.cargar()
        await lista.pidiendo?.value
        #expect(lista.falla == nil)
    }
}
