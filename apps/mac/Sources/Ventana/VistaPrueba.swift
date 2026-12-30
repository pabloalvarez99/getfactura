import Comun
import SwiftUI

/// Todo lo que va en la ventana de «Probar documentos». La franja está siempre: la pone `Banda`.
struct VistaPrueba: View {
    let prueba: EstadoPrueba
    let letra: Letra
    /// Lo de abajo ya está puesto y pidió el teclado para su campo. Recién ahí baja una hoja: si entran
    /// a la vez, como en la pausa al abrir, la hoja puede quedar sin el cursor.
    @State private var yaSeVe = false

    var body: some View {
        Group {
            switch prueba.paso {
            case .abriendo:
                conFranja { AvisoDelLlavero(espera: prueba.espera, siNo: "Abriendo la prueba…", letra: letra) }
            case .noAbrio(let motivo):
                conFranja {
                    LineaAviso(texto: motivo, tono: .atencion, letra: letra)
                    Button {
                        Task { await prueba.iniciar() }
                    } label: {
                        Rotulo("Reintentar", letra)
                    }
                    .keyboardShortcut(.defaultAction)
                }
            case .preparar:
                VStack(spacing: 0) {
                    Banda("", letra)
                    VistaPreparar(prueba: prueba, letra: letra)
                }
                .background(Color(nsColor: .windowBackgroundColor))
            case .listo:
                VStack(spacing: 0) {
                    if prueba.pausa != nil { FranjaDePausa(letra: letra) { prueba.resolverPausa() } }
                    VistaApp(
                        app: prueba.app, letra: letra, prueba: prueba, alMedir: { _ in }, alEntrar: {})
                }
                .task { yaSeVe = true }
                .onDisappear { yaSeVe = false }
            }
        }
        // Una sola hoja que cambia por dentro: pasar de una a otra no la baja y la sube.
        .sheet(isPresented: Binding(get: { yaSeVe && prueba.hoja != nil }, set: { _ in })) {
            if let hoja = prueba.hoja { esta(hoja).id(hoja.id) }
        }
        .tint(.purple)
        .environment(\.enPrueba, true)
    }

    @ViewBuilder private func esta(_ hoja: EstadoPrueba.Hoja) -> some View {
        switch hoja {
        case .hacer(let estado):
            VistaHacer(estado: estado, letra: letra) { prueba.cerrarHoja() }
        case .lista(let lista):
            VistaDocumentos(
                lista: lista, letra: letra, alAbrir: { prueba.ver($0) }, alCerrar: { prueba.cerrarHoja() })
        case .documento(let estado):
            VistaDocumento(
                estado: estado, sePuedeNota: prueba.pausa == nil, letra: letra,
                alHacerNota: { prueba.hacerNota() }, alGuardarPdf: { prueba.guardarPdf() },
                alGuardarXml: { Task { await prueba.guardarXml() } }, alCerrar: { prueba.cerrarHoja() })
        case .nota(let estado):
            VistaNota(estado: estado, letra: letra) { prueba.cerrarHoja() }
        case .revisar(let estado):
            VistaRevisar(estado: estado, letra: letra) { prueba.cerrarHoja() }
        case .pausa(let estado):
            VistaPausa(estado: estado, letra: letra) { prueba.cerrarHoja() }
        }
    }

    private func conFranja(@ViewBuilder _ contenido: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Banda("", letra)
            VStack(alignment: .leading, spacing: letra.margen * 0.6) { contenido() }
                .padding(letra.margen)
            Spacer(minLength: 0)
        }
        .font(letra.fuente(.body))
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color(nsColor: .windowBackgroundColor))
    }
}
