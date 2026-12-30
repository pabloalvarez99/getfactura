import Comun
import Foundation
import Observation

/// Una lista que se busca, se filtra y se pasa de página. Solo vale la última respuesta pedida.
@MainActor
@Observable
final class EstadoBusqueda<Dato: Decodable & Identifiable & Sendable> {
    typealias Pedir = @MainActor (String, EstadoDeBorrador?, Int) async throws -> Pagina<Dato>

    private(set) var buscar = ""
    private(set) var estado: EstadoDeBorrador?
    private(set) var pagina = 1
    private(set) var datos: [Dato] = []
    private(set) var hayMas = false
    private(set) var cargando = false
    private(set) var falla: String?
    /// La fila donde está el teclado. `nil`: sigue en el buscador.
    private(set) var marcado: Dato.ID?

    /// Ya hubo una respuesta: antes no se sabe si hay algo.
    private var respondio = false

    private let pedir: Pedir
    private var turno = 0
    /// Las pruebas esperan aquí la respuesta.
    @ObservationIgnored private(set) var pidiendo: Task<Void, Never>?

    init(pedir: @escaping Pedir) { self.pedir = pedir }

    var estaFiltrando: Bool { !buscar.sinOrillas.isEmpty || estado != nil || pagina > 1 }

    /// De verdad no hay ninguno: no está cargando, no falló y no se está buscando.
    var noHayNada: Bool {
        respondio && datos.isEmpty && !cargando && falla == nil && !estaFiltrando
    }

    /// Lo que elige Enter desde el buscador: la fila marcada, o la única. Con duda, nada.
    var elDeEnter: Dato? {
        guard !cargando else { return nil }
        if let marcado { return datos.first { $0.id == marcado } }
        return datos.count == 1 ? datos[0] : nil
    }

    /// Las flechas, desde el buscador: baja y sube por las filas. Más arriba de la primera, vuelve.
    func mover(_ pasos: Int, aLaVista: Int = .max) {
        guard !cargando else { return }
        let filas = Array(datos.prefix(aLaVista))
        let actual = filas.firstIndex { $0.id == marcado } ?? -1
        let nueva = min(actual + pasos, filas.count - 1)
        marcado = nueva < 0 ? nil : filas[nueva].id
    }

    func escribir(buscar nuevo: String) {
        guard nuevo != buscar else { return }
        buscar = nuevo
        pagina = 1
        cargar(pausa: .milliseconds(120))
    }

    func mostrar(estado nuevo: EstadoDeBorrador?) {
        guard nuevo != estado else { return }
        estado = nuevo
        pagina = 1
        cargar()
    }

    func pasar(a nueva: Int) {
        pagina = max(nueva, 1)
        cargar()
    }

    /// `pausa`: cuánto se espera por si la persona sigue escribiendo.
    func cargar(pausa: Duration = .zero) {
        turno += 1
        let mio = turno
        cargando = true
        falla = nil
        marcado = nil
        let texto = buscar.sinOrillas
        let (filtro, hoja) = (estado, pagina)
        pidiendo = Task {
            if pausa > .zero { try? await Task.sleep(for: pausa) }
            guard mio == turno else { return }
            do {
                let respuesta = try await pedir(texto, filtro, hoja)
                guard mio == turno else { return }
                datos = respuesta.datos
                hayMas = respuesta.hayMas
                respondio = true
            } catch {
                guard mio == turno else { return }
                datos = []
                hayMas = false
                falla = (error as? ErrorPuente ?? .interno).message
            }
            cargando = false
        }
    }
}
