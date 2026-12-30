import Foundation
import Observation

/// Si el sistema tiene detenido un pedido al Llavero, por ejemplo mientras pide permiso. Mira solo eso:
/// otra demora no lo enciende.
@MainActor
@Observable
public final class EsperaDelLlavero {
    /// Pasó el plazo y el Llavero todavía no responde.
    public private(set) var seEspera = false
    /// Las pruebas lo cambian, para no esperar de verdad.
    @ObservationIgnored public var plazo: @MainActor () async -> Void = {
        try? await Task.sleep(for: .seconds(2))
    }
    @ObservationIgnored private var contando: Task<Void, Never>?

    public init() {}

    /// El mismo llavero, que además avisa justo antes y justo después de cada uso.
    public func mirar(_ llavero: any Llavero) -> any Llavero {
        // En fila: así «terminó» nunca llega antes que «partió».
        let (avisos, avisar) = AsyncStream.makeStream(of: Bool.self)
        Task { [weak self] in
            for await usando in avisos { self?.cambio(usando) }
        }
        return LlaveroMirado(llavero, avisar)
    }

    private func cambio(_ usando: Bool) {
        contando?.cancel()
        contando = nil
        if seEspera { seEspera = false }
        guard usando else { return }
        contando = Task { [weak self, plazo] in
            await plazo()
            if !Task.isCancelled { self?.seEspera = true }
        }
    }
}

private final class LlaveroMirado: Llavero {
    private let llavero: any Llavero
    private let avisar: AsyncStream<Bool>.Continuation

    init(_ llavero: any Llavero, _ avisar: AsyncStream<Bool>.Continuation) {
        self.llavero = llavero
        self.avisar = avisar
    }

    deinit { avisar.finish() }

    func leer() throws -> Data? {
        avisar.yield(true)
        defer { avisar.yield(false) }
        return try llavero.leer()
    }

    func guardar(_ llave: Data) throws {
        avisar.yield(true)
        defer { avisar.yield(false) }
        try llavero.guardar(llave)
    }
}
