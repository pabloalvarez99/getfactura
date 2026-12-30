import AppKit
import Comun
import SwiftUI

/// El panel del sistema para elegir el respaldo.
@MainActor
func panelDeRecuperar() -> NSOpenPanel {
    let panel = NSOpenPanel()
    panel.title = "Recuperar un respaldo"
    panel.prompt = "Revisar"
    panel.message =
        "Elige un archivo hecho con «Respaldar…». Todavía no cambia nada: primero verás qué trae."
    panel.canChooseFiles = true
    panel.canChooseDirectories = false
    panel.allowsMultipleSelection = false
    return panel
}

/// Cómo terminó, y lo que se le cuenta a la persona.
struct FinDeRecuperar: Equatable {
    var bien = false
    var titulo: String
    var textos: [String]
    /// Lo que se puede mostrar en el Finder.
    var archivo: URL?

    /// Si la base estaba dañada, el motor guarda con ella su `-wal` o su `-journal`: van juntos.
    static func partes(de copia: URL) -> [URL] {
        let carpeta = copia.deletingLastPathComponent()
        let extras = ["-wal", "-journal"]
            .map { carpeta.appending(path: copia.lastPathComponent + $0) }
            .filter { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) }
        return [copia] + extras
    }

    /// `noAbrio` trae el porqué si después no se pudo abrir: entonces no se dice que recuperó.
    static func recuperado(
        _ propuesta: EstadoApp.Propuesta, anterior: URL?, noAbrio: String?
    ) -> FinDeRecuperar {
        var textos: [String] = []
        if let noAbrio {
            textos.append(noAbrio)
        } else {
            textos.append("Ahora ves los datos de «\(propuesta.archivo.lastPathComponent)».")
            if !propuesta.visto.conHuella { textos.append("Revisa que estén bien.") }
        }
        if let anterior {
            textos.append("Lo que tenías antes está en \(anterior.path(percentEncoded: false))")
            if partes(de: anterior).count > 1 {
                textos.append("Son varios archivos que van juntos: si los copias o los mueves, llévalos todos.")
            }
            textos.append(
                "Para encontrarlo después: menú Archivo, «Mostrar lo que tenía antes de recuperar».")
        }
        return FinDeRecuperar(
            bien: noAbrio == nil,
            titulo: noAbrio == nil ? "Respaldo recuperado" : "No se pudo abrir lo recuperado",
            textos: textos, archivo: anterior)
    }

    static func noSePudo(_ motivo: String) -> FinDeRecuperar {
        FinDeRecuperar(titulo: "No se pudo recuperar", textos: [motivo])
    }

    static let sinCambios = "Tus datos no cambiaron."
    /// Cuando el motor ya lo dijo, o avisó que no se sabe: al lado se contradirían. No trae otra seña
    /// que su texto, de `crates/storage/src/archivo.rs`.
    private static let yaLoDijo = [
        "Tus datos no cambiaron", "pueden haber quedado incompletos",
        "no se sabe si el respaldo quedó puesto",
    ]
    /// Solo cuando es cierto.
    mutating func decirQueNoCambiaron() {
        let dicho = textos.joined(separator: " ")
        if !Self.yaLoDijo.contains(where: { dicho.contains($0) }) { textos.append(Self.sinCambios) }
    }
}

/// La hoja, de principio a fin.
struct VistaRecuperar: View {
    let app: EstadoApp
    let banda: String
    let letra: Letra

    @State private var alto: CGFloat = 0

    init(app: EstadoApp, banda: String, letra: Letra) {
        self.app = app
        self.banda = banda
        self.letra = letra
    }

    /// Lo que cabe en la pantalla; el resto se desliza.
    private var altoMayor: CGFloat { (NSScreen.main?.visibleFrame.height ?? 800) * 0.55 }

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.8) {
            switch app.recuperacion {
            case .revisando:
                LineaAviso(texto: "Revisando el respaldo…", tono: .tranquilo, letra: letra)
                AvisoDeDemoraLarga(app: app, letra: letra)
            case .recuperando:
                LineaAviso(
                    texto: app.demora == .recuperar
                        ? "Recuperando…" : "Recuperando… getfactura no se puede cerrar hasta terminar.",
                    tono: .tranquilo, letra: letra)
                AvisoDeDemoraLarga(app: app, letra: letra)
            case .porConfirmar(let propuesta):
                deslizar {
                    Text("Qué trae «\(propuesta.archivo.lastPathComponent)»")
                        .font(letra.fuente(.title2, .semibold))
                    comparar(propuesta.visto.trae, propuesta.hoy)
                    if let hoy = propuesta.hoy, propuesta.visto.trae.esMasViejo(que: hoy) {
                        LineaAviso(
                            texto: "El respaldo es más viejo que lo de hoy: lo que hiciste después no viene.",
                            tono: .atencion, letra: letra)
                    }
                    ForEach(notas(propuesta), id: \.self) { Text($0) }
                    if !propuesta.visto.conHuella {
                        LineaAviso(
                            texto: "No se puede comprobar que este archivo esté intacto. "
                                + "Si lo recuperas, revisa después que tus datos estén bien.",
                            tono: .atencion, letra: letra)
                    }
                }
                botones {
                    Button {
                        app.cerrarRecuperacion()
                    } label: {
                        Rotulo("Cancelar", letra)
                    }
                    .keyboardShortcut(.cancelAction)
                    // Sin tecla: Enter no recupera. Hay que elegirlo a propósito.
                    Button {
                        Task { await app.recuperar() }
                    } label: {
                        Rotulo("Recuperar este respaldo", letra)
                    }
                    .background(Marca(nombre: Self.recuperar))
                }
            case .termino(let fin):
                deslizar {
                    LineaAviso(texto: fin.titulo, tono: fin.bien ? .bien : .atencion, letra: letra)
                    ForEach(fin.textos, id: \.self) { Text($0).textSelection(.enabled) }
                }
                botones {
                    if let archivo = fin.archivo {
                        Button {
                            NSWorkspace.shared.activateFileViewerSelecting(FinDeRecuperar.partes(de: archivo))
                        } label: {
                            Rotulo("Mostrar en el Finder", letra)
                        }
                    }
                    Button {
                        app.cerrarRecuperacion()
                    } label: {
                        Rotulo("Listo", letra)
                    }
                    .keyboardShortcut(.defaultAction)
                    .background(Marca(nombre: Self.listo))
                }
            case nil: EmptyView()
            }
        }
        .font(letra.fuente(.body))
        .padding(letra.margen)
        .modifier(ConBanda(texto: banda, letra: letra))
        .frame(width: 480 * min(letra.escala, 1.5), alignment: .leading)
        .interactiveDismissDisabled()
        .modifier(EligeSiCerrar(app: app))
    }

    static let recuperar = "Recuperar este respaldo"
    static let listo = "Listo, recuperar"

    private func deslizar(@ViewBuilder _ contenido: () -> some View) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: letra.margen * 0.8) { contenido() }
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { alto = $0 })
        }
        .scrollBounceBehavior(.basedOnSize)
        .frame(height: min(alto, altoMayor))
    }

    private func botones(@ViewBuilder _ contenido: () -> some View) -> some View {
        HStack {
            Spacer(minLength: 0)
            contenido()
        }
        .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
    }

    private func comparar(_ trae: LoQueHay, _ hoy: LoQueHay?) -> some View {
        Grid(alignment: .topLeading, horizontalSpacing: letra.margen, verticalSpacing: letra.margen / 3) {
            GridRow {
                Text("").accessibilityHidden(true)
                Text("El respaldo").font(letra.fuente(.headline, .semibold))
                Text("Hoy").font(letra.fuente(.headline, .semibold))
            }
            ForEach(filasParaComparar(trae, hoy), id: \.nombre) { fila in
                GridRow {
                    Text(fila.nombre).foregroundStyle(.secondary)
                    Text(fila.trae)
                    Text(fila.hoy)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(fila.nombre). El respaldo: \(fila.trae). Hoy: \(fila.hoy).")
            }
        }
    }

    private func notas(_ propuesta: EstadoApp.Propuesta) -> [String] {
        var notas: [String] = []
        if propuesta.hoy == nil { notas.append("Lo que hay hoy no se pudo leer.") }
        notas.append("Si lo recuperas, reemplaza todo lo de hoy. Tus datos de ahora se guardan aparte.")
        if app.sinGuardar { notas.append("Lo que no guardaste se pierde.") }
        return notas
    }
}

struct FilaParaComparar: Equatable {
    var nombre: String
    var trae: String
    var hoy: String
}

func filasParaComparar(_ trae: LoQueHay, _ hoy: LoQueHay?) -> [FilaParaComparar] {
    func fila(_ nombre: String, _ dato: (LoQueHay) -> String) -> FilaParaComparar {
        FilaParaComparar(nombre: nombre, trae: dato(trae), hoy: hoy.map(dato) ?? "—")
    }
    return [
        fila("Empresas") { $0.empresas.isEmpty ? "Ninguna" : $0.empresas.map(\.nombre).joined(separator: ", ") },
        fila("Clientes") { "\($0.clientes)" },
        fila("Borradores") { "\($0.borradores)" },
        fila("Primer borrador, sin empresa") { $0.primerBorrador ? "Sí" : "No" },
        fila("Último cambio") { $0.ultimoCambio.flatMap { Fecha.conHora($0) } ?? "Ninguno" },
    ]
}
