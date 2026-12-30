import Accessibility
import Comun
import SwiftUI

/// Qué vendiste → Siguiente → precio → Guardar. Lo que se escribe se desliza; la franja, el total y el
/// botón no se mueven de su lugar, tampoco con el teclado abierto.
struct PrimerBorrador: View {
    let sesion: Sesion

    @FocusState private var foco: EstadoBorrador.Campo?
    @Environment(\.dynamicTypeSize) private var letra

    private var estado: EstadoBorrador { sesion.estado }
    private static let iva = "iva"
    private static let arriba = "arriba"

    /// En el iPhone más chico, con teclado y la letra más grande, quedan unos 180 puntos para el campo y
    /// necesita 136. Lo fijo va en lo mínimo, y lo largo se dice en lo que se desliza.
    private var apretado: Bool { letra.isAccessibilitySize && foco != nil }

    /// La letra crece hasta la más grande en lo que se desliza. En lo fijo, hasta donde caben los campos:
    /// con el teclado abierto queda la mitad de la pantalla.
    private var tope: PartialRangeThrough<DynamicTypeSize> {
        ...(foco == nil ? DynamicTypeSize.accessibility3 : DynamicTypeSize.accessibility1)
    }

    var body: some View {
        VStack(spacing: 0) {
            franja.dynamicTypeSize(tope)
            ScrollViewReader { lector in
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        if let mensaje { cartel(mensaje).id(Self.arriba) }
                        if estado.seEscribe, sesion.lista {
                            campos.onAppear { if estado.aviso == .nuevo { foco = .descripcion } }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
                }
                .scrollBounceBehavior(.basedOnSize)
                .scrollDismissesKeyboard(.interactively)
                .onChange(of: foco) { antes, ahora in
                    if antes == .precio { estado.salirDelPrecio() }
                    if let ahora { withAnimation { lector.scrollTo(ahora, anchor: .top) } }
                }
                .onChange(of: mensaje?.texto) { _, nuevo in
                    if nuevo != nil { withAnimation { lector.scrollTo(Self.arriba, anchor: .top) } }
                }
                .onChange(of: estado.eligiendoIva) { _, elige in
                    if elige { withAnimation { lector.scrollTo(Self.iva, anchor: .bottom) } }
                }
            }
            pie.dynamicTypeSize(tope)
        }
        .background(Color(uiColor: .systemBackground))
        .task { await sesion.partir() }
        .onChange(of: [estado.descripcion, estado.precio, estado.sinGuardar ? "falta" : ""]) {
            sesion.anotar()
        }
        // Llegan antes de que el sistema detenga la app: ahí se pide el rato de más.
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didEnterBackgroundNotification)) { _ in
            let rato = RatoDeMas()
            Task {
                await sesion.salir()
                rato.devolver()
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.willEnterForegroundNotification)) { _ in
            Task { await sesion.volver() }
        }
        .onChange(of: mensaje?.texto ?? estado.aviso.falla ?? noticia?.texto) { _, nuevo in
            // Escribir no interrumpe a quien escucha la pantalla.
            if let nuevo, estado.aviso != .sinGuardar || mensaje != nil {
                AccessibilityNotification.Announcement(nuevo).post()
            }
        }
    }

    private func guardar() {
        Task {
            if await sesion.guardar() {
                foco = nil
            } else if let malo = estado.campoMalo {
                foco = malo
            } else if estado.aviso != .sinGuardar {
                // Lo que pasó se lee mejor sin el teclado.
                foco = nil
            }
        }
    }

    // MARK: lo fijo

    private var franja: some View {
        Label(Documento.aviso, systemImage: "pencil.and.outline")
            .font(.headline)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal)
            .padding(.vertical, 8)
            .background(Color.orange.opacity(0.18), ignoresSafeAreaEdges: .top)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Documento.aviso)
            .accessibilityIdentifier("franja")
    }

    private var pie: some View {
        VStack(alignment: .leading, spacing: 8) {
            if estado.seEscribe, foco != .descripcion || !estado.precio.isEmpty { total }
            if let noticia { linea(noticia).accessibilityIdentifier("noticia") }
            botones
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(.bar)
    }

    @ViewBuilder private var botones: some View {
        if estado.noVolvio != nil {
            principal("Reintentar") { Task { await sesion.volver() } }
        } else {
            botonesDelBorrador
        }
    }

    @ViewBuilder private var botonesDelBorrador: some View {
        switch estado.aviso {
        case .abriendo, .guardado: EmptyView()
        case .noAbrio: principal("Reintentar") { Task { await sesion.partir() } }
        case .otraVentana(let actual):
            if actual != nil { secundario("Usar lo guardado") { estado.usarLoDeLaOtra() } }
            principal("Guardar lo mío") { Task { await estado.guardarLoMio() } }
        default:
            if foco == .descripcion {
                principal("Siguiente") { foco = .precio }
            } else {
                principal("Guardar", accion: guardar)
                    .disabled(estado.aviso == .guardando || estado.eligiendoIva)
            }
        }
    }

    private func principal(_ texto: String, accion: @escaping () -> Void) -> some View {
        Button(action: accion) {
            Text(texto).font(.headline).frame(maxWidth: .infinity, minHeight: 36)
        }
        .buttonStyle(.borderedProminent)
        .accessibilityIdentifier("principal")
    }

    private func secundario(_ texto: String, accion: @escaping () -> Void) -> some View {
        Button(action: accion) {
            // Todo el alto se puede tocar.
            Text(texto).multilineTextAlignment(.leading).frame(minHeight: 44).contentShape(Rectangle())
        }
    }

    private var total: some View {
        VStack(alignment: .leading, spacing: 2) {
            ViewThatFits(in: .horizontal) {
                enUnaLinea("Total con IVA")
                if apretado { enUnaLinea("Total") }
                VStack(alignment: .leading) {
                    Text("Total con IVA").font(.headline)
                    monto
                }
            }
            if !apretado {
                if let falta = estado.total.porQueNo {
                    detalle(falta)
                } else if let totales = estado.totales {
                    detalle(totales.detalle.joined(separator: " · "))
                }
            }
        }
        .monospacedDigit()
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("total")
    }

    private func enUnaLinea(_ nombre: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(nombre).font(.headline)
            Spacer()
            monto
        }
    }

    @ViewBuilder private var monto: some View {
        if let totales = estado.totales {
            Text(Numero.dinero(totales.total, moneda: totales.moneda))
                .font(.title2.bold())
                .lineLimit(1)
                .minimumScaleFactor(0.6)
        } else {
            Text("—").font(.title2.bold()).accessibilityLabel("Sin calcular")
        }
    }

    private func detalle(_ texto: String) -> some View {
        Text(texto)
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    // MARK: lo que se desliza

    private func cartel(_ mensaje: Noticia) -> some View {
        linea(mensaje).accessibilityIdentifier("mensaje")
    }

    private func linea(_ noticia: Noticia) -> some View {
        Label {
            Text(noticia.texto)
        } icon: {
            Image(systemName: noticia.dibujo).foregroundStyle(noticia.color)
        }
        .font(.subheadline)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(noticia.texto)
    }

    private var campos: some View {
        VStack(alignment: .leading, spacing: 16) {
            campo(
                "Qué vendiste", ejemplo: "Asesoría", .descripcion,
                Binding(get: { estado.descripcion }, set: { estado.escribir(descripcion: $0) })
            )
            .submitLabel(.next)
            .onSubmit { foco = .precio }

            campo(
                "Precio sin IVA", ejemplo: "150.000", .precio,
                Binding(
                    // Los puntos se ven al salir del campo. Abajo, el neto y el total siempre los llevan.
                    get: { foco == .precio ? Numero.paraEscribir(estado.precio) : estado.precio },
                    set: { estado.escribir(precio: Numero.alEscribir($0)) })
            )
            // Pesos, sin decimales: solo cifras, y grandes.
            .keyboardType(.numberPad)

            if apretado, let falta = estado.total.porQueNo { detalle(falta) }
            if estado.iva.ocupaLugar(con: estado.precio) { ivaDelPrecio.id(Self.iva) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func campo(
        _ nombre: String, ejemplo: String, _ cual: EstadoBorrador.Campo, _ texto: Binding<String>
    ) -> some View {
        let problema = self.problema(de: cual)
        return VStack(alignment: .leading, spacing: 4) {
            Text(nombre).font(.headline).accessibilityHidden(true)
            TextField("Ej.: \(ejemplo)", text: texto)
                .font(.title3)
                .focused($foco, equals: cual)
                .padding(.horizontal, 12)
                .frame(minHeight: 48)
                .background(Color(uiColor: .secondarySystemBackground), in: .rect(cornerRadius: 10))
                .overlay {
                    RoundedRectangle(cornerRadius: 10)
                        .stroke(problema == nil ? Color(uiColor: .separator) : .red)
                }
                .accessibilityLabel(nombre)
                .accessibilityHint(problema ?? "")
            if let problema {
                Label(problema, systemImage: "exclamationmark.triangle.fill")
                    .font(.subheadline)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .id(cual)
    }

    private func problema(de campo: EstadoBorrador.Campo) -> String? {
        if estado.campoMalo == campo { return estado.aviso.falla }
        return campo == .precio ? estado.precioDudoso : nil
    }

    private var ivaDelPrecio: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let texto = estado.iva.texto(para: estado.precio, cadaUno: estado.cadaUno) {
                Text(texto).fixedSize(horizontal: false, vertical: true)
            }
            switch estado.iva.paso(para: estado.precio) {
            case .puesto:
                secundario("Deshacer") { estado.deshacerIva() }
            case .elegir(let opciones):
                ForEach(opciones, id: \.precio) { opcion in
                    secundario("Dejarlo en \(Numero.dinero(opcion.total, moneda: "CLP")) con IVA") {
                        estado.elegir(neto: opcion)
                    }
                }
                secundario("Cancelar") { estado.noQuitarIva() }
            default:
                // Guarda su lugar: al escribir el precio nada se corre.
                secundario(PrecioConIva.pregunta) { estado.quitarIva() }
                    .disabled(!estado.sePuedeQuitarIva)
                    .opacity(estado.sePuedeQuitarIva ? 1 : 0)
                    .accessibilityHidden(!estado.sePuedeQuitarIva)
            }
        }
    }

    // MARK: cómo va

    private struct Noticia {
        var texto: String
        var dibujo: String
        var color: Color
    }

    private static func mala(_ texto: String) -> Noticia {
        Noticia(texto: texto, dibujo: "exclamationmark.triangle.fill", color: .red)
    }

    /// Una línea, siempre a la vista junto al botón.
    private var noticia: Noticia? {
        switch estado.aviso {
        case .nuevo, .noAbrio: nil
        case .abriendo: Noticia(texto: "Abriendo…", dibujo: "hourglass", color: .secondary)
        case .guardando: Noticia(texto: "Guardando…", dibujo: "hourglass", color: .secondary)
        case .guardado:
            Noticia(texto: "Guardado en este iPhone.", dibujo: "checkmark.circle.fill", color: .green)
        case .sinGuardar: Noticia(texto: "Sin guardar.", dibujo: "pencil", color: .secondary)
        case .noSeSabe: Self.mala("No se sabe si quedó guardado.")
        // Si es de un campo, se dice ahí mismo.
        case .noGuardado, .otraVentana: estado.campoMalo == nil ? Self.mala("No quedó guardado.") : nil
        }
    }

    /// Lo que necesita más de una línea. Va arriba de los campos: abajo taparía lo que se escribe.
    private var mensaje: Noticia? {
        if let motivo = estado.noVolvio {
            return Self.mala("No se pudieron abrir tus datos. \(motivo) Lo que escribiste sigue aquí.")
        }
        switch estado.aviso {
        case .noAbrio(let motivo): return Self.mala("No se pudo abrir. \(motivo)")
        case .otraVentana:
            return Self.mala("El borrador ya había cambiado. Elige con cuál te quedas.")
        case .noGuardado(let motivo) where estado.campoMalo == nil: return Self.mala(motivo)
        case .noSeSabe(let motivo): return Self.mala(motivo)
        default: break
        }
        if sesion.noSeLeyo {
            return Self.mala(
                "Había algo escrito sin guardar y no se pudo leer. No se borró, pero aquí no aparece.")
        }
        guard sesion.retomado, estado.aviso == .sinGuardar else { return nil }
        return Noticia(
            texto: "Esto habías escrito. Todavía no está guardado.", dibujo: "pencil", color: .secondary)
    }
}
