import Accessibility
import AppKit
import SwiftUI

/// Lo que se repite en las ventanas.

extension EnvironmentValues {
    /// Si es la ventana de «Probar documentos». Las hojas lo heredan.
    @Entry var enPrueba = false
}

/// Arriba de todo, siempre: nada aquí parece una factura. En la de prueba, antes va su franja.
struct Banda: View {
    let texto: String
    let letra: Letra
    @Environment(\.enPrueba) private var enPrueba

    /// Sin texto queda solo la franja de prueba.
    init(_ texto: String, _ letra: Letra) {
        self.texto = texto
        self.letra = letra
    }

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen / 5) {
            if enPrueba { Label(Self.deLaPrueba, systemImage: "testtube.2") }
            if !texto.isEmpty { Label(texto, systemImage: "pencil.and.outline") }
        }
        .font(letra.fuente(.headline, .semibold))
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, letra.margen)
        .padding(.vertical, letra.margen / 2)
        .background((enPrueba ? Color.purple : .orange).opacity(enPrueba ? 0.25 : 0.18))
        .fixedSize(horizontal: false, vertical: true)
        .background(Marca(nombre: Self.marca))
    }

    static let marca = "Banda de borrador"
    static let deLaPrueba = "PRUEBA. Nada de esto vale ni sale de este equipo."
}

/// Una hoja baja encima de la ventana y tapa su banda: lleva la misma.
struct ConBanda: ViewModifier {
    let texto: String
    let letra: Letra

    func body(content: Content) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Banda(texto, letra)
            content
        }
    }
}

/// El texto de un botón. El del sistema casi no crece con la letra: se le agrega el aire que le falta.
struct Rotulo: View {
    let texto: String
    let letra: Letra

    init(_ texto: String, _ letra: Letra) {
        self.texto = texto
        self.letra = letra
    }

    var body: some View {
        Text(texto)
            .padding(.horizontal, 8 * (letra.escala - 1))
            .padding(.vertical, 5 * (letra.escala - 1))
    }
}

/// Un campo con su nombre arriba. El error reemplaza a la ayuda y va junto al campo.
struct CampoTexto<Foco: Hashable>: View {
    let nombre: String
    var ejemplo = ""
    var ayuda = ""
    var error: String?
    let letra: Letra
    let foco: FocusState<Foco?>.Binding
    let cual: Foco
    @Binding var texto: String

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen / 5) {
            Text(nombre).font(letra.fuente(.headline, .semibold)).accessibilityHidden(true)
            TextField(nombre, text: $texto, prompt: Text(ejemplo.isEmpty ? "" : "Ej.: \(ejemplo)"))
                .labelsHidden()
                .textFieldStyle(.plain)
                .focusEffectDisabled()
                .font(letra.fuente(.body))
                .focused(foco, equals: cual)
                // Arriba: si por dentro mide de más, sobra vacío abajo y no se corre lo escrito.
                .frame(height: letra.altoDeCampo, alignment: .top)
                .modifier(
                    BordeDeCampo(escala: letra.escala, conFoco: foco.wrappedValue == cual) {
                        foco.wrappedValue = cual
                    }
                )
                .accessibilityHint(error ?? ayuda)
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(letra.fuente(.callout))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityHidden(true)
            } else if !ayuda.isEmpty {
                Text(ayuda)
                    .foregroundStyle(.secondary)
                    .font(letra.fuente(.callout))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityHidden(true)
            }
        }
    }
}

/// El campo de Mac, pero que crece con la letra: el borde redondeado del sistema tiene alto fijo.
struct BordeDeCampo: ViewModifier {
    static let marca = "campo"

    let escala: CGFloat
    let conFoco: Bool
    let alTocar: () -> Void

    @Environment(\.colorScheme) private var tono
    @Environment(\.colorSchemeContrast) private var contraste

    func body(content: Content) -> some View {
        let forma = RoundedRectangle(cornerRadius: 6 * escala)
        content
            .padding(.horizontal, 8 * escala)
            .padding(.vertical, 6 * escala)
            .background {
                // Tocar el relleno también lleva al campo.
                forma.fill(fondo).contentShape(forma).onTapGesture(perform: alTocar)
            }
            .background(Marca(nombre: Self.marca))
            .overlay {
                forma.strokeBorder(borde, lineWidth: 1).allowsHitTesting(false)
            }
            .overlay {
                // El foco se nota por el grosor, no solo por el color.
                if conFoco {
                    forma.stroke(Color.accentColor, lineWidth: 3).allowsHitTesting(false)
                }
            }
    }

    private var fondo: Color {
        tono == .dark ? .white.opacity(0.1) : Color(nsColor: .textBackgroundColor)
    }

    private var borde: Color {
        contraste == .increased ? .primary : .primary.opacity(0.25)
    }
}

/// Qué pasó con lo que hizo la persona. Se ve y se anuncia.
struct LineaAviso: View {
    enum Tono { case tranquilo, espera, bien, atencion }

    let texto: String
    let tono: Tono
    let letra: Letra
    /// Lo que cambia con cada tecla no interrumpe a quien escucha la pantalla.
    var callado = false

    var body: some View {
        Label { Text(texto) } icon: { Image(systemName: dibujo).foregroundStyle(color) }
            .font(letra.fuente(.body))
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: texto, initial: tono == .atencion) { _, texto in
                if !callado { AccessibilityNotification.Announcement(texto).post() }
            }
    }

    private var dibujo: String {
        switch tono {
        case .tranquilo: "pencil"
        case .espera: "hourglass"
        case .bien: "checkmark.circle.fill"
        case .atencion: "exclamationmark.triangle.fill"
        }
    }

    private var color: Color {
        switch tono {
        case .tranquilo, .espera: .secondary
        case .bien: .green
        case .atencion: .orange
        }
    }
}

/// Algo demora: se dice recién a medio segundo. Antes no hay nada, para que no parpadee.
struct AvisoDeDemora: View {
    static let plazo = Duration.milliseconds(500)

    /// `nil` si no se espera nada.
    let texto: String?
    let letra: Letra
    @State private var seNota = false

    var body: some View {
        // Una caja aunque esté vacía: sin vista, `task` no corre.
        VStack(alignment: .leading, spacing: 0) {
            if seNota, let texto {
                LineaAviso(texto: texto, tono: .espera, letra: letra)
                    .padding(letra.margen / 4)
                    .background(Color(nsColor: .windowBackgroundColor))
            }
        }
        .task(id: texto) {
            seNota = false
            guard let texto else { return }
            try? await Task.sleep(for: Self.plazo)
            guard !Task.isCancelled else { return }
            seNota = true
            AccessibilityNotification.Announcement(texto).post()
        }
    }
}

/// Con las flechas se recorren las filas sin salir del buscador. Enter las elige en `onSubmit`.
struct FlechasDelBuscador<Dato: Decodable & Identifiable & Sendable>: ViewModifier {
    let busqueda: EstadoBusqueda<Dato>
    var aLaVista = Int.max
    /// Para quien escucha la pantalla: el foco no se mueve.
    let nombre: (Dato) -> String

    func body(content: Content) -> some View {
        content
            .onKeyPress(.downArrow) {
                busqueda.mover(1, aLaVista: aLaVista)
                return .handled
            }
            .onKeyPress(.upArrow) {
                guard busqueda.marcado != nil else { return .ignored }
                busqueda.mover(-1, aLaVista: aLaVista)
                return .handled
            }
            .onChange(of: busqueda.marcado) {
                if busqueda.marcado != nil, let dato = busqueda.elDeEnter {
                    AccessibilityNotification.Announcement(nombre(dato)).post()
                }
            }
    }
}

/// La fila donde está el teclado, con el mismo borde que un campo con foco.
struct FilaMarcada: ViewModifier {
    let marcada: Bool

    func body(content: Content) -> some View {
        content
            .overlay {
                if marcada {
                    RoundedRectangle(cornerRadius: 6)
                        .stroke(Color.accentColor, lineWidth: 3)
                        .allowsHitTesting(false)
                }
            }
            .accessibilityAddTraits(marcada ? .isSelected : [])
    }
}

/// Dónde quedó un botón, para que el recorrido de `armar.sh` haga clic en él. No se ve ni recibe clics.
struct Marca: NSViewRepresentable {
    final class Punto: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }

    let nombre: String

    func makeNSView(context: Context) -> Punto {
        let punto = Punto()
        punto.identifier = NSUserInterfaceItemIdentifier(nombre)
        return punto
    }

    func updateNSView(_ punto: Punto, context: Context) {}
}
