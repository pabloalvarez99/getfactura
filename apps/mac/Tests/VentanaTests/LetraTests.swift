import Foundation
import Testing

@testable import Ventana

@MainActor
@Test func laLetraCreceYVuelve() {
    let letra = Letra()
    #expect(letra.escala == 1)
    letra.achicar()
    #expect(letra.escala == 1)
    letra.agrandar()
    #expect(letra.escala > 1)
    for _ in 0..<20 { letra.agrandar() }
    #expect(letra.escala == 2)
    letra.achicar()
    #expect(letra.escala < 2)
    letra.normal()
    #expect(letra.escala == 1)
    #expect(Letra(paso: 99).escala == 2)
}

@MainActor
@Test func laVentanaRecuerdaLaLetra() throws {
    let nombre = "getfactura-prueba-\(UUID())"
    let memoria = try #require(UserDefaults(suiteName: nombre))
    defer { memoria.removePersistentDomain(forName: nombre) }
    Letra(memoria: memoria).agrandar()
    #expect(Letra(memoria: memoria).paso == 1)
}

@MainActor
@Test func elCampoMideLoDeSuLetra() {
    let normal = Letra().altoDeCampo
    #expect(normal >= 13 && normal < 20)
    let grande = Letra(paso: 99).altoDeCampo
    #expect(grande > normal * 1.6)
    // Volver de la grande no deja nada pegado.
    #expect(Letra().altoDeCampo == normal)
}
