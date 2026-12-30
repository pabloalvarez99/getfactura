import Comun
import Foundation
import Observation

/// Los datos de la empresa o de un cliente nuevo, mientras se escriben. Salvo el nombre, dice lo mismo
/// que la web.
@MainActor
@Observable
final class EstadoFicha: Identifiable {
    enum Campo: CaseIterable, Hashable {
        case identificador, nombre, actividad, direccion, localidad, correo, telefono

        /// Sin estos, un borrador no se puede marcar como completo.
        static let paraCompletar = [Campo.actividad, .direccion, .localidad]

        var etiqueta: String {
            switch self {
            case .identificador: "RUT"
            case .nombre: "Nombre o razón social"
            case .actividad: "Giro"
            case .direccion: "Dirección"
            case .localidad: "Comuna"
            case .correo: "Correo (opcional)"
            case .telefono: "Teléfono (opcional)"
            }
        }

        var ayuda: String {
            switch self {
            case .identificador: "Ejemplo: 11.111.111-1"
            case .nombre:
                "Una persona pone su nombre completo. Una empresa, su nombre legal: Comercial Inventada SpA"
            case .actividad: "A qué se dedica, según el SII. Ejemplo: Diseño gráfico"
            default: ""
            }
        }

        fileprivate var lugar: WritableKeyPath<Ficha, String> {
            switch self {
            case .identificador: \.identificador
            case .nombre: \.nombre
            case .actividad: \.actividad
            case .direccion: \.direccion
            case .localidad: \.localidad
            case .correo: \.correo
            case .telefono: \.telefono
            }
        }

        fileprivate init?(codigo: String) {
            switch codigo {
            case "identificador_invalido", "cliente_repetido": self = .identificador
            case "nombre_invalido": self = .nombre
            case "actividad_invalida": self = .actividad
            case "direccion_invalida": self = .direccion
            case "localidad_invalida": self = .localidad
            case "correo_invalido": self = .correo
            case "telefono_invalido": self = .telefono
            default: return nil
            }
        }
    }

    let titulo: String
    private(set) var ficha: Ficha
    private(set) var errores: [Campo: String] = [:]
    /// Lo que falló y no es de un campo, como se lee.
    private(set) var falla: String?
    private(set) var guardando = false {
        didSet { if guardando, !oldValue { guardados += 1 } }
    }
    /// Cuántas veces se guardó. Cada una es otra espera: dos seguidas no se suman.
    private(set) var guardados = 0
    /// Otra ventana cambió estos datos: esto es lo que hay guardado, y hay que elegir.
    private(set) var conflicto: FichaGuardada?

    private var inicial: Ficha
    /// `nil` si es una ficha nueva.
    private var version: Int64?
    /// Lo que se mandó y no se sabe si quedó.
    private var sinRespuesta: [Ficha] = []
    private let leer: @MainActor () async throws -> FichaGuardada?
    private let enviar: @MainActor (Ficha, Int64?) async throws -> Void

    /// `enviar` guarda y, si quedó, cierra la ficha. `leer` trae lo que hay guardado ahora.
    init(
        titulo: String, guardada: FichaGuardada? = nil,
        leer: @escaping @MainActor () async throws -> FichaGuardada? = { nil },
        enviar: @escaping @MainActor (Ficha, Int64?) async throws -> Void
    ) {
        self.titulo = titulo
        self.leer = leer
        self.enviar = enviar
        version = guardada?.version
        let partida = guardada.map { Self.comoSeEscribe($0.ficha) } ?? Ficha()
        inicial = partida
        ficha = partida
    }

    private static func comoSeEscribe(_ ficha: Ficha) -> Ficha {
        var ficha = ficha
        ficha.identificador = Rut.mostrar(ficha.identificador)
        return ficha
    }

    var sinGuardar: Bool { conflicto != nil || ficha != inicial }
    var primerError: Campo? { Campo.allCases.first { errores[$0] != nil } }

    /// Al corregir una ficha guardada, se parte en lo que falta para completar un borrador.
    var primerCampo: Campo {
        version == nil ? .identificador : porCompletar(desde: 0) ?? .identificador
    }

    /// A dónde pasa Enter. `nil`: guarda.
    func siguiente(a campo: Campo) -> Campo? {
        if version == nil {
            // En una nueva pasa por todo lo que hará falta; vacío también se puede pasar.
            let orden = [Campo.identificador, .nombre] + Campo.paraCompletar
            guard let lugar = orden.firstIndex(of: campo), lugar + 1 < orden.count else { return nil }
            return orden[lugar + 1]
        }
        let lugar = Campo.paraCompletar.firstIndex(of: campo).map { $0 + 1 } ?? 0
        return porCompletar(desde: lugar)
    }

    private func porCompletar(desde lugar: Int) -> Campo? {
        Campo.paraCompletar.dropFirst(lugar).first { texto($0).sinOrillas.isEmpty }
    }

    func texto(_ campo: Campo) -> String { ficha[keyPath: campo.lugar] }

    func escribir(_ campo: Campo, _ nuevo: String) {
        guard nuevo != texto(campo) else { return }
        ficha[keyPath: campo.lugar] = nuevo
        errores[campo] = nil
        falla = nil
    }

    func ordenarRut() { ficha.identificador = Rut.ordenar(ficha.identificador) }

    @discardableResult
    func guardar() async -> Bool {
        // Con un choque, insistir no pisa nada: hay que elegir.
        guard !guardando, conflicto == nil else { return false }
        ordenarRut()
        falla = nil
        errores = [:]
        // Todo lo que se ve de inmediato se marca junto.
        errores[.identificador] = Rut.problema(ficha.identificador)
        if ficha.nombre.sinOrillas.isEmpty { errores[.nombre] = "Falta el nombre o la razón social." }
        guard errores.isEmpty else { return false }

        guardando = true
        defer { guardando = false }
        do {
            try await mandar(ficha)
            return true
        } catch {
            let error = error as? ErrorPuente ?? .interno
            if error.code == "version_desactualizada", let actual = try? await leer() {
                conflicto = actual
            } else if let campo = Campo(codigo: error.code) {
                errores[campo] = error.message
            } else {
                falla = error.esIncierto ? error.message : "No quedó guardado. \(error.message)"
            }
            return false
        }
    }

    private func mandar(_ datos: Ficha) async throws {
        do {
            try await enviar(datos, version)
            sinRespuesta = []
        } catch {
            let falla = error as? ErrorPuente ?? .interno
            if falla.esIncierto { sinRespuesta.append(datos) }
            // Si lo guardado es lo que se mandó desde aquí, no lo cambió otra ventana.
            guard falla.code == "version_desactualizada", let actual = try? await leer(),
                (sinRespuesta + [datos]).contains(where: { $0.esLoMismo(que: actual.ficha) })
            else { throw error }
            sinRespuesta = []
            version = actual.version
            try await mandar(datos)
        }
    }

    /// Después de un choque: queda lo escrito aquí.
    @discardableResult
    func guardarLoMio() async -> Bool {
        guard let actual = conflicto else { return false }
        version = actual.version
        inicial = Self.comoSeEscribe(actual.ficha)
        conflicto = nil
        return await guardar()
    }

    /// Después de un choque: se sigue con lo que guardó la otra ventana.
    func usarLoGuardado() {
        guard let actual = conflicto else { return }
        version = actual.version
        inicial = Self.comoSeEscribe(actual.ficha)
        ficha = inicial
        conflicto = nil
        errores = [:]
    }
}
