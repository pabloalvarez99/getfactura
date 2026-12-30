import Apoyo
import AppKit
import PDFKit
import Testing

@testable import Comun
@testable import Ventana

/// La vista previa muestra lo guardado, con los montos del motor, y reparte sin cortar.
@MainActor
@Suite(.conTope) struct PreviaTests {
    private let base: BaseDePrueba
    private let empresa: String
    private let cliente: Cliente
    private let carta = NSSize(width: 612, height: 792)

    init() async throws {
        base = try BaseDePrueba()
        empresa = try await base.conEmpresa()
        cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
    }

    private func documento(_ contenido: Contenido) async throws -> Documento {
        let borrador = try await base.puente.mandar(
            PedidoConClave<BorradorVisto>(empresa: empresa, borrador: contenido))
        return try await base.puente.documento(empresa: empresa, id: borrador.id)
    }

    @Test func diceLoMismoQueLaWeb() async throws {
        let harina = Item(
            descripcion: "Harina 25 kg", cantidad: "3", precioUnitario: "15990",
            descuento: Descuento(tipo: "porcentaje", valor: "10"), impuesto: "iva")
        let exento = Item(
            descripcion: "Servicio exento", cantidad: "1", precioUnitario: "20000",
            impuesto: "exento")
        let documento = try await self.documento(
            Contenido(
                clienteId: cliente.id, fecha: "2026-12-23", notas: "Primera.\n\nSegunda.",
                descuentoGlobal: "5", items: [harina, exento]))
        let hojas = Hojas(documento, papel: carta, enPantalla: true)
        // Los del ejemplo del contrato, sección 8.
        for texto in [
            Documento.aviso, Documento.marca, "Estado: Borrador · Fecha: 23-12-2026",
            "11.111.111-1", "Ejemplo SpA", "Diseño gráfico", "22.222.222-2", "Pasaje Falso 45",
            "3 × $15.990 · descuento 10 % −$4.797 · IVA 19 %", "$43.173",
            "1 × $20.000 · Exento", "Descuento global: 5 %", "Subtotal\n$63.173",
            "Descuento global\n−$3.159", "Neto\n$41.014", "Exento\n$19.000", "IVA 19 %\n$7.793",
            "Total\n$67.807", "Primera.", "Segunda.",
        ] {
            #expect(hojas.texto.contains(texto), "falta «\(texto)»")
        }
        for ajeno in ["folio", "timbre", "emitida", "electrónica"] {
            #expect(!hojas.texto.lowercased().contains(ajeno))
        }
        #expect(hojas.hojas.count == 1)
    }

    /// Lo de siempre: con IVA y sin descuento global.
    @Test func sinFilasQueSobran() async throws {
        let item = Item(
            descripcion: "Asesoría", cantidad: "1", precioUnitario: "50000", impuesto: "iva")
        let texto = Hojas(
            try await documento(Contenido(items: [item])), papel: carta, enPantalla: true).texto
        for parte in ["Neto\n$50.000", "IVA 19 %\n$9.500", "Total\n$59.500"] {
            #expect(texto.contains(parte), "falta «\(parte)»")
        }
        for parte in ["Exento", "Subtotal", "Descuento global"] {
            #expect(!texto.contains(parte), "sobra «\(parte)»")
        }
    }

    @Test func incompletoTambienSeVe() async throws {
        let texto = Hojas(try await documento(Contenido()), papel: carta, enPantalla: true).texto
        for parte in ["Fecha: sin fecha", "Sin cliente", "Sin ítems", "Total\n$0"] {
            #expect(texto.contains(parte), "falta «\(parte)»")
        }
    }

    /// En carta, de lado y en un papel muy chico.
    @Test(arguments: [
        NSSize(width: 612, height: 792), NSSize(width: 792, height: 612),
        NSSize(width: 298, height: 420),
    ])
    func sesentaItemsVanEnteros(papel: NSSize) async throws {
        let items = (1...60).map { numero in
            Item(
                descripcion: "Número \(numero). " + String(repeating: "largo ", count: numero % 30),
                cantidad: "1", precioUnitario: "1000", impuesto: "iva")
        }
        let notas = String(repeating: "W", count: 1000)
        let documento = try await self.documento(
            Contenido(clienteId: cliente.id, fecha: "2026-12-24", notas: notas, items: items))
        let vista = Hojas(documento, papel: papel, enPantalla: false)
        #expect(vista.hojas.count > 1)
        #expect(vista.hojas.allSatisfy { !$0.isEmpty })
        // Todo está, una vez y en orden.
        #expect(
            vista.hojas.flatMap { $0 }.map(\.bloque.texto) == documento.bloques.map(\.texto))
        for hoja in vista.hojas {
            var y = vista.desde
            for puesto in hoja {
                #expect(puesto.y >= y && puesto.y + puesto.alto <= vista.hasta)
                y = puesto.y + puesto.alto
            }
            // Un título no queda solo abajo.
            #expect(hoja.last?.bloque.conElSiguiente == false)
        }
    }

    /// Lo que dibuja en el PDF, con el borrador en cada estado como lo da el motor.
    @Test func cadaHojaDelPDFLlevaLaMarcaEnLosTresEstados() async throws {
        let items = (1...60).map {
            Item(descripcion: "Repuesto \($0)", cantidad: "1", precioUnitario: "1000", impuesto: "iva")
        }
        var documento = try await self.documento(
            Contenido(clienteId: cliente.id, fecha: "2026-12-24", items: items))
        for estado in EstadoDeBorrador.allCases {
            if estado != .borrador {
                let borrador = documento.borrador
                _ = try await base.puente.cambiarEstado(
                    empresa: empresa, id: borrador.id, a: estado, version: borrador.version)
                documento = try await base.puente.documento(empresa: empresa, id: borrador.id)
            }
            #expect(documento.borrador.estado == estado)
            let vista = Hojas(documento, papel: carta, enPantalla: false)
            let cuantas = vista.hojas.count
            #expect(cuantas > 1)
            for hoja in 1...cuantas {
                let pdf = PDFDocument(data: vista.dataWithPDF(inside: vista.rectForPage(hoja)))
                let texto = try #require(pdf?.page(at: 0)?.string)
                for parte in [Documento.aviso, Documento.marca, "Hoja \(hoja) de \(cuantas)"] {
                    #expect(texto.contains(parte), "\(estado.nombre), hoja \(hoja): falta «\(parte)»")
                }
            }
        }
    }

    /// El motor acepta saltos raros, que ocupan una línea igual que los de siempre.
    @Test func losSaltosRarosTambienSeReparten() async throws {
        let raro = "\u{2028}"
        let item = Item(
            descripcion: "Pan" + String(repeating: raro, count: 150) + "amasado", cantidad: "1",
            precioUnitario: "1000", impuesto: "iva")
        let documento = try await self.documento(
            Contenido(notas: (1...200).map { "n\($0)" }.joined(separator: raro), items: [item]))
        let vista = Hojas(documento, papel: carta, enPantalla: false)
        #expect(vista.hojas.count > 2)
        #expect(vista.hojas.joined().allSatisfy { $0.y + $0.alto <= vista.hasta })
        #expect(vista.texto.contains("n200"))
    }

    @Test func primeroSeGuardaYSeVeLoGuardado() async throws {
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.ir(a: .nuevo)
        let editor = try #require(app.editor)
        // Vacío no hay nada que ver, y dice por qué.
        await app.verPrevia()
        #expect(app.previa == nil)
        editor.escribir(0, .descripcion, "Asesoría")
        editor.escribir(0, .precio, "1.5")
        await app.verPrevia()
        #expect(app.previa == nil)
        #expect(editor.error(0, .precio) != nil)

        editor.escribir(0, .precio, "50.000")
        await app.verPrevia()
        #expect(!editor.sinGuardar)
        #expect(app.previa?.borrador == editor.visto)
        #expect(app.previa?.borrador.totales.total == "59500")
    }

    @Test func seImprimeLoGuardado() async throws {
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        let impresos = Caja<[Documento]>([])
        app.alImprimir = { impresos.valor.append($0) }
        await app.iniciar()
        #expect(!app.sePuedeImprimir)
        app.ir(a: .nuevo)
        let editor = try #require(app.editor)
        editor.escribir(0, .descripcion, "Asesoría")
        editor.escribir(0, .precio, "1.5")
        await app.imprimir()
        #expect(impresos.valor.isEmpty)

        editor.escribir(0, .precio, "50.000")
        await app.imprimir()
        #expect(impresos.valor.map(\.borrador) == [editor.visto])
        #expect(impresos.valor.first?.borrador.totales.total == "59500")
        #expect(app.previa == nil)

        await app.verPrevia()
        await app.imprimir()
        #expect(impresos.valor.count == 2 && impresos.valor.last == app.previa)
    }
}
