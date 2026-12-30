import Foundation
import Observation

/// La app de iPhone entre que se abre, se deja y se vuelve. Partir, salir y volver van en fila: si se
/// vuelve antes de terminar de salir, primero termina.
@MainActor
@Observable
public final class Sesion {
    public let estado: EstadoBorrador
    /// Ya se sabe qué había, también lo que quedó sin guardar.
    public private(set) var lista = false
    /// Lo que se ve quedó sin guardar la vez anterior.
    public private(set) var retomado = false
    /// Había algo sin guardar y no se pudo leer.
    public private(set) var noSeLeyo = false
    @ObservationIgnored private let pendiente: Pendiente
    @ObservationIgnored private var ultimo: Task<Void, Never>?

    public init(puente: Puente = Puente(), ruta: String) {
        estado = EstadoBorrador(puente: puente, ruta: ruta)
        pendiente = Pendiente(base: ruta)
    }

    public func partir() async {
        await enFila { [self] in
            await estado.iniciar()
            retomado = pendiente.devolver(a: estado)
            noSeLeyo = pendiente.noSeLeyo
            lista = true
        }
    }

    /// Lo escrito se anota al tiro: puede no haber tiempo para más.
    public func salir() async {
        pendiente.anotar(estado)
        await enFila { [self] in
            await estado.pausar()
            // Si alcanzó a guardarse, ya no está pendiente.
            pendiente.anotar(estado)
        }
    }

    public func volver() async {
        await enFila { [self] in await estado.reanudar() }
    }

    /// Cada vez que cambia lo escrito.
    public func anotar() { pendiente.anotar(estado) }

    public func guardar() async -> Bool {
        let quedo = await estado.guardar()
        if quedo { (retomado, noSeLeyo) = (false, false) }
        return quedo
    }

    private func enFila(_ paso: @escaping @MainActor () async -> Void) async {
        let anterior = ultimo
        let mio = Task {
            await anterior?.value
            await paso()
        }
        ultimo = mio
        await mio.value
    }
}
