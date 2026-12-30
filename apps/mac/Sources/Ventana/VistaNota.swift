import Comun
import SwiftUI

/// Qué se corrige, por qué, y cuánto. No cambia el documento: hace otro.
struct VistaNota: View {
    let estado: EstadoNota
    let letra: Letra
    let alCerrar: () -> Void

    enum Foco: Hashable { case monto, exento, razon }
    @FocusState private var foco: Foco?

    var body: some View {
        MarcoDeHoja(titulo: titulo, letra: letra) {
            Group {
                if estado.opciones.count > 1 {
                    ParaElegir(
                        opciones: estado.opciones.map(\.nombre), elegida: estado.elegida, letra: letra
                    ) {
                        estado.elegir($0)
                        foco = estado.eleccion?.llevaMonto == true ? .monto : .razon
                    }
                }
                if estado.eleccion?.llevaMonto == true {
                    CampoTexto(
                        nombre: estado.nombreDelMonto, ejemplo: "10.000", ayuda: estado.ayudaDelMonto,
                        error: estado.problemaDelMonto, letra: letra, foco: $foco, cual: .monto,
                        texto: Binding(get: { estado.monto }, set: { estado.escribir(monto: $0) })
                    )
                    .onSubmit { foco = estado.hayDeLosDos ? .exento : .razon }
                    if estado.hayDeLosDos {
                        CampoTexto(
                            nombre: "Exento", ejemplo: "10.000", ayuda: "Basta con uno de los dos.",
                            error: estado.problemaDelExento, letra: letra, foco: $foco, cual: .exento,
                            texto: Binding(get: { estado.montoExento }, set: { estado.escribir(exento: $0) })
                        )
                        .onSubmit { foco = .razon }
                    }
                }
                if estado.eleccion != nil {
                    CampoTexto(
                        nombre: estado.eleccion == .texto ? "Qué decía mal y cómo debe decir" : "Por qué",
                        ejemplo: estado.eleccion == .texto ? "Dice Maipu, debe decir Maipú" : "Se devolvió",
                        letra: letra, foco: $foco, cual: .razon,
                        texto: Binding(get: { estado.razon }, set: { estado.escribir(razon: $0) }))
                }
            }
            .disabled(!estado.emision.seElige)
        } pie: {
            VStack(alignment: .leading, spacing: letra.margen * 0.6) {
                // Junto al botón: con dos montos o la letra grande, arriba quedaría fuera de la vista.
                if let tipo = estado.tipo {
                    VStack(alignment: .leading, spacing: letra.margen / 5) {
                        Text("Se hace una \(tipo.nombre.lowercased()), con fecha de hoy.")
                        Text("Total: \(total)").font(letra.fuente(.headline, .semibold)).monospacedDigit()
                            .background(Marca(nombre: PieDeEmision.total))
                        Text("Después no se puede editar.").foregroundStyle(.secondary)
                    }
                }
                if let problema = estado.problema {
                    LineaAviso(texto: problema, tono: .atencion, letra: letra)
                }
                PieDeEmision(
                    emision: estado.emision,
                    accion: estado.tipo.map { "Hacer la \($0.nombre.lowercased())" } ?? "Hacer",
                    sePuede: estado.sePuede, enterPasa: foco == .monto || foco == .exento, letra: letra,
                    alCerrar: alCerrar, alHacer: { Task { await estado.hacer() } })
            }
        }
        .task { if estado.eleccion != nil { foco = .razon } }
    }

    private var titulo: String {
        "\(estado.documento.soloSeCorrige ? "Corregir" : "Corregir o anular") la \(estado.documento.titulo)"
    }

    private var total: String {
        estado.total.map { Numero.dinero($0, moneda: estado.documento.moneda) } ?? "—"
    }
}
