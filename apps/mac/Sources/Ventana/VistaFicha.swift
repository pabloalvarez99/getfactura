import Comun
import SwiftUI

/// Los datos de la empresa o de un cliente nuevo. Va como hoja, encima de la ventana.
struct VistaFicha: View {
    let app: EstadoApp
    let estado: EstadoFicha
    let banda: String
    let letra: Letra
    let alCerrar: () -> Void

    @FocusState private var foco: EstadoFicha.Campo?
    @State private var alto: CGFloat = 0
    @State private var preguntando = false

    init(
        app: EstadoApp, estado: EstadoFicha, banda: String, letra: Letra,
        alCerrar: @escaping () -> Void
    ) {
        self.app = app
        self.estado = estado
        self.banda = banda
        self.letra = letra
        self.alCerrar = alCerrar
    }

    /// Lo que cabe en la pantalla; el resto se desliza.
    private var altoMayor: CGFloat { (NSScreen.main?.visibleFrame.height ?? 800) * 0.55 }

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.8) {
            Text(estado.titulo).font(letra.fuente(.title2, .semibold))
            ScrollView {
                VStack(alignment: .leading, spacing: letra.margen * 0.8) {
                    Text(
                        "El RUT y el nombre son obligatorios. "
                            + "El giro, la dirección y la comuna harán falta para completar un borrador."
                    )
                    .font(letra.fuente(.body))
                    .fixedSize(horizontal: false, vertical: true)
                    ForEach(EstadoFicha.Campo.allCases, id: \.self) { campo in
                        CampoTexto(
                            nombre: campo.etiqueta, ayuda: campo.ayuda, error: estado.errores[campo],
                            letra: letra, foco: $foco, cual: campo,
                            texto: Binding(
                                get: { estado.texto(campo) }, set: { estado.escribir(campo, $0) })
                        )
                        .onSubmit { alEntrar(campo) }
                    }
                }
                // El borde del foco sobresale un poco: que no se corte.
                .padding(4)
                .onGeometryChange(for: CGFloat.self, of: { $0.size.height }, action: { alto = $0 })
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(height: min(alto, altoMayor))
            if estado.conflicto != nil {
                LineaAviso(
                    texto: "No quedó guardado: estos datos cambiaron en otra ventana. "
                        + "Lo que escribiste sigue aquí. Elige con cuál te quedas.",
                    tono: .atencion, letra: letra)
            } else if let falla = estado.falla {
                LineaAviso(texto: falla, tono: .atencion, letra: letra)
            }
            AvisoDeDemoraLarga(app: app, letra: letra)
            HStack {
                Spacer(minLength: 0)
                Button {
                    if estado.sinGuardar { preguntando = true } else { alCerrar() }
                } label: {
                    Rotulo("Cancelar", letra)
                }
                .keyboardShortcut(.cancelAction)
                if estado.conflicto != nil {
                    // Ninguno es el de Enter: hay que elegir a propósito.
                    Button {
                        estado.usarLoGuardado()
                    } label: {
                        Rotulo("Usar lo guardado", letra)
                    }
                    Button {
                        Task { await estado.guardarLoMio() }
                    } label: {
                        Rotulo("Guardar lo mío", letra)
                    }
                } else {
                    Button {
                        guardar()
                    } label: {
                        Rotulo("Guardar", letra)
                    }
                    .buttonStyle(.borderedProminent)
                    // Donde Enter pasa al campo que sigue, todavía no es el botón de Enter.
                    .keyboardShortcut(enterPasa ? nil : KeyboardShortcut.defaultAction)
                }
            }
            .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
            .font(letra.fuente(.body))
            .disabled(estado.guardando)
        }
        .padding(letra.margen)
        .modifier(ConBanda(texto: banda, letra: letra))
        .frame(width: 440 * min(letra.escala, 1.5))
        .interactiveDismissDisabled()
        .task { foco = estado.primerCampo }
        .onChange(of: foco) { antes, _ in
            if antes == .identificador { estado.ordenarRut() }
        }
        .modifier(EligeSiCerrar(app: app))
        .alert("¿Salir sin guardar?", isPresented: $preguntando) {
            Button("Seguir escribiendo", role: .cancel) {}
            Button("Salir sin guardar", role: .destructive) { alCerrar() }
        } message: {
            Text("Lo que escribiste aquí se pierde.")
        }
    }

    private func alEntrar(_ campo: EstadoFicha.Campo) {
        if let siguiente = estado.siguiente(a: campo) { foco = siguiente } else { guardar() }
    }

    private var enterPasa: Bool { foco.map { estado.siguiente(a: $0) != nil } ?? false }

    private func guardar() {
        Task {
            if !(await estado.guardar()), let malo = estado.primerError { foco = malo }
        }
    }
}
