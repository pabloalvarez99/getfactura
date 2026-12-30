import Apoyo
import Foundation
import Security
import Testing

@testable import Comun

/// La llave de la base de prueba. Aquí nadie toca el Llavero de la persona.
@MainActor
@Suite(.conTope) struct LlaveroTests {
    private let base: BaseDePrueba

    init() throws { base = try BaseDePrueba() }

    private func abierta(_ llavero: any Llavero) async throws -> (Puente, String) {
        let puente = Puente(llavero: llavero)
        try await puente.abrir(base.ruta)
        let empresa = try await puente.inicio().empresas.first?.id
        if let empresa { return (puente, empresa) }
        let nueva = try await puente.mandar(PedidoEmpezar(empresa: EmpresaNueva(.inventada)))
        return (puente, nueva.empresa.id)
    }

    @Test func seCreaUnaVezYSirveAlAbrirDeNuevo() async throws {
        let llavero = LlaveroEnMemoria()
        var (puente, empresa) = try await abierta(llavero)
        #expect(llavero.leer() == nil)
        try await puente.crearCertificado(empresa: empresa)
        let llave = try #require(llavero.leer())
        #expect(llave.count == 32)

        await puente.cerrar()
        (puente, empresa) = try await abierta(llavero)
        try await puente.pedirFolios(empresa: empresa, tipo: .boleta, cuantos: 5)
        #expect(try await puente.folios(empresa: empresa).pausa == nil)
        #expect(llavero.leer() == llave)
    }

    /// «No se pudo leer» nunca es «no hay»: ni otra llave, ni una base nueva, ni una pausa.
    @Test func siNoSeLeeNoSeAbreYDicePorQue() async throws {
        let roto = LlaveroRoto(alLeer: errSecMissingEntitlement)
        let puente = Puente(llavero: roto)
        let error = await #expect(throws: ErrorPuente.self) { try await puente.abrir(base.ruta) }
        #expect(error?.code == "llave_no_sirve")
        #expect(error?.message.contains("falta la firma") == true)
        #expect(error?.message.contains("-34018") == true)
        #expect(!FileManager.default.fileExists(atPath: base.ruta))
        #expect(!roto.guardo)

        // Cuando vuelve a leerse, parte como si nada.
        await puente.cerrar()
        let (bueno, empresa) = try await abierta(LlaveroEnMemoria())
        #expect(try await bueno.folios(empresa: empresa).pausa == nil)
    }

    @Test func siSeRompeDespuesTampocoCreaOtra() async throws {
        let roto = LlaveroRoto()
        let (puente, empresa) = try await abierta(roto)
        roto.alLeer = errSecInteractionNotAllowed
        let error = await #expect(throws: ErrorPuente.self) {
            try await puente.crearCertificado(empresa: empresa)
        }
        #expect(error?.message.contains("bloqueado") == true)
        #expect(!roto.guardo)
    }

    @Test func siNoSeGuardaLoDice() async throws {
        let roto = LlaveroRoto(alGuardar: errSecMissingEntitlement)
        let (puente, empresa) = try await abierta(roto)
        let error = await #expect(throws: ErrorPuente.self) {
            try await puente.crearCertificado(empresa: empresa)
        }
        #expect(error?.message.contains("falta la firma") == true)
        #expect(try await puente.folios(empresa: empresa).rangos.isEmpty)
    }

    @Test func unaLlaveNoPisaOtra() throws {
        let llavero = LlaveroEnMemoria()
        try llavero.guardar(Data(repeating: 1, count: 32))
        #expect(throws: FallaDelLlavero.self) { try llavero.guardar(Data(repeating: 2, count: 32)) }
        #expect(llavero.leer() == Data(repeating: 1, count: 32))
    }

    /// Solo lo que se le pediría al sistema: no se le pide nada.
    @Test func elDeVerdadEsSoloDeEsteEquipo() {
        let guarda = LlaveroProtegido.paraGuardar(Data(repeating: 1, count: 32))
        #expect(guarda[kSecUseDataProtectionKeychain] as? Bool == true)
        #expect(guarda[kSecAttrSynchronizable] as? Bool == false)
        #expect(
            guarda[kSecAttrAccessible] as? String
                == kSecAttrAccessibleWhenUnlockedThisDeviceOnly as String)
    }

    @Test func lasDosBasesNoSeCruzan() async throws {
        let (puente, _) = try await abierta(LlaveroEnMemoria())
        await puente.cerrar()
        let error = await #expect(throws: ErrorPuente.self) { try await base.puente.abrir(base.ruta) }
        #expect(error?.code == "base_no_disponible")
        #expect(rutaDeLaBaseDePrueba() != rutaDeLaBase())
    }

    @Test func elTestigoNoVaEnLasCopias() async throws {
        let llavero = LlaveroEnMemoria()
        let (puente, empresa) = try await abierta(llavero)
        try await puente.crearCertificado(empresa: empresa)
        await puente.cerrar()
        _ = try await abierta(llavero)
        let carpeta = URL(filePath: base.ruta + ".testigo")
        let valores = try carpeta.resourceValues(forKeys: [.isExcludedFromBackupKey])
        #expect(valores.isExcludedFromBackup == true)
    }
}
