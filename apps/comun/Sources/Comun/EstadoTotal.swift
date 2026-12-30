import Foundation
import Observation

/// El total de lo que está escrito. Lo calcula el motor, y solo vale la última respuesta pedida.
@MainActor
@Observable
public final class EstadoTotal {
    /// `nil` mientras no se puede calcular.
    public private(set) var totales: Totales?
    /// Por qué no hay total, o que todavía se calcula.
    public private(set) var porQueNo: String?

    public static let calculando = "Calculando…"

    /// El motor demora milisegundos: recién después de esto se borra el total anterior. Antes sería
    /// un parpadeo con cada tecla.
    @ObservationIgnored private let plazo: Duration
    @ObservationIgnored private var turno = 0
    /// Las pruebas esperan aquí la respuesta.
    @ObservationIgnored public private(set) var pidiendo: Task<Void, Never>?
    /// Corre desde el primer pedido sin respuesta: seguir escribiendo no lo alarga.
    @ObservationIgnored public private(set) var demora: Task<Void, Never>?

    public init(plazo: Duration = .milliseconds(100)) { self.plazo = plazo }

    /// `motivo`: cómo se lee una falla en esa ventana.
    public func pedir(
        _ calcular: @escaping @MainActor () async throws -> Totales,
        motivo: @escaping @MainActor (any Error) -> String
    ) {
        turno += 1
        let mio = turno
        if demora == nil {
            demora = Task {
                try? await Task.sleep(for: plazo)
                if !Task.isCancelled { (totales, porQueNo) = (nil, Self.calculando) }
            }
        }
        pidiendo = Task {
            do {
                let respuesta = try await calcular()
                if mio == turno { poner(respuesta) }
            } catch {
                if mio == turno { quitar("No se pudo calcular. \(motivo(error))") }
            }
        }
    }

    /// Lo que vino del motor junto con el borrador.
    public func poner(_ nuevos: Totales?) { terminar(nuevos, nil) }

    /// Con lo escrito no hay nada que calcular.
    public func quitar(_ motivo: String? = nil) { terminar(nil, motivo) }

    private func terminar(_ nuevos: Totales?, _ motivo: String?) {
        turno += 1
        demora?.cancel()
        demora = nil
        (totales, porQueNo) = (nuevos, motivo)
    }
}
