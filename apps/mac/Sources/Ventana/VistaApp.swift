import Accessibility
import Comun
import SwiftUI

/// Todo lo que va en la ventana.
struct VistaApp: View {
    @Bindable var app: EstadoApp
    let letra: Letra
    /// Solo en «Probar documentos».
    let prueba: EstadoPrueba?
    /// El primer borrador mide lo justo.
    let alMedir: (CGSize) -> Void
    /// Con empresa, la ventana es grande y se estira.
    let alEntrar: () -> Void

    /// Lo que pide el primer borrador, sin lo de arriba.
    @State private var medida = CGSize.zero
    @State private var altoArriba: CGFloat = 0

    init(
        app: EstadoApp, letra: Letra, prueba: EstadoPrueba? = nil,
        alMedir: @escaping (CGSize) -> Void, alEntrar: @escaping () -> Void
    ) {
        _app = Bindable(app)
        self.letra = letra
        self.prueba = prueba
        self.alMedir = alMedir
        self.alEntrar = alEntrar
    }

    private var medidaEntera: CGSize {
        // Sin medir todavía: la ventana no cambia.
        guard medida != .zero, altoArriba > 0 else { return .zero }
        return CGSize(width: medida.width, height: (medida.height + altoArriba).rounded(.up))
    }

    var body: some View {
        VStack(spacing: 0) {
            arriba
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { altoArriba = $0 })
            switch app.pantalla {
            case .primero:
                VistaBorrador(
                    estado: app.primero, letra: letra,
                    alAgregarDatos: { app.agregarDatos() },
                    alRecuperar: { app.pedirRecuperar() }, alMedir: { medida = $0 })
            case .lista:
                if let lista = app.lista, let empresa = app.empresa {
                    VistaLista(
                        lista: lista, letra: letra, empresa: empresa.nombre,
                        hayDescartados: app.hayDescartados,
                        hayMasEmpresas: app.hayMasEmpresas,
                        alAbrir: { app.ir(a: .borrador($0)) }, alCrear: { app.ir(a: .nuevo) },
                        alVerMisDatos: { app.misDatos() },
                        alVerDocumentos: prueba.map { prueba in { prueba.verDocumentos() } })
                }
            case .editor(let editor):
                VistaEditor(
                    estado: editor, letra: letra,
                    alVolver: { app.ir(a: .lista) }, alCrearCliente: { app.crearCliente() },
                    alVerCliente: { app.verCliente() }, alVerMisDatos: { app.misDatos() },
                    alDescartar: { app.porDescartar = editor },
                    alVerPrevia: { Task { await app.verPrevia() } },
                    alHacerDocumento: prueba.map { prueba in { Task { await prueba.pedirDocumento() } } }
                )
                // Otro borrador es otra vista: el foco parte de nuevo.
                .id(ObjectIdentifier(editor))
            }
        }
        .task(id: app.vuelta) { await app.vigilar() }
        .modifier(EligeSiCerrar(app: app, toca: app.ficha == nil && app.recuperacion == nil))
        .sheet(item: $app.ficha) { ficha in
            VistaFicha(app: app, estado: ficha, banda: banda, letra: letra) { app.cerrarFicha() }
        }
        .sheet(item: $app.previa) { documento in
            VistaPrevia(
                documento: documento, letra: letra,
                alImprimir: { Task { await app.imprimir() } }, alCerrar: { app.previa = nil })
        }
        .sheet(isPresented: Binding(get: { app.recuperacion != nil }, set: { _ in })) {
            VistaRecuperar(app: app, banda: banda, letra: letra)
        }
        .alert(
            "No se pudo abrir \(app.falla?.que ?? "")",
            isPresented: Binding(get: { app.falla != nil }, set: { if !$0 { app.falla = nil } }),
            presenting: app.falla
        ) { falla in
            Button("Reintentar") { app.reintentar(falla) }
            Button("Cerrar", role: .cancel) {}
        } message: { falla in
            Text(falla.motivo)
        }
        .alert(
            "¿Descartar este borrador?",
            isPresented: Binding(
                get: { app.porDescartar != nil }, set: { if !$0 { app.porDescartar = nil } }),
            presenting: app.porDescartar
        ) { editor in
            Button("Cancelar", role: .cancel) {}
            Button("Sí, descartar", role: .destructive) {
                Task { await editor.cambiarEstado(a: .descartado) }
            }
        } message: { _ in
            Text("No se puede deshacer. Podrás verlo, pero no editarlo.")
        }
        .modifier(AvisoDeRespaldo(app: app))
        .onChange(of: app.enPrimero, initial: true) { _, enPrimero in
            if !enPrimero { alEntrar() } else if medida != .zero { alMedir(medidaEntera) }
        }
        .onChange(of: medidaEntera) { _, nueva in alMedir(nueva) }
    }

    /// Qué es lo que se está viendo. Va siempre a la vista, y nada se pone encima.
    private var banda: String {
        switch app.pantalla {
        case .primero: "Borrador. No es una factura."
        case .lista: "Borradores. No son facturas."
        case .editor(let editor): "\(editor.estado.nombre). No es una factura."
        }
    }

    /// Los avisos van debajo de la banda y corren lo que sigue. En lo normal no salen: respaldar y
    /// abrir demoran menos de medio segundo.
    private var arriba: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let noticia = app.noticia { franja(noticia) }
            Banda(banda, letra)
            Group {
                if app.respaldando, app.cerrarAlTerminar {
                    respaldando
                } else {
                    AvisoDeDemora(texto: app.respaldando ? "Respaldando…" : nil, letra: letra)
                }
                AvisoDeDemora(texto: app.esperando.map { "Abriendo \($0)…" }, letra: letra)
                // Con una hoja abierta, lo dice la hoja.
                if app.ficha == nil, app.recuperacion == nil {
                    AvisoDeDemoraLarga(app: app, letra: letra)
                }
            }
            .padding(.horizontal, letra.margen / 2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    /// Quiso cerrar mientras se respalda: se le contesta al tiro.
    private var respaldando: some View {
        HStack(alignment: .firstTextBaseline) {
            LineaAviso(texto: avisoDeRespaldando, tono: .tranquilo, letra: letra)
            if app.insistio {
                Spacer(minLength: 0)
                Button {
                    app.cerrarSinRespaldar()
                } label: {
                    Rotulo("Cerrar igual", letra)
                }
                .font(letra.fuente(.body))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, letra.margen / 2)
    }

    private var avisoDeRespaldando: String {
        if app.insistio {
            return "Todavía se está respaldando. Si cierras igual, el respaldo queda sin hacer, y puede "
                + "quedar un archivo terminado en «.a-medias» que no sirve."
        }
        return "Respaldando… getfactura se cierra al terminar."
    }

    private func franja(_ noticia: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            LineaAviso(texto: noticia, tono: .bien, letra: letra)
            Spacer(minLength: 0)
            Button {
                app.noticia = nil
            } label: {
                Rotulo("Listo", letra)
            }
            .background(Marca(nombre: Self.cerrarNoticia))
            .font(letra.fuente(.body))
        }
        .padding(letra.margen / 2)
        .background(Color(nsColor: .windowBackgroundColor))
        .onAppear { AccessibilityNotification.Announcement(noticia).post() }
    }

    static let cerrarNoticia = "Listo, noticia"
}
