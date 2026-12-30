import Comun
import SwiftUI

/// Los documentos hechos, del último al primero. Con las flechas y Enter se abre uno.
struct VistaDocumentos: View {
    static let titulo = "Documentos de prueba"

    let lista: EstadoBusqueda<DocumentoHecho>
    let letra: Letra
    let alAbrir: (DocumentoHecho) -> Void
    let alCerrar: () -> Void

    @FocusState private var conFoco: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Banda("", letra)
            Text(Self.titulo).font(letra.fuente(.title2, .semibold))
                .fixedSize(horizontal: false, vertical: true)
                .background(Marca(nombre: PieDeEmision.titulo))
                .padding(letra.margen)
            contenido
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            Divider()
            HStack {
                if lista.pagina > 1 {
                    Button { lista.pasar(a: lista.pagina - 1) } label: { Rotulo("Página anterior", letra) }
                }
                if lista.hayMas {
                    Button { lista.pasar(a: lista.pagina + 1) } label: { Rotulo("Página siguiente", letra) }
                }
                Spacer(minLength: 0)
                Button(action: alCerrar) { Rotulo("Cerrar", letra) }.keyboardShortcut(.cancelAction)
            }
            .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
            .padding(letra.margen)
        }
        .font(letra.fuente(.body))
        .frame(width: 560 * min(letra.escala, 1.5), height: altoDeHoja)
        .task { conFoco = true }
    }

    @ViewBuilder private var contenido: some View {
        if let falla = lista.falla {
            VStack(alignment: .leading, spacing: letra.margen * 0.6) {
                LineaAviso(texto: falla, tono: .atencion, letra: letra)
                Button { lista.cargar() } label: { Rotulo("Reintentar", letra) }
            }
            .padding(letra.margen)
        } else if lista.datos.isEmpty {
            Text(
                lista.cargando
                    ? "" : "Todavía no hay ninguno. Abre un borrador y usa «\(VistaEditor.hacerDocumento)»."
            )
            .fixedSize(horizontal: false, vertical: true)
            .padding(letra.margen)
        } else {
            ScrollViewReader { lector in
                ScrollView {
                    VStack(alignment: .leading, spacing: letra.margen / 4) {
                        ForEach(lista.datos) { documento in
                            Button { alAbrir(documento) } label: { fila(documento) }
                                .buttonStyle(.plain)
                                .modifier(FilaMarcada(marcada: lista.marcado == documento.id))
                                .background(Marca(nombre: documento.titulo))
                            Divider()
                        }
                    }
                    .padding(.horizontal, letra.margen)
                }
                .focusable()
                .focusEffectDisabled()
                .focused($conFoco)
                .modifier(
                    FlechasDelBuscador(busqueda: lista) {
                        "\($0.titulo), \($0.cliente?.nombre ?? "sin cliente")"
                    }
                )
                .onKeyPress(.return) {
                    guard let cual = lista.elDeEnter else { return .ignored }
                    alAbrir(cual)
                    return .handled
                }
                .onChange(of: lista.marcado) {
                    if let cual = lista.marcado { lector.scrollTo(cual) }
                }
            }
            // La lista aparece al llegar: recién ahí puede tener el teclado.
            .onAppear { conFoco = true }
        }
    }

    private func fila(_ documento: DocumentoHecho) -> some View {
        VStack(alignment: .leading, spacing: letra.margen / 5) {
            HStack(alignment: .firstTextBaseline) {
                Text(documento.titulo)
                Spacer()
                Text(Numero.dinero(documento.total, moneda: documento.moneda)).monospacedDigit()
            }
            .font(letra.fuente(.headline, .semibold))
            Text(documento.cliente?.nombre ?? "Sin cliente")
            Text(documento.fecha.map(Fecha.mostrar) ?? "Sin fecha").foregroundStyle(.secondary)
            if let anulacion = documento.anulacion { Text(anulacion) }
        }
        .padding(letra.margen / 4)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

/// Lo que cabe en la pantalla; el resto se desliza.
@MainActor private var altoDeHoja: CGFloat { min((NSScreen.main?.visibleFrame.height ?? 800) * 0.85, 900) }

/// Un documento hecho: arriba lo principal, al medio el PDF.
struct VistaDocumento: View {
    static let nota = "Corregir o anular…"
    /// Ya tuvo una nota que lo anuló, y volvió a deberse: no se anula otra vez.
    static let soloCorregir = "Corregir…"
    static let guardarPdf = "Guardar PDF…"
    static let guardarXml = "Guardar XML…"

    let estado: EstadoDocumento
    /// En pausa no se hace ninguna nota.
    let sePuedeNota: Bool
    let letra: Letra
    let alHacerNota: () -> Void
    let alGuardarPdf: () -> Void
    let alGuardarXml: () -> Void
    let alCerrar: () -> Void

    private var documento: DocumentoHecho { estado.documento }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Banda("", letra)
            VStack(alignment: .leading, spacing: letra.margen / 4) {
                HStack(alignment: .firstTextBaseline) {
                    Text(documento.titulo)
                        .fixedSize(horizontal: false, vertical: true)
                        .background(Marca(nombre: PieDeEmision.titulo))
                    Spacer()
                    Text(Numero.dinero(documento.total, moneda: documento.moneda)).monospacedDigit()
                }
                .font(letra.fuente(.title2, .semibold))
                Text(
                    "\(documento.cliente?.nombre ?? "Sin cliente") · "
                        + (documento.fecha.map(Fecha.mostrar) ?? "Sin fecha"))
                Text(documento.aviso).foregroundStyle(.secondary)
                if let anulacion = documento.anulacion {
                    LineaAviso(texto: anulacion, tono: .atencion, letra: letra)
                }
                if let falla = estado.fallaDelPdf {
                    LineaAviso(texto: falla, tono: .atencion, letra: letra)
                }
                if let falla = estado.falla {
                    LineaAviso(texto: falla, tono: .atencion, letra: letra)
                } else if let guardado = estado.guardado {
                    LineaAviso(texto: guardado, tono: .bien, letra: letra)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(letra.margen)
            Group {
                if let hojas = estado.hojas {
                    VisorDePdf(pdf: hojas, nombre: "PDF de la \(documento.titulo)")
                } else if estado.fallaDelPdf != nil {
                    Button { estado.cargar() } label: { Rotulo("Reintentar", letra) }.padding(letra.margen)
                } else {
                    AvisoDeDemora(texto: "Abriendo el PDF…", letra: letra).padding(letra.margen)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(nsColor: .underPageBackgroundColor))
            Divider()
            // Con la letra grande no caben al lado: van en dos filas.
            ViewThatFits(in: .horizontal) {
                HStack { deCorregir; Spacer(minLength: letra.margen); losDemas }
                VStack(alignment: .trailing, spacing: letra.margen / 2) {
                    deCorregir
                    losDemas
                }
                VStack(alignment: .trailing, spacing: letra.margen / 2) {
                    deCorregir
                    guardarPdf
                    guardarXml
                    cerrar
                }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
            .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
            .padding(letra.margen)
        }
        .font(letra.fuente(.body))
        .frame(width: 680 * min(letra.escala, 1.5), height: altoDeHoja)
    }

    @ViewBuilder private var deCorregir: some View {
        if estado.sePuedeCorregir, sePuedeNota {
            let nombre = documento.soloSeCorrige ? Self.soloCorregir : Self.nota
            Button(action: alHacerNota) { Rotulo(nombre, letra) }.background(Marca(nombre: nombre))
        }
    }
    private var losDemas: some View { HStack { guardarPdf; guardarXml; cerrar } }
    private var guardarPdf: some View {
        Button(action: alGuardarPdf) { Rotulo(Self.guardarPdf, letra) }.disabled(estado.pdf == nil)
    }
    private var guardarXml: some View {
        Button(action: alGuardarXml) { Rotulo(Self.guardarXml, letra) }
    }
    private var cerrar: some View {
        Button(action: alCerrar) { Rotulo("Cerrar", letra) }.keyboardShortcut(.cancelAction)
    }
}
