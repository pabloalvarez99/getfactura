import Apoyo
import Foundation
import Testing

@testable import Comun

/// El total nunca es de otro precio.
@MainActor
@Suite(.conTope) struct TotalTests {
    private func totales(_ total: String) -> Totales {
        Totales(
            moneda: "CLP", lineas: [], subtotal: total, descuentoGlobal: "0", neto: total, exento: "0",
            impuestos: [], total: total)
    }

    private func pedir(_ total: EstadoTotal, _ cual: String, tras puerta: Puerta) {
        let respuesta = totales(cual)
        total.pedir {
            await puerta.pasar()
            return respuesta
        } motivo: { _ in "" }
    }

    @Test func siLleganAlRevesQuedaElUltimo() async throws {
        let total = EstadoTotal()
        let (una, otra) = (Puerta(), Puerta())
        pedir(total, "1000", tras: una)
        let vieja = total.pidiendo
        try await una.alguienEspera()
        pedir(total, "2000", tras: otra)
        let nueva = total.pidiendo
        try await otra.alguienEspera()

        otra.abrir()
        await nueva?.value
        #expect(total.totales?.total == "2000")
        una.abrir()
        await vieja?.value
        #expect(total.totales?.total == "2000")
    }

    @Test func siDemoraNoSeVeElAnterior() async throws {
        let total = EstadoTotal(plazo: .zero)
        total.poner(totales("1000"))
        let puerta = Puerta()
        pedir(total, "2000", tras: puerta)
        try await puerta.alguienEspera()
        await total.demora?.value
        #expect(total.totales == nil && total.porQueNo == EstadoTotal.calculando)
        puerta.abrir()
        await total.pidiendo?.value
        #expect(total.totales?.total == "2000" && total.porQueNo == nil)
    }

    /// En lo normal el motor contesta antes del plazo: no se borra nada entremedio.
    @Test func siContestaLuegoNoParpadea() async throws {
        let total = EstadoTotal(plazo: .seconds(600))
        total.poner(totales("1000"))
        let puerta = Puerta()
        pedir(total, "2000", tras: puerta)
        let demora = total.demora
        try await puerta.alguienEspera()
        #expect(total.porQueNo == nil && total.totales != nil)
        puerta.abrir()
        await total.pidiendo?.value
        // Cortado: después no borra el total bueno.
        await demora?.value
        #expect(total.totales?.total == "2000" && total.porQueNo == nil)
    }

    @Test func siNoSePuedeDicePorQue() async throws {
        let base = try BaseDePrueba()
        let primero = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        await primero.iniciar()
        primero.escribir(descripcion: "Asesoría")
        #expect(primero.total.porQueNo == "Falta el precio.")
        // Más de lo que acepta el motor.
        primero.escribir(precio: "99.999.999.999")
        await primero.calculando?.value
        #expect(primero.totales == nil)
        #expect(primero.total.porQueNo?.hasPrefix("No se pudo calcular. El precio") == true)
        primero.escribir(precio: "1.000")
        await primero.calculando?.value
        #expect(primero.totales?.total == "1190" && primero.total.porQueNo == nil)
    }
}
