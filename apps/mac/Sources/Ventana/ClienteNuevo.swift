import Comun

/// Crea un cliente una sola vez, aunque no se sepa si quedó y se corrijan los datos, incluso el RUT,
/// antes de reintentar.
@MainActor
final class ClienteNuevo {
    private struct Pendiente {
        var datos: Ficha
        var pedido: PedidoConClave<Cliente>
    }

    private let puente: Puente
    private let empresa: String
    private var pendiente: Pendiente?
    /// El que ya quedó: desde ahí se corrige.
    private var creado: String?

    init(puente: Puente, empresa: String) {
        self.puente = puente
        self.empresa = empresa
    }

    /// Lo que quedó, para la ficha: ahí se ve si es lo que se mandó o lo cambió otra ventana.
    func leer() async throws -> FichaGuardada? {
        guard let creado else { return nil }
        return try await puente.cliente(empresa: empresa, id: creado)
    }

    /// `version` es la que ya revisó la ficha. Sin ella no se edita uno que ya quedó.
    func guardar(_ datos: Ficha, version: Int64?) async throws -> Cliente {
        if let anterior = pendiente, anterior.datos != datos {
            // Primero se aclara qué pasó con el que quedó sin respuesta.
            do {
                _ = try await crear(anterior)
            } catch let error as ErrorPuente where !error.esIncierto {
                // Rechazado: no hay nada, y se crea con los datos nuevos.
            }
        }
        guard let creado else {
            if let pendiente { return try await crear(pendiente) }
            let pedido = try PedidoConClave<Cliente>(empresa: empresa, cliente: datos)
            return try await crear(Pendiente(datos: datos, pedido: pedido))
        }
        guard let version else {
            throw ErrorPuente(
                code: "version_desactualizada",
                message: "No se pudo leer lo que ya había de este cliente. Inténtalo de nuevo.")
        }
        let quedo = try await puente.editar(
            empresa: empresa, cliente: creado, ficha: datos, version: version)
        return Cliente(id: quedo.id, nombre: quedo.ficha.nombre, identificador: quedo.ficha.identificador)
    }

    private func crear(_ este: Pendiente) async throws -> Cliente {
        pendiente = este
        do {
            let cliente = try await puente.mandar(este.pedido)
            pendiente = nil
            creado = cliente.id
            return cliente
        } catch {
            if (error as? ErrorPuente)?.esIncierto == false { pendiente = nil }
            throw error
        }
    }
}
