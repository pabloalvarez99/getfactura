import Accessibility
import Comun
import SwiftUI

/// Mientras la prueba se prepara sola. Solo se queda aquí si algo falla.
struct VistaPreparar: View {
    static let reintentar = "Reintentar"

    let prueba: EstadoPrueba
    let letra: Letra

    var body: some View {
        VStack(alignment: .leading, spacing: letra.margen * 0.6) {
            if let falla = prueba.falla {
                Text("No se pudo preparar la prueba").font(letra.fuente(.title2, .semibold))
                LineaAviso(texto: falla, tono: .atencion, letra: letra)
                Text("Lo que ya se hizo no se repite.").foregroundStyle(.secondary)
                Button {
                    Task { await prueba.preparar() }
                } label: {
                    Rotulo(Self.reintentar, letra)
                }
                .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
                .keyboardShortcut(.defaultAction)
                .background(Marca(nombre: Self.reintentar))
            } else {
                AvisoDelLlavero(
                    espera: prueba.espera, siNo: "Preparando la prueba, con datos inventados…", letra: letra)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .font(letra.fuente(.body))
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .padding(letra.margen)
    }
}

/// Mientras la app trabaja: si lo que falta es que macOS suelte el Llavero, se dice eso.
struct AvisoDelLlavero: View {
    static let texto = "Esperando el permiso del Llavero de macOS…"

    let espera: EsperaDelLlavero
    /// Lo que se dice en cualquier otra demora.
    var siNo: String?
    let letra: Letra

    var body: some View {
        if espera.seEspera {
            LineaAviso(texto: Self.texto, tono: .espera, letra: letra)
                .onAppear { AccessibilityNotification.Announcement(Self.texto).post() }
        } else if let siNo {
            AvisoDeDemora(texto: siNo, letra: letra)
        }
    }
}
