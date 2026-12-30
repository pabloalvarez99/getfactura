import Accessibility
import Comun
import SwiftUI

/// Bajo el precio, chico: quien no lo usa no pasa por aquí. Con el teclado, ⌘J.
struct SinIvaExento: View {
    static let nombre = "Sin IVA (exento)"

    let marcado: Bool
    /// «Ítem 2», si hay más de uno.
    var item: String?
    let letra: Letra
    let alMarcar: (Bool) -> Void

    var body: some View {
        Toggle(isOn: Binding(get: { marcado }, set: { alMarcar($0) })) { Rotulo(Self.nombre, letra) }
            .toggleStyle(.checkbox)
            .font(letra.fuente(.callout))
            .accessibilityLabel([Self.nombre, item].compactMap { $0 }.joined(separator: ", "))
            .background(Marca(nombre: Self.nombre))
    }
}

/// Bajo el precio. Con el teclado: ⌘E pregunta y deshace, ⌘1 y ⌘2 eligen, y Esc cancela.
struct IvaDelPrecio: View {
    static let pregunta = PrecioConIva.pregunta

    let iva: PrecioConIva
    let precio: String
    let sePuede: Bool
    let cadaUno: Bool
    /// «Ítem 2», si hay más de uno.
    var item: String?
    /// Si Esc es de este «Cancelar», y no de otro.
    var conEsc = true
    let letra: Letra
    let alQuitar: () -> Void
    let alElegir: (Opcion) -> Void
    let alDeshacer: () -> Void
    let alCancelar: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen / 4) {
            if let texto {
                Text(texto).fixedSize(horizontal: false, vertical: true)
            }
            switch iva.paso(para: precio) {
            case .puesto:
                Button(action: alDeshacer) { Rotulo("Deshacer", letra) }
            case .elegir(let opciones):
                // Con la letra grande no caben al lado.
                ViewThatFits(in: .horizontal) {
                    HStack { elegir(opciones) }
                    VStack(alignment: .leading) { elegir(opciones) }
                }
            default:
                // Guarda su lugar: al escribir el precio, lo de abajo no se corre.
                Button(action: alQuitar) { Rotulo(Self.pregunta, letra) }
                    .buttonStyle(.link)
                    .accessibilityLabel([Self.pregunta, item].compactMap { $0 }.joined(separator: ", "))
                    .background(Marca(nombre: Self.pregunta))
                    .disabled(!sePuede)
                    .opacity(sePuede ? 1 : 0)
                    .accessibilityHidden(!sePuede)
            }
        }
        .font(letra.fuente(.callout))
        .onChange(of: texto) { _, nuevo in
            if let nuevo { AccessibilityNotification.Announcement(nuevo).post() }
        }
    }

    private var texto: String? { iva.texto(para: precio, cadaUno: cadaUno) }

    @ViewBuilder private func elegir(_ opciones: [Opcion]) -> some View {
        ForEach(Array(opciones.enumerated()), id: \.element.precio) { lugar, opcion in
            let total = Numero.dinero(opcion.total, moneda: "CLP")
            Button {
                alElegir(opcion)
            } label: {
                Rotulo("\(total)  ⌘\(lugar + 1)", letra)
            }
            .keyboardShortcut(KeyEquivalent(Character("\(lugar + 1)")), modifiers: .command)
            .accessibilityLabel("Dejarlo en \(total) con IVA")
        }
        Button(action: alCancelar) { Rotulo("Cancelar", letra) }
            .keyboardShortcut(conEsc ? KeyboardShortcut.cancelAction : nil)
    }
}
