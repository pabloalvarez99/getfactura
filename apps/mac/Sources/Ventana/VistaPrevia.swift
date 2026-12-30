import Comun
import SwiftUI

/// El borrador guardado, tal como sale en el papel. Va como hoja, encima de la ventana.
struct VistaPrevia: View {
    /// El panel del Mac también guarda el PDF: se dice, porque ahí casi no se nota.
    static let imprimir = "Imprimir o guardar PDF…"

    let documento: Documento
    let letra: Letra
    let alImprimir: () -> Void
    let alCerrar: () -> Void

    init(
        documento: Documento, letra: Letra,
        alImprimir: @escaping () -> Void, alCerrar: @escaping () -> Void
    ) {
        self.documento = documento
        self.letra = letra
        self.alImprimir = alImprimir
        self.alCerrar = alCerrar
    }

    var body: some View {
        VStack(spacing: 0) {
            Banda(Documento.aviso, letra)
            GeometryReader { lugar in
                ScrollView([.vertical, .horizontal]) {
                    HojasEnPantalla(documento: documento, zoom: letra.escala)
                        .padding(16)
                        // Al centro si sobra lugar; si falta, se desliza.
                        .frame(minWidth: lugar.size.width, minHeight: lugar.size.height)
                }
            }
            .background(Color(nsColor: .underPageBackgroundColor))
            Divider()
            HStack {
                Spacer(minLength: 0)
                Button(action: alCerrar) { Rotulo("Volver al borrador", letra) }
                    .keyboardShortcut(.cancelAction)
                botonDeImprimir(Self.imprimir)
            }
            .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
            .font(letra.fuente(.body))
            .padding(letra.margen)
        }
        .frame(width: 680 * min(letra.escala, 1.5), height: alto)
    }

    /// La marca lleva el mismo texto que se ve: si cambia, el recorrido lo nota.
    private func botonDeImprimir(_ texto: String) -> some View {
        Button(action: alImprimir) { Rotulo(texto, letra) }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .background(Marca(nombre: texto))
    }

    /// Lo que cabe en la pantalla; el resto se desliza.
    private var alto: CGFloat { min((NSScreen.main?.visibleFrame.height ?? 800) * 0.8, 900) }
}

private struct HojasEnPantalla: NSViewRepresentable {
    let documento: Documento
    let zoom: CGFloat

    func makeNSView(context: Context) -> Hojas {
        Hojas(documento, papel: NSPrintInfo.shared.paperSize, enPantalla: true)
    }

    func updateNSView(_ hojas: Hojas, context: Context) {}

    func sizeThatFits(_ propuesto: ProposedViewSize, nsView: Hojas, context: Context) -> CGSize? {
        CGSize(width: nsView.tamano.width * zoom, height: nsView.tamano.height * zoom)
    }
}
