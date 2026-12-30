import Comun
import Foundation
import Observation

/// Esta copia puede no tener los últimos documentos: la persona dice hasta qué folio usó, ve qué se
/// salta y recién ahí confirma.
@MainActor
@Observable
final class EstadoPausa {
    struct Campo: Identifiable, Equatable {
        let conocido: Pausa.Conocido
        var texto = ""

        var id: String { "\(conocido.rut) \(conocido.tipo.rawValue)" }
        var leido: Numero.Lectura { Numero.leer(texto, decimales: 0) }
        /// Un folio no es un monto: se cuenta de a uno, y el motor lo pide como número.
        var folio: Int? { if case .valor(let folio) = leido { Int(folio) } else { nil } }
        /// Mientras no escribe, no hay error que decir.
        var error: String? {
            guard !texto.sinOrillas.isEmpty else { return nil }
            if case .error(let motivo) = leido { return motivo }
            return folio == nil ? "Ese folio es demasiado grande. Revísalo." : nil
        }
    }

    enum Paso: Equatable {
        case preguntando
        case trabajando
        case porConfirmar([Reanudacion.Salto])
        /// Ya quedó, y no se pudo leer cómo: solo falta mirar de nuevo.
        case porMirar
    }

    let mensaje: String
    private(set) var campos: [Campo]
    private(set) var paso = Paso.preguntando
    /// Lo que se salta, a la vista en vez de los campos. Sigue ahí mientras se confirma.
    private(set) var viendo: [Reanudacion.Salto]?
    /// Lo que se salta lleva un rato a la vista: recién ahí se puede confirmar.
    private(set) var yaSeVio = false
    static let paraLeer = Duration.seconds(1)
    private(set) var falla: String?
    private let prueba: EstadoPrueba
    private let empresa: String

    init(pausa: Pausa, prueba: EstadoPrueba, empresa: String) {
        mensaje = pausa.mensaje
        // Vacíos: el que se conoce aquí puede no ser el último, y no se supone.
        campos = pausa.conocidos.map { Campo(conocido: $0) }
        self.prueba = prueba
        self.empresa = empresa
    }

    var espera: EsperaDelLlavero { prueba.espera }
    var trabajando: Bool { paso == .trabajando }
    var seEscribe: Bool { !trabajando && paso != .porMirar }
    var sePuede: Bool {
        switch paso {
        case .preguntando: campos.allSatisfy { $0.folio != nil }
        case .trabajando: false
        case .porConfirmar: yaSeVio
        case .porMirar: true
        }
    }

    /// Desde que la lista se ve. Dos golpes seguidos, de tecla o de clic, no alcanzan a confirmar.
    func dejarLeer() async {
        guard case .porConfirmar = paso else { return }
        do { try await Task.sleep(for: Self.paraLeer) } catch { return }
        if case .porConfirmar = paso { yaSeVio = true }
    }

    /// El campo al que pasa Enter. Con lo que se salta a la vista, ninguno.
    func siguiente(a cual: Int) -> Int? {
        paso == .preguntando && cual + 1 < campos.count ? cual + 1 : nil
    }

    /// Lo que se iba a saltar ya no vale con otro folio.
    func escribir(_ cual: Int, _ texto: String) {
        guard seEscribe, campos.indices.contains(cual), campos[cual].texto != texto else { return }
        campos[cual].texto = texto
        paso = .preguntando
        viendo = nil
        falla = nil
    }

    /// A corregir los folios, con lo que ya escribió.
    func volver() {
        guard case .porConfirmar = paso else { return }
        paso = .preguntando
        viendo = nil
    }

    /// «Se saltan 18 folios.», siempre junto al botón.
    var resumen: String? {
        guard let viendo else { return nil }
        let cuantos = viendo.reduce(0) { $0 + $1.hasta - $1.desde + 1 }
        switch cuantos {
        case 0: return "No se salta ningún folio."
        case 1: return "Se salta 1 folio."
        default: return "Se saltan \(Numero.conMiles(String(cuantos))) folios."
        }
    }

    /// Primero dice qué se salta. Con eso a la vista, sigue.
    func seguir() async {
        guard sePuede else { return }
        if paso == .porMirar { return await mirar() }
        let confirmar = paso != .preguntando
        paso = .trabajando
        falla = nil
        let dichos = campos.compactMap { campo in
            campo.folio.map { FolioDicho(rut: campo.conocido.rut, tipo: campo.conocido.tipo, folio: $0) }
        }
        do {
            let respuesta = try await prueba.puente.reanudar(
                empresa: empresa, folios: dichos, confirmar: confirmar)
            if !respuesta.reanudado {
                viendo = respuesta.seSaltan
                yaSeVio = false
                paso = .porConfirmar(respuesta.seSaltan)
                return
            }
        } catch {
            falla = (error as? ErrorPuente ?? .interno).message
            paso = .preguntando
            viendo = nil
            // Aunque haya fallado: puede que ya hubiera quedado.
            await prueba.trasReanudar()
            return
        }
        await mirar()
    }

    /// Si todo está bien, esta hoja se va. Si no, nunca queda trabajando.
    private func mirar() async {
        paso = .trabajando
        falla = nil
        if await prueba.trasReanudar() {
            paso = .preguntando
            viendo = nil
        } else {
            paso = .porMirar
            falla = "Ya quedó dicho desde dónde seguir, pero no se pudo leer cómo quedó. Vuelve a intentarlo."
        }
    }
}

extension Reanudacion.Salto {
    var texto: String {
        let desde = Numero.conMiles(String(desde))
        guard self.desde != hasta else { return "\(tipo.nombre): el \(desde)" }
        return "\(tipo.nombre): del \(desde) al \(Numero.conMiles(String(hasta)))"
    }
}
