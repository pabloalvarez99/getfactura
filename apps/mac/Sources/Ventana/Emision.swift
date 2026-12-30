import Comun
import Foundation
import Observation

/// Hace un documento una sola vez, aunque se apriete dos veces o no se sepa si quedó.
@MainActor
@Observable
final class Emision {
    enum Paso: Equatable {
        case lista
        case haciendo
        /// No quedó nada: se puede corregir y pedir de nuevo.
        case noSeHizo(String)
        /// No se sabe si quedó: solo se puede repetir el mismo pedido.
        case noSeSabe(String)
    }

    private(set) var paso = Paso.lista
    /// El pedido que quedó sin respuesta, con su texto y su clave. También está anotado en el disco.
    private var pendiente: PedidoConClave<DocumentoHecho>?
    private let prueba: EstadoPrueba
    let empresa: String

    /// `pendiente`: uno que quedó anotado cuando la app se cerró.
    init(prueba: EstadoPrueba, empresa: String, pendiente: PedidoConClave<DocumentoHecho>? = nil) {
        self.prueba = prueba
        self.empresa = empresa
        self.pendiente = pendiente
        if pendiente != nil { paso = .noSeSabe("getfactura se cerró antes de saberlo.") }
    }

    var espera: EsperaDelLlavero { prueba.espera }
    var haciendo: Bool { paso == .haciendo }
    var sinSaber: Bool { pendiente != nil && !haciendo }
    /// Si se puede cambiar lo que se va a hacer.
    var seElige: Bool { !haciendo && pendiente == nil }

    /// Lo que se corrige borra el error de antes.
    func corregir() { if case .noSeHizo = paso { paso = .lista } }

    /// `total` es el que se vio: queda anotado con el pedido, por si hay que revisarlo después.
    func hacer(total: String? = nil, _ armar: @MainActor () async throws -> DocumentoNuevo) async {
        // Antes de esperar nada: el segundo toque ya lo encuentra ocupado.
        guard seElige else { return }
        paso = .haciendo
        do {
            let nuevo = try await armar()
            // Al salir de una pausa sin la llave de antes, el certificado se pierde. Repetirlo no hace otro.
            try await prueba.puente.crearCertificado(empresa: empresa)
            try await prueba.asegurarFolios(de: nuevo.tipo, empresa: empresa)
            let pedido = try PedidoConClave<DocumentoHecho>(empresa: empresa, documento: nuevo)
            // Antes de mandarlo: si la app muere ahora, al volver se repite este mismo.
            try prueba.anotado.anotar(pedido, total: total)
            await mandar(pedido)
        } catch {
            // Todavía no se pedía el documento: no puede haber quedado.
            await noSeHizo(error as? ErrorPuente ?? .interno)
        }
    }

    /// «Revisar»: el mismo texto con la misma clave. Si había quedado, vuelve ese.
    func revisar() async {
        guard !haciendo, let pendiente else { return }
        paso = .haciendo
        await mandar(pendiente)
    }

    private func mandar(_ pedido: PedidoConClave<DocumentoHecho>) async {
        pendiente = pedido
        await prueba.antesDeMandar()
        do {
            let hecho = try await prueba.puente.mandar(pedido)
            pendiente = nil
            prueba.anotado.olvidar()
            paso = .lista
            prueba.alHacer(hecho)
        } catch {
            let error = error as? ErrorPuente ?? .interno
            if error.esIncierto {
                paso = .noSeSabe(error.message)
            } else {
                // El motor mira primero la clave: si la rechaza, con ella no hay nada hecho.
                pendiente = nil
                prueba.anotado.olvidar()
                await noSeHizo(error)
            }
        }
    }

    private func noSeHizo(_ error: ErrorPuente) async {
        paso = .noSeHizo(error.message)
        if error.code == "en_pausa" { await prueba.mirar() }
    }
}
