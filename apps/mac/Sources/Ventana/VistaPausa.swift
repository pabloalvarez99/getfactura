import Accessibility
import AppKit
import Comun
import SwiftUI

/// Mientras hay una pausa, va arriba de la ventana: se ve todo y no se hace ningún documento.
struct FranjaDePausa: View {
    static let resolver = "Resolver…"
    let letra: Letra
    let alResolver: () -> Void

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            LineaAviso(
                texto: "En pausa. Puedes ver todo, pero no hacer documentos.", tono: .atencion, letra: letra)
            Spacer(minLength: 0)
            Button(action: alResolver) { Rotulo(Self.resolver, letra) }
                .background(Marca(nombre: Self.resolver))
                .font(letra.fuente(.body))
        }
        .padding(letra.margen / 2)
        .background(Color(nsColor: .windowBackgroundColor))
    }
}

struct VistaPausa: View {
    static let seguir = "Seguir, pausa"
    static let conFoco = "Seguir con foco, pausa"
    static let resumen = "Resumen, pausa"
    static func marca(_ salto: Int) -> String { "salto \(salto + 1)" }

    let estado: EstadoPausa
    let letra: Letra
    let alCerrar: () -> Void
    @FocusState private var foco: Int?
    @FocusState private var enConfirmar: Bool

    var body: some View {
        MarcoDeHoja(titulo: titulo, letra: letra) {
            if let viendo = estado.viendo { seSaltan(viendo) } else { campos }
        } pie: {
            VStack(alignment: .leading, spacing: letra.margen / 2) {
                // Si la lista es larga y se desliza, esto no se mueve de aquí.
                if let resumen = estado.resumen {
                    Text(resumen)
                        .font(letra.fuente(.headline, .semibold))
                        .background(Marca(nombre: Self.resumen))
                }
                if estado.trabajando { AvisoDelLlavero(espera: estado.espera, letra: letra) }
                if let falla = estado.falla { LineaAviso(texto: falla, tono: .atencion, letra: letra) }
                botones
            }
        }
        // Otra hoja por dentro: la lista parte arriba, aunque los campos se hayan deslizado.
        .id(estado.viendo != nil)
        // Como en la ficha, y sin `defaultFocus`: solo esta hoja lo tenía, y aquí Enter no avanzaba.
        .task(id: estado.viendo) { if estado.viendo == nil { foco = 0 } else { await estado.dejarLeer() } }
        // La lista entera, antes de que se pueda confirmar.
        .onChange(of: estado.viendo) { _, nuevo in
            guard let nuevo else { return }
            let todo = [titulo] + nuevo.map(linea) + [estado.resumen ?? ""]
            AccessibilityNotification.Announcement(todo.joined(separator: ". ")).post()
        }
    }

    private var titulo: String {
        guard let viendo = estado.viendo else { return "Antes de seguir, revisa los folios" }
        return viendo.isEmpty ? "Todo listo para seguir" : "Estos folios no se usarán"
    }

    private var campos: some View {
        Group {
            Text(estado.mensaje)
            ForEach(Array(estado.campos.enumerated()), id: \.element.id) { lugar, campo in
                CampoTexto(
                    nombre: nombre(campo), ayuda: ayuda(campo), error: campo.error, letra: letra,
                    foco: $foco, cual: lugar,
                    texto: Binding(get: { estado.campos[lugar].texto }, set: { estado.escribir(lugar, $0) })
                )
                .onSubmit { alEntrar(lugar) }
            }
            .disabled(!estado.seEscribe)
        }
    }

    private var botones: some View {
        HStack {
            Spacer(minLength: 0)
            if case .porConfirmar = estado.paso {
                Button { estado.volver() } label: { Rotulo("Volver", letra) }
                    .keyboardShortcut(.cancelAction)
                // Sin Enter: es una decisión, no un paso. Con Tab y espacio, aunque macOS no tenga
                // puesto que Tab pase por los botones.
                Button(action: seguir) { Rotulo(boton, letra) }
                    .buttonStyle(.borderedProminent)
                    .background(Marca(nombre: Self.seguir))
                    .background { if enConfirmar { Marca(nombre: Self.conFoco) } }
                    .focusable()
                    .focused($enConfirmar)
                    .onKeyPress(.space, phases: .down) { _ in
                        seguir()
                        return .handled
                    }
                    .disabled(!estado.sePuede)
            } else {
                Button(action: alCerrar) { Rotulo("Ahora no", letra) }
                    .keyboardShortcut(.cancelAction)
                    .disabled(estado.trabajando)
                Button(action: seguir) { Rotulo(boton, letra) }
                    .buttonStyle(.borderedProminent)
                    // Donde Enter pasa al campo que sigue, todavía no es el botón de Enter.
                    .keyboardShortcut(enterPasa ? nil : KeyboardShortcut.defaultAction)
                    .background(Marca(nombre: Self.seguir))
                    .disabled(!estado.sePuede)
            }
        }
        .controlSize(letra.escala < 1.3 ? .large : .extraLarge)
    }

    private var enterPasa: Bool { foco.map { estado.siguiente(a: $0) != nil } ?? false }

    private func alEntrar(_ lugar: Int) {
        if let siguiente = estado.siguiente(a: lugar) { foco = siguiente } else { seguir() }
    }

    /// Un mismo Enter puede llegar del campo y del botón: el segundo no confirma lo que nadie alcanzó a ver.
    private func seguir() {
        guard !esRepeticion(NSApp.currentEvent) else { return }
        let visto = estado.paso
        Task { if estado.paso == visto { await estado.seguir() } }
    }

    private var boton: String {
        switch estado.paso {
        case .preguntando: "Ver qué se salta"
        case .trabajando: "Revisando…"
        case .porConfirmar: "Sí, seguir desde ahí"
        case .porMirar: "Reintentar"
        }
    }

    private func nombre(_ campo: EstadoPausa.Campo) -> String {
        "Último folio de \(campo.conocido.tipo.nombre.lowercased())\(deQuien(campo.conocido.rut))"
    }

    /// Solo si hay más de un RUT: si no, sobra.
    private func deQuien(_ rut: String) -> String {
        Set(estado.campos.map(\.conocido.rut)).count > 1 ? ", RUT \(Rut.mostrar(rut))" : ""
    }

    private func ayuda(_ campo: EstadoPausa.Campo) -> String {
        campo.conocido.folio == 0
            ? "Aquí no hay ninguna. Si nunca hiciste, escribe 0."
            : "Aquí la última es la \(Numero.conMiles(String(campo.conocido.folio))). Escribe esa, u otra mayor."
    }

    private func linea(_ salto: Reanudacion.Salto) -> String { salto.texto + deQuien(salto.rut) }

    private func seSaltan(_ saltos: [Reanudacion.Salto]) -> some View {
        VStack(alignment: .leading, spacing: letra.margen / 5) {
            ForEach(Array(saltos.enumerated()), id: \.offset) { lugar, salto in
                Text(linea(salto)).background(Marca(nombre: Self.marca(lugar)))
            }
        }
    }
}

/// Una tecla que se dejó apretada se repite sola: con eso no se decide nada.
@MainActor
func esRepeticion(_ evento: NSEvent?) -> Bool {
    guard let evento, evento.type == .keyDown else { return false }
    return evento.isARepeat
}
