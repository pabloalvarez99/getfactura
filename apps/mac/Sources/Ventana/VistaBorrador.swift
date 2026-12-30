import Accessibility
import Comun
import SwiftUI

struct VistaBorrador: View {
    let estado: EstadoBorrador
    let letra: Letra
    let alAgregarDatos: () -> Void
    let alRecuperar: () -> Void
    /// Avisa cuánto mide, sin la banda, para que la ventana tenga ese tamaño.
    let alMedir: (CGSize) -> Void

    @FocusState private var foco: EstadoBorrador.Campo?
    @State private var altoContenido: CGFloat = 0
    @State private var altoPie: CGFloat = 0
    /// El que le da la ventana.
    @State private var altoDado: CGFloat = 0
    @State private var diceQueHayMas = false

    init(
        estado: EstadoBorrador, letra: Letra,
        alAgregarDatos: @escaping () -> Void, alRecuperar: @escaping () -> Void,
        alMedir: @escaping (CGSize) -> Void
    ) {
        self.estado = estado
        self.letra = letra
        self.alAgregarDatos = alAgregarDatos
        self.alRecuperar = alRecuperar
        self.alMedir = alMedir
    }

    private var margen: CGFloat { letra.margen }
    private var ancho: CGFloat { 440 * min(letra.escala, 1.5) }
    private var medida: CGSize {
        let alto = (estado.noAbrio ? 0 : altoContenido) + altoPie
        return CGSize(width: ancho.rounded(.up), height: alto.rounded(.up))
    }

    static let hayMas = "Hay más"
    /// Contra el alto entero, y no el de lo que se desliza: ese cambia al mostrar el aviso.
    private var noCabe: Bool { altoDado > 0 && altoDado < medida.height - 1 }

    var body: some View {
        VStack(spacing: 0) {
            // Se desliza solo si la letra es tan grande que no cabe en la pantalla.
            ScrollView {
                VStack(alignment: .leading, spacing: margen * 0.8) {
                    if estado.seEscribe {
                        campos.task { foco = .descripcion }
                        total
                    } else if !estado.noAbrio {
                        // Mientras abre guarda el lugar: la ventana no salta.
                        campos.hidden().disabled(true)
                        total.hidden()
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(estado.noAbrio ? 0 : margen)
                .onGeometryChange(
                    for: CGFloat.self, of: { $0.size.height }, action: { altoContenido = $0 })
            }
            .scrollBounceBehavior(.basedOnSize)
            if diceQueHayMas {
                Divider()
                Label("Desliza para ver todo", systemImage: "chevron.up.chevron.down")
                    .font(letra.fuente(.callout))
                    .foregroundStyle(.secondary)
                    .padding(.vertical, margen / 4)
                    .background(Marca(nombre: Self.hayMas))
                    // Con VoiceOver se recorre todo sin deslizar.
                    .accessibilityHidden(true)
            }
            // Fuera de lo que se desliza: el aviso y el botón siempre están a la vista.
            VStack(alignment: .leading, spacing: margen * 0.6) {
                VistaAviso(estado: estado, letra: letra)
                if let texto = estado.loQueSigue {
                    Text(texto)
                        .font(letra.fuente(.body))
                        .foregroundStyle(.secondary)
                }
                HStack {
                    Spacer(minLength: 0)
                    botones
                }
                .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
                .font(letra.fuente(.body))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding([.horizontal, .bottom], margen)
            .padding(.top, estado.noAbrio ? margen : 0)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { altoPie = $0 })
        }
        .frame(width: ancho)
        .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { altoDado = $0 })
        .task(id: noCabe) {
            // La ventana crece un poco después que lo de adentro: que no parpadee.
            if noCabe { try? await Task.sleep(for: .milliseconds(300)) }
            if !Task.isCancelled { diceQueHayMas = noCabe }
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .onChange(of: medida, initial: true) { _, nueva in alMedir(nueva) }
        .onChange(of: estado.campoMalo) { _, campo in
            if let campo { foco = campo }
        }
        .onChange(of: foco) { antes, _ in
            if antes == .precio { estado.salirDelPrecio() }
        }
        .onChange(of: estado.quiereOtro) { _, quiere in
            if quiere, let texto = estado.loQueSigue {
                AccessibilityNotification.Announcement(texto).post()
            }
        }
    }

    @ViewBuilder private var botones: some View {
        switch estado.aviso {
        case .noAbrio:
            // Es cuando más falta hace.
            Button(action: alRecuperar) { Rotulo("Recuperar un respaldo…", letra) }
            Button {
                Task { await estado.iniciar() }
            } label: {
                Rotulo("Reintentar", letra)
            }
            .keyboardShortcut(.defaultAction)
        case .otraVentana(let actual):
            // Ninguno es el de Enter: hay que elegir a propósito.
            if actual != nil {
                Button {
                    estado.usarLoDeLaOtra()
                } label: {
                    Rotulo("Usar lo de la otra", letra)
                }
            }
            Button {
                Task { await estado.guardarLoMio() }
            } label: {
                Rotulo("Guardar lo mío", letra)
            }
        default:
            if estado.aviso == .guardado {
                Button(action: alAgregarDatos) { Rotulo("Agregar mis datos", letra) }
            }
            // Desde «Qué vendiste», Enter pasa al precio: ahí todavía no es el botón de Enter.
            Button {
                Task { await estado.guardar() }
            } label: {
                Rotulo("Guardar borrador", letra)
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(
                foco == .descripcion || estado.eligiendoIva ? nil : KeyboardShortcut.defaultAction)
            // Guardado y sin cambios no hay nada que hacer aquí. Vuelve con la primera tecla.
            .disabled(!estado.seEscribe || estado.aviso == .guardando || estado.aviso == .guardado)
        }
    }

    private var campos: some View {
        VStack(alignment: .leading, spacing: margen * 0.8) {
            campo(
                "Qué vendiste", ejemplo: "Asesoría", .descripcion,
                texto: Binding(
                    get: { estado.descripcion }, set: { estado.escribir(descripcion: $0) })
            )
            .onSubmit { foco = .precio }

            campo(
                estado.exento ? "Precio" : "Precio sin IVA", ejemplo: "150.000", error: estado.precioDudoso, .precio,
                texto: Binding(get: { estado.precio }, set: { estado.escribir(precio: $0) })
            )
            .onSubmit { Task { await estado.enter() } }

            SinIvaExento(marcado: estado.exento, letra: letra) { estado.marcar(exento: $0) }

            // Con un exento queda su hueco: al marcarlo, nada se corre.
            if estado.iva.ocupaLugar(con: estado.precio) {
                IvaDelPrecio(
                    iva: estado.iva, precio: estado.precio, sePuede: estado.sePuedeQuitarIva,
                    cadaUno: estado.cadaUno, letra: letra, alQuitar: { estado.quitarIva() },
                    alElegir: { estado.elegir(neto: $0) }, alDeshacer: { estado.deshacerIva() },
                    alCancelar: { estado.noQuitarIva() })
            }
        }
    }

    private func campo(
        _ nombre: String,
        ejemplo: String,
        error: String? = nil,
        _ cual: EstadoBorrador.Campo,
        texto: Binding<String>
    ) -> some View {
        CampoTexto(
            nombre: nombre, ejemplo: ejemplo, error: error, letra: letra, foco: $foco, cual: cual,
            texto: texto)
    }

    private var total: some View {
        VStack(alignment: .leading, spacing: margen / 5) {
            Text(estado.totales?.titulo ?? "Total con IVA").font(letra.fuente(.headline, .semibold))
            if let totales = estado.totales {
                Text(Numero.dinero(totales.total, moneda: totales.moneda))
                    .font(letra.fuente(.largeTitle, .bold))
                ForEach(totales.detalle, id: \.self) { linea in
                    Text(linea).font(letra.fuente(.body)).foregroundStyle(.secondary)
                }
            } else {
                Text("—").font(letra.fuente(.largeTitle, .bold)).accessibilityLabel("Sin calcular")
                // El lugar de las dos líneas de siempre: al llegar el total, nada se corre.
                let porQue = estado.total.porQueNo
                ZStack(alignment: .topLeading) {
                    VStack(alignment: .leading, spacing: margen / 5) {
                        ForEach(["Neto: —", "IVA: —"], id: \.self) { Text($0) }
                    }
                    .opacity(porQue == nil ? 1 : 0)
                    .accessibilityHidden(true)
                    if let porQue { Text(porQue).fixedSize(horizontal: false, vertical: true) }
                }
                .font(letra.fuente(.body))
                .foregroundStyle(.secondary)
            }
        }
        .monospacedDigit()
        .accessibilityElement(children: .combine)
    }
}

/// El único aviso de estado de la ventana.
private struct VistaAviso: View {
    let estado: EstadoBorrador
    let letra: Letra

    var body: some View {
        // El color acompaña: el dibujo y el texto ya lo dicen todo.
        Label { Text(texto) } icon: { Image(systemName: dibujo).foregroundStyle(color) }
            .font(letra.fuente(.body))
            .fixedSize(horizontal: false, vertical: true)
            .onChange(of: estado.aviso) { _, aviso in
                // Escribir no interrumpe a quien escucha la pantalla.
                if aviso != .sinGuardar, aviso != .nuevo {
                    AccessibilityNotification.Announcement(texto).post()
                }
            }
    }

    private var texto: String {
        switch estado.aviso {
        case .abriendo: "Abriendo…"
        case .noAbrio(let motivo): "No se pudo abrir. \(motivo)"
        case .nuevo: "Escribe qué vendiste y su precio. Enter guarda."
        case .sinGuardar: "Cambios sin guardar."
        case .guardando: "Guardando…"
        case .guardado: "Guardado en este Mac."
        case .noGuardado, .noSeSabe: estado.aviso.falla ?? ""
        case .otraVentana(let actual): loDeLaOtra(actual)
        }
    }

    private func loDeLaOtra(_ actual: BorradorInicial?) -> String {
        guard let actual else {
            return "No quedó guardado. El borrador anterior ya pasó a una empresa. "
                + "Lo que escribiste sigue aquí: guárdalo como uno nuevo."
        }
        let item = actual.contenido.items.first
        let precio = item.map { Numero.dinero($0.precioUnitario, moneda: actual.totales.moneda) }
        return "No quedó guardado: otra ventana cambió este borrador. "
            + "Ahí dice «\(item?.descripcion ?? "")», \(precio ?? "sin precio"). "
            + "Lo que escribiste sigue aquí. Elige con cuál te quedas."
    }

    private var dibujo: String {
        switch estado.aviso {
        case .abriendo, .guardando: "hourglass"
        case .nuevo, .sinGuardar: "pencil"
        case .guardado: "checkmark.circle.fill"
        case .noAbrio, .noGuardado, .noSeSabe, .otraVentana: "exclamationmark.triangle.fill"
        }
    }

    private var color: Color {
        switch estado.aviso {
        case .abriendo, .guardando, .nuevo, .sinGuardar: .secondary
        case .guardado: .green
        case .noAbrio, .noGuardado, .noSeSabe, .otraVentana: .red
        }
    }
}
