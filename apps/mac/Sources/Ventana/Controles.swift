import AppKit
import Comun
import SwiftUI

/// Los de SwiftUI no crecen con la letra: estos son los de AppKit, con su letra puesta.

/// Una lista para elegir uno.
struct ListaParaElegir: NSViewRepresentable {
    let nombre: String
    let opciones: [String]
    let elegida: Int
    let letra: NSFont
    let alto: CGFloat
    let alElegir: (Int) -> Void

    @MainActor
    final class Avisa: NSObject {
        var alElegir: (Int) -> Void
        init(_ alElegir: @escaping (Int) -> Void) { self.alElegir = alElegir }
        @objc func cambio(_ boton: NSPopUpButton) { alElegir(boton.indexOfSelectedItem) }
    }

    func makeCoordinator() -> Avisa { Avisa(alElegir) }

    func makeNSView(context: Context) -> NSPopUpButton {
        let boton = NSPopUpButton(frame: .zero, pullsDown: false)
        boton.target = context.coordinator
        boton.action = #selector(Avisa.cambio(_:))
        boton.setAccessibilityLabel(nombre)
        return boton
    }

    func updateNSView(_ boton: NSPopUpButton, context: Context) {
        context.coordinator.alElegir = alElegir
        if boton.itemTitles != opciones {
            boton.removeAllItems()
            boton.addItems(withTitles: opciones)
        }
        boton.selectItem(at: elegida)
        boton.isEnabled = context.environment.isEnabled
        boton.font = letra
        boton.menu?.font = letra
        // El de siempre tiene alto fijo: con letra grande la cortaría.
        boton.bezelStyle = letra.pointSize > NSFont.systemFontSize + 1 ? .flexiblePush : .push
    }

    func sizeThatFits(_ propuesto: ProposedViewSize, nsView: NSPopUpButton, context: Context) -> CGSize? {
        let suyo = nsView.intrinsicContentSize
        return CGSize(width: suyo.width, height: max(suyo.height, alto))
    }
}

/// Un día, escrito o con sus flechas.
struct CampoDeFecha: NSViewRepresentable {
    let nombre: String
    let dia: Date
    let letra: NSFont
    let alto: CGFloat
    let alElegir: (Date) -> Void

    @MainActor
    final class Avisa: NSObject {
        var alElegir: (Date) -> Void
        init(_ alElegir: @escaping (Date) -> Void) { self.alElegir = alElegir }
        @objc func cambio(_ campo: NSDatePicker) { alElegir(campo.dateValue) }
    }

    func makeCoordinator() -> Avisa { Avisa(alElegir) }

    func makeNSView(context: Context) -> NSDatePicker {
        let campo = NSDatePicker()
        campo.datePickerStyle = .textFieldAndStepper
        campo.datePickerElements = .yearMonthDay
        campo.locale = Locale(identifier: "es_CL")
        campo.calendar = Calendar(identifier: .gregorian)
        campo.target = context.coordinator
        campo.action = #selector(Avisa.cambio(_:))
        campo.setAccessibilityLabel(nombre)
        return campo
    }

    func updateNSView(_ campo: NSDatePicker, context: Context) {
        context.coordinator.alElegir = alElegir
        // Solo si es otro: ponerlo de nuevo interrumpe a quien lo está escribiendo.
        if Fecha.texto(campo.dateValue) != Fecha.texto(dia) { campo.dateValue = dia }
        campo.isEnabled = context.environment.isEnabled
        // Cifras de un mismo ancho: con las otras, junto a un 1 queda un espacio, «24- 12-2026».
        campo.font = .monospacedDigitSystemFont(ofSize: letra.pointSize, weight: .regular)
    }

    func sizeThatFits(_ propuesto: ProposedViewSize, nsView: NSDatePicker, context: Context) -> CGSize? {
        let suyo = nsView.intrinsicContentSize
        return CGSize(width: suyo.width, height: max(suyo.height, alto))
    }
}
