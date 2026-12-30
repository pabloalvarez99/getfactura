import AppKit
import Comun
import SwiftUI

/// Elegir uno, sin ninguno puesto de antes. Con el teclado, ⌘1, ⌘2…
struct ParaElegir: View {
    let opciones: [String]
    let elegida: Int?
    let letra: Letra
    let alElegir: (Int) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen / 4) {
            ForEach(Array(opciones.enumerated()), id: \.offset) { lugar, nombre in
                Button {
                    alElegir(lugar)
                } label: {
                    HStack(alignment: .firstTextBaseline) {
                        Image(systemName: elegida == lugar ? "largecircle.fill.circle" : "circle")
                            .foregroundStyle(elegida == lugar ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                        Text(nombre).multilineTextAlignment(.leading)
                        Spacer(minLength: 0)
                        Text("⌘\(lugar + 1)").foregroundStyle(.secondary)
                    }
                    .padding(letra.margen / 4)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .keyboardShortcut(KeyEquivalent(Character("\(lugar + 1)")), modifiers: .command)
                .background(Marca(nombre: Self.marca(lugar)))
                .accessibilityLabel(nombre)
                .accessibilityAddTraits(elegida == lugar ? .isSelected : [])
            }
        }
        .font(letra.fuente(.body))
    }

    static func marca(_ lugar: Int) -> String { "opción \(lugar + 1)" }
}

/// El final de las hojas que hacen un documento: qué pasó, y los botones. El principal queda quieto
/// mientras trabaja.
struct PieDeEmision: View {
    let emision: Emision
    /// «Hacer la factura».
    let accion: String
    let sePuede: Bool
    /// Enter pasa al campo que sigue: todavía no es el botón de Enter.
    var enterPasa = false
    let letra: Letra
    let alCerrar: () -> Void
    let alHacer: () -> Void

    static let revisar = "Revisar"
    static let hacer = "Hacer el documento"
    static let titulo = "Título, hoja"
    static let total = "Total, hoja"
    static let cambio = "El borrador decía, hoja"
    static let yaSalio = "Ya salió otro, hoja"
    static let cliente = "Cliente, hoja"
    static let noSeHizo = "No se hizo, hoja"
    static let cancelar = "Cancelar, hoja"

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.6) {
            switch emision.paso {
            case .noSeHizo(let motivo):
                LineaAviso(texto: "No se hizo. \(motivo)", tono: .atencion, letra: letra)
                    .background(Marca(nombre: Self.noSeHizo))
            case .noSeSabe(let motivo):
                LineaAviso(
                    texto: "No sabemos si quedó. \(motivo) Con «Revisar», si no quedó, se hace ahora. No salen dos.", tono: .atencion,
                    letra: letra)
            case .haciendo: AvisoDelLlavero(espera: emision.espera, letra: letra)
            case .lista: EmptyView()
            }
            HStack {
                Spacer(minLength: 0)
                Button(action: alCerrar) { Rotulo("Cancelar", letra) }
                    .keyboardShortcut(.cancelAction)
                    .background(Marca(nombre: Self.cancelar))
                    .disabled(emision.haciendo)
                Button {
                    guard !esRepeticion(NSApp.currentEvent) else { return }
                    if emision.sinSaber { Task { await emision.revisar() } } else { alHacer() }
                } label: {
                    Rotulo(texto, letra)
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(enterPasa ? nil : KeyboardShortcut.defaultAction)
                .background(Marca(nombre: Self.hacer))
                .disabled(emision.haciendo || !(emision.sinSaber || sePuede))
            }
            .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
        }
        .font(letra.fuente(.body))
    }

    private var texto: String {
        if emision.haciendo { return "Haciendo…" }
        return emision.sinSaber ? Self.revisar : accion
    }
}

/// El marco de las hojas de la prueba: banda, lo que se desliza, y el pie siempre a la vista.
struct MarcoDeHoja<Contenido: View, Pie: View>: View {
    let titulo: String
    let letra: Letra
    @ViewBuilder let contenido: Contenido
    @ViewBuilder let pie: Pie

    @State private var alto: CGFloat = 0
    @State private var altoDeBanda: CGFloat = 0
    @State private var altoDelTitulo: CGFloat = 0
    @State private var altoDelPie: CGFloat = 0
    /// La mitad de la pantalla, o menos si lo fijo es alto: los botones nunca quedan fuera.
    private var altoMayor: CGFloat {
        let pantalla = NSScreen.main?.visibleFrame.height ?? 800
        // Los márgenes: arriba y abajo, y los dos espacios entre título, lo que se desliza y el pie.
        let fijo = altoDeBanda + altoDelTitulo + altoDelPie + letra.margen * 3.6
        return max(120, min(pantalla * 0.5, pantalla * 0.9 - fijo))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Banda("", letra)
                .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { altoDeBanda = $0 })
            VStack(alignment: .leading, spacing: letra.margen * 0.8) {
                // Con la letra grande baja a otra línea: nunca se corta.
                Text(titulo).font(letra.fuente(.title2, .semibold))
                    .fixedSize(horizontal: false, vertical: true)
                    .background(Marca(nombre: PieDeEmision.titulo))
                    .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { altoDelTitulo = $0 })
                ScrollView {
                    VStack(alignment: .leading, spacing: letra.margen * 0.8) { contenido }
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(4)
                        .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { alto = $0 })
                }
                .scrollBounceBehavior(.basedOnSize)
                .frame(height: min(alto, altoMayor))
                pie.fixedSize(horizontal: false, vertical: true)
                    .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { altoDelPie = $0 })
            }
            .padding(letra.margen)
        }
        .font(letra.fuente(.body))
        .frame(width: 460 * min(letra.escala, 1.5))
        .interactiveDismissDisabled()
    }
}

/// La vista final: qué se hace, para quién y por cuánto.
struct VistaHacer: View {
    let estado: EstadoHacer
    let letra: Letra
    let alCerrar: () -> Void

    var body: some View {
        MarcoDeHoja(titulo: "¿Qué documento de prueba quieres hacer?", letra: letra) {
            if let anterior = estado.anterior {
                LineaAviso(
                    texto: "De este borrador ya salió la \(anterior.titulo). Si sigues, sale otro documento.",
                    tono: .atencion, letra: letra
                )
                .background(Marca(nombre: PieDeEmision.yaSalio))
            }
            if let motivo = estado.noSeReviso {
                LineaAviso(
                    texto: "No se pudo revisar si de este borrador ya salió un documento. \(motivo)",
                    tono: .atencion, letra: letra)
            }
            ParaElegir(
                opciones: estado.opciones.map(\.nombre), elegida: estado.elegida, letra: letra,
                alElegir: { estado.elegir($0) }
            )
            .disabled(!estado.emision.seElige)
            VStack(alignment: .leading, spacing: letra.margen / 5) {
                Text("Cliente: \(cliente)").background(Marca(nombre: PieDeEmision.cliente))
                Text("Fecha: \(Fecha.mostrar(estado.fecha)), la de hoy")
            }
            Text("Después no se puede editar: se corrige o se anula con una nota.")
                .foregroundStyle(.secondary)
        } pie: {
            VStack(alignment: .leading, spacing: letra.margen * 0.6) {
                // Junto al botón: lo que decide no se puede deslizar fuera de la vista.
                // Antes de elegir no hay total que mostrar.
                if let total {
                    Text("Total: \(total)").font(letra.fuente(.headline, .semibold)).monospacedDigit()
                        .background(Marca(nombre: PieDeEmision.total))
                }
                if let cambio = estado.cambio {
                    LineaAviso(texto: cambio, tono: .atencion, letra: letra)
                        .background(Marca(nombre: PieDeEmision.cambio))
                }
                if let problema = estado.problema {
                    LineaAviso(texto: problema, tono: .atencion, letra: letra)
                }
                PieDeEmision(
                    emision: estado.emision, accion: accion, sePuede: estado.sePuede, letra: letra,
                    alCerrar: alCerrar, alHacer: { Task { await estado.hacer() } })
            }
        }
    }

    private var cliente: String {
        guard let suyo = estado.documento.cliente else { return "sin cliente" }
        return "\(suyo.nombre), RUT \(Rut.mostrar(suyo.identificador))"
    }

    private var total: String? {
        estado.total.map { Numero.dinero($0, moneda: estado.documento.borrador.totales.moneda) }
    }

    private var accion: String {
        estado.eleccion.map { "Hacer la \($0.tipo.nombre.lowercased())" } ?? "Hacer"
    }
}
