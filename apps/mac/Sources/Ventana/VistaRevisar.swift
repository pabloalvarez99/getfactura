import Comun
import Observation
import SwiftUI

/// La app se cerró sin saber si un documento quedó.
@MainActor
@Observable
final class EstadoRevisar {
    /// `nil` si lo anotado está dañado: no hay qué repetir.
    let emision: Emision?
    /// «Es una factura de prueba, con fecha 25-12-2026 y total $178.500.»
    let cual: String
    private(set) var falla: String?
    private let prueba: EstadoPrueba

    init(pedido: PedidoConClave<DocumentoHecho>?, total: String? = nil, prueba: EstadoPrueba, empresa: String) {
        self.prueba = prueba
        var cual = "Es una \(pedido?.tipo?.nombre.lowercased() ?? "") de prueba"
        if let fecha = pedido?.fecha { cual += ", con fecha \(Fecha.mostrar(fecha))" }
        if let total { cual += " y total \(Numero.dinero(total, moneda: "CLP"))" }
        self.cual = cual + "."
        emision = pedido.map { Emision(prueba: prueba, empresa: empresa, pendiente: $0) }
    }

    /// La persona ya miró sus documentos. Lo dañado se aparta y se puede seguir.
    func yaLoMire() {
        guard emision == nil else { return }
        if !prueba.apartarLoDanado() {
            falla = "No se pudo mover la anotación dañada. Revisa la carpeta de getfactura."
        }
    }
}

struct VistaRevisar: View {
    static let yaLoMire = "Ya lo miré"
    static let falla = "Falla, revisar"

    let estado: EstadoRevisar
    let letra: Letra
    let alCerrar: () -> Void

    var body: some View {
        MarcoDeHoja(titulo: "Quedó un documento sin revisar", letra: letra) {
            if estado.emision != nil {
                Text(estado.cual)
                Text("Revísala antes de hacer otro documento.")
            } else {
                Text("No sabemos si quedó hecho: lo que getfactura anotó antes de cerrarse está dañado.")
                Text(
                    "Elige «Ahora no», mira si está en «\(VistaDocumentos.titulo)» y vuelve aquí. "
                        + "La anotación no se borra: queda en la misma carpeta, con otro nombre.")
            }
        } pie: {
            if let emision = estado.emision {
                PieDeEmision(
                    emision: emision, accion: PieDeEmision.revisar, sePuede: false, letra: letra,
                    alCerrar: alCerrar, alHacer: {})
            } else {
                VStack(alignment: .leading, spacing: letra.margen * 0.6) {
                    if let falla = estado.falla {
                        LineaAviso(texto: falla, tono: .atencion, letra: letra)
                            .background(Marca(nombre: Self.falla))
                    }
                    HStack {
                        Spacer(minLength: 0)
                        Button(action: alCerrar) { Rotulo("Ahora no", letra) }
                            .keyboardShortcut(.cancelAction)
                        // Sin Enter: es una decisión, no un paso.
                        Button {
                            estado.yaLoMire()
                        } label: {
                            Rotulo(Self.yaLoMire, letra)
                        }
                        .background(Marca(nombre: Self.yaLoMire))
                    }
                    .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
                }
            }
        }
    }
}
