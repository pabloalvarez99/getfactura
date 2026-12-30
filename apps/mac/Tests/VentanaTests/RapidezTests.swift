import Apoyo
import Foundation
import Testing

@testable import Ventana

/// Que la base grande sea lo que dice `Rapidez.swift`: si no, se mediría otra cosa.
@MainActor
@Suite(.conTope) struct RapidezTests {
    @Test func cadaBusquedaDaLoQueSeEspera() {
        let todos = 0..<BaseGrande.borradores
        #expect(todos.filter { $0 % BaseGrande.clientes == 777 }.count == BaseGrande.busquedas[0].salen)
        #expect(BaseGrande.cliente(777).nombre == "Almacén Inventado 0777 Ltda.")
        let conZapallo = todos.filter { numero in
            BaseGrande.borrador(numero, cliente: "x").items.contains { $0.descripcion.hasPrefix("Zapallo") }
        }
        #expect(conZapallo.count == BaseGrande.busquedas[1].salen)
        #expect(BaseGrande.rut(11_111_111) == "11111111-1" && BaseGrande.rut(22_222_222) == "22222222-2")
    }

    /// Con pocos: el motor los acepta, y los primeros de la lista son los largos.
    @Test func elMotorLaAcepta() async throws {
        let base = try BaseDePrueba()
        try await BaseGrande.sembrar(en: base.ruta, clientes: 20, borradores: 60)
        try await base.puente.abrir(base.ruta)
        let hay = try await base.puente.resumen()
        #expect(hay.clientes == 20 && hay.borradores == 60)
        let empresa = try #require(try await base.puente.inicio().empresas.first?.id)
        let lista = try await base.puente.borradores(
            empresa: empresa, estado: nil, buscar: "", pagina: 1)
        #expect(lista.datos.count == 50)
        #expect(lista.datos.first?.items == BaseGrande.itemsDeUnLargo)
    }
}
