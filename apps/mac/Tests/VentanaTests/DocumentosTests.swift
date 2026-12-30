import AppKit
import Apoyo
import Foundation
import PDFKit
import Testing

@testable import Comun
@testable import Ventana

/// Hacer documentos de prueba, con el motor de verdad y un llavero en memoria.
@MainActor
@Suite(.conTope) struct DocumentosTests {
    private let base: BaseDePrueba
    private let llavero = LlaveroEnMemoria()
    private let prueba: EstadoPrueba
    private let empresa: String
    private var puente: Puente { prueba.puente }

    init() async throws {
        base = try BaseDePrueba()
        prueba = EstadoPrueba(ruta: base.ruta, llavero: llavero)
        await prueba.iniciar()
        await prueba.app.abriendo?.value
        empresa = try #require(prueba.app.empresa).id
    }

    private func hoja() async throws -> EstadoHacer {
        if prueba.documento != nil { prueba.cerrarHoja() }
        await prueba.pedirDocumento()
        guard case .hacer(let estado) = prueba.hoja else {
            throw NuncaPaso(description: "No se abrió la hoja: \(prueba.app.falla?.motivo ?? "")")
        }
        return estado
    }

    private func hechos() async throws -> [DocumentoHecho] {
        try await puente.documentos(empresa: empresa, pagina: 1).datos
    }

    @Test func nadaVieneElegido() async throws {
        let estado = try await hoja()
        #expect(estado.elegida == nil)
        #expect(!estado.sePuede)
        await estado.hacer()
        #expect(try await hechos().isEmpty)
    }

    @Test func dosToquesHacenUnaFactura() async throws {
        let estado = try await hoja()
        estado.elegir(0)
        await estado.calculando?.value
        #expect(estado.total == "178500")
        async let uno: Void = estado.hacer()
        async let otro: Void = estado.hacer()
        _ = await (uno, otro)
        // Se abre solo, con el PDF a la vista.
        let ficha = try #require(prueba.documento)
        await ficha.cargando?.value
        #expect(ficha.fallaDelPdf == nil)
        #expect(ficha.pdf?.contenido.starts(with: Data("%PDF-".utf8)) == true)
        let hecho = try #require(prueba.hecho)
        #expect(hecho.titulo == "Factura N° 1")
        #expect(hecho.total == "178500")
        #expect(try await hechos() == [hecho])

        prueba.cerrarHoja()
        #expect(prueba.hoja == nil)
        // Si se pide otra vez del mismo borrador, se avisa.
        let otra = try await hoja()
        #expect(otra.anterior == hecho)
    }

    /// Los precios de la boleta llevan IVA y los del borrador no: el total que se vio es el que queda.
    @Test func laBoletaQuedaConElTotalQueSeVio() async throws {
        let editor = try #require(prueba.app.editor)
        editor.escribir(0, .precio, "14.993")
        editor.escribir(0, .cantidad, "3")
        let estado = try await hoja()
        estado.elegir(2)
        await estado.calculando?.value
        #expect(estado.problema == nil)
        let visto = try #require(estado.total)
        // 14.993 más IVA es 17.841,67: cada una se cobra a 17.842.
        #expect(visto == "53526")
        #expect(estado.cambio == "El borrador decía $53.525. La boleta queda en $53.526.")
        estado.elegir(0)
        await estado.calculando?.value
        #expect(estado.cambio == nil)
        estado.elegir(2)
        await estado.calculando?.value
        await estado.hacer()
        #expect(prueba.hecho?.tipo == .boleta)
        #expect(prueba.hecho?.total == visto)
    }

    /// Con todo exento se llega a los dos tipos que faltaban.
    @Test(arguments: [(0, TipoDeDocumento.facturaExenta), (2, .boletaExenta)])
    func unBorradorExentoLlegaALosExentos(cual: Int, tipo: TipoDeDocumento) async throws {
        #expect(prueba.app.exento == false)
        prueba.app.cambiarExento()
        #expect(prueba.app.exento == true)
        let hecho = try await hacer(cual)
        #expect(hecho.tipo == tipo)
        #expect(hecho.total == "150000" && hecho.exento == "150000" && hecho.iva == "0")
        // Su nota también es exenta.
        let anula = try await nota(0)
        await anula.hacer()
        #expect(prueba.hecho?.tipo == .notaDeCredito && prueba.hecho?.total == "150000")
    }

    @Test func laFacturaPideClienteYLaBoletaNo() async throws {
        prueba.app.hacer(.nuevo)
        let editor = try #require(prueba.app.editor)
        editor.escribir(0, .descripcion, "Pan")
        editor.escribir(0, .precio, "1.000")
        let estado = try await hoja()
        estado.elegir(1)
        await estado.calculando?.value
        #expect(estado.problema?.contains("cliente") == true)
        #expect(!estado.sePuede)
        estado.elegir(2)
        await estado.calculando?.value
        #expect(estado.sePuede)
        await estado.hacer()
        #expect(prueba.hecho?.total == "1190")
    }

    /// Quedó hecho y la respuesta se perdió: solo se puede revisar, y sale ese mismo.
    @Test func siNoSeSabeSoloSeRevisa() async throws {
        let estado = try await hoja()
        estado.elegir(0)
        await estado.calculando?.value
        await puente.fallarAlResponder(ErrorPuente(code: "sin_terminar", message: "Falta terminar."))
        await estado.hacer()
        #expect(estado.emision.sinSaber)
        #expect(!estado.sePuede)
        estado.elegir(1)
        #expect(estado.elegida == 0)

        // Cerrar no lo olvida: al pedir otro, se vuelve a este.
        prueba.cerrarHoja()
        #expect(prueba.hoja == nil)
        #expect(try await hoja() === estado)
        await estado.emision.revisar()
        #expect(prueba.hecho?.folio == 1)
        #expect(try await hechos().count == 1)
    }

    /// Se corta antes de llegar al motor, y al revisar ya se sabe que no quedó.
    @Test func siAlRevisarNoHabiaQuedadoSeSueltaLaHoja() async throws {
        _ = try await hacer(0)
        let estado = try await hoja()
        estado.elegir(0)
        await estado.calculando?.value
        prueba.antesDeMandar = { [puente] in await puente.cerrar() }
        await estado.hacer()
        #expect(estado.emision.sinSaber)
        prueba.antesDeMandar = {}
        prueba.cerrarHoja()
        // Vuelve en pausa: el motor mira primero la clave, y con esa no hay nada.
        try FileManager.default.removeItem(atPath: base.ruta + ".testigo")
        try await puente.abrir(base.ruta)
        #expect(try await hoja() === estado)
        await estado.emision.revisar()
        guard case .noSeHizo = estado.emision.paso else {
            Issue.record("Quedó en \(estado.emision.paso).")
            return
        }
        prueba.cerrarHoja()

        prueba.resolverPausa()
        guard case .pausa(let pausa) = prueba.hoja else {
            Issue.record("No se abrió la pausa.")
            return
        }
        pausa.escribir(0, "1")
        pausa.escribir(1, "0")
        await pausa.seguir()
        await pausa.seguir()
        #expect(prueba.pausa == nil, "\(pausa.falla ?? "")")
        #expect(try await hoja() !== estado, "la de antes ya no vuelve")
        #expect(try await hechos().count == 1)
    }

    @Test func unRechazoNoDejaNadaYSePuedeCorregir() async throws {
        let estado = try await hoja()
        await estado.emision.hacer {
            DocumentoNuevo(tipo: .factura, fecha: Fecha.hoy(), clienteId: nil, formaDePago: .contado, items: [])
        }
        guard case .noSeHizo = estado.emision.paso else {
            Issue.record("Quedó en \(estado.emision.paso).")
            return
        }
        #expect(try await hechos().isEmpty)
        estado.elegir(0)
        #expect(estado.emision.paso == .lista)
    }

    // MARK: la app se cierra sin saber si quedó

    private var anotado: String { base.ruta + ".emitir" }
    private var hayAnotado: Bool { FileManager.default.fileExists(atPath: anotado) }

    /// Otra vez desde cero, como al abrir la app.
    private func reabrir() async -> EstadoPrueba {
        await puente.cerrar()
        let otra = EstadoPrueba(ruta: base.ruta, llavero: llavero)
        await otra.iniciar()
        return otra
    }

    private func porRevisar(_ prueba: EstadoPrueba) throws -> EstadoRevisar {
        guard case .revisar(let estado) = prueba.hoja else {
            throw NuncaPaso(description: "No se ofreció revisar: \(prueba.resumen)")
        }
        return estado
    }

    @Test func elPedidoSeAnotaAntesDeMandarloYSeBorraConLaRespuesta() async throws {
        let permisos = Caja<Int?>(nil)
        let texto = Caja("")
        prueba.antesDeMandar = { [anotado] in
            let datos = try? FileManager.default.attributesOfItem(atPath: anotado)
            permisos.valor = datos?[.posixPermissions] as? Int
            texto.valor = (try? String(contentsOfFile: anotado, encoding: .utf8)) ?? ""
        }
        _ = try await hacer(0)
        #expect(permisos.valor == 0o600)
        let lineas = texto.valor.split(separator: "\n")
        #expect(PedidoConClave<DocumentoHecho>(anotado: String(lineas.first ?? ""))?.tipo == .factura)
        #expect(lineas.last == "178500")
        #expect(!hayAnotado)
    }

    /// Murió antes de que el motor lo recibiera.
    @Test func siNoAlcanzoALlegarSeHaceUnoAlRevisar() async throws {
        let estado = try await hoja()
        estado.elegir(0)
        await estado.calculando?.value
        prueba.antesDeMandar = { [puente] in await puente.cerrar() }
        await estado.hacer()
        #expect(hayAnotado)

        let otra = await reabrir()
        let revisar = try porRevisar(otra)
        // Se puede hacer recién ahora: se ve cuál es.
        #expect(
            revisar.cual == "Es una factura de prueba, con fecha \(Fecha.mostrar(estado.fecha)) y total $178.500.")
        // Cancelar no lo olvida: es lo primero que sale al querer hacer otro.
        otra.cerrarHoja()
        #expect(hayAnotado)
        let borrador = estado.documento.borrador.id
        otra.app.hacer(.borrador(borrador))
        await otra.app.abriendo?.value
        await otra.pedirDocumento()
        #expect(try porRevisar(otra) === revisar)
        await revisar.emision?.revisar()
        #expect(otra.hecho?.folio == 1)
        #expect(try await otra.puente.documentos(empresa: empresa, pagina: 1).datos.count == 1)
        #expect(!hayAnotado)
    }

    /// La nota quedó y la respuesta se perdió: al volver sale esa misma, y no otra rebaja.
    @Test func unaNotaQueYaQuedoNoSeRepite() async throws {
        _ = try await hacer(0)
        let menos = try await nota(2, monto: "10.000")
        await puente.fallarAlResponder(ErrorPuente(code: "sin_terminar", message: "Falta terminar."))
        await menos.hacer()
        #expect(menos.emision.sinSaber && hayAnotado)

        let otra = await reabrir()
        let revisar = try porRevisar(otra)
        #expect(revisar.cual.contains("total $11.900"))
        await revisar.emision?.revisar()
        #expect(otra.hecho?.tipo == .notaDeCredito && otra.hecho?.total == "11900")
        #expect(try await otra.puente.documentos(empresa: empresa, pagina: 1).datos.count == 2)
        #expect(!hayAnotado)
    }

    @Test(arguments: ["", "{\"accion\":\"emi", "{\"accion\":\"empezar\",\"datos\":{}}"])
    func loAnotadoYDanadoSeDiceYNoSeBorra(texto: String) async throws {
        let borrador = try #require(prueba.app.editor?.visto).id
        try Data(texto.utf8).write(to: URL(filePath: anotado))
        let otra = await reabrir()
        let revisar = try porRevisar(otra)
        #expect(revisar.emision == nil)
        otra.cerrarHoja()
        #expect(hayAnotado)
        otra.app.hacer(.borrador(borrador))
        await otra.app.abriendo?.value
        await otra.pedirDocumento()
        #expect(try porRevisar(otra) === revisar, "antes de hacer otro hay que decidir")

        revisar.yaLoMire()
        #expect(otra.hoja == nil && !hayAnotado)
        let nombres = try FileManager.default.contentsOfDirectory(
            atPath: base.carpeta.path(percentEncoded: false))
        let aparte = try #require(nombres.first { $0.contains(".emitir-que-no-se-leyo-") })
        #expect(try String(contentsOf: base.carpeta.appending(path: aparte), encoding: .utf8) == texto)
        await otra.pedirDocumento()
        guard case .hacer = otra.hoja else {
            Issue.record("Ya se puede hacer otro: \(otra.resumen)")
            return
        }
    }

    /// El documento quedó, y lo anotado no se deja borrar: el siguiente dice esa causa.
    @Test func siNoSePuedeBorrarLoAnotadoSeDiceEso() async throws {
        let archivos = FileManager.default
        prueba.antesDeMandar = { [anotado] in
            try? FileManager.default.setAttributes([.immutable: true], ofItemAtPath: anotado)
        }
        _ = try await hacer(0)
        prueba.antesDeMandar = {}
        #expect(hayAnotado)
        let estado = try await hoja()
        estado.elegir(0)
        await estado.calculando?.value
        await estado.hacer()
        guard case .noSeHizo(let motivo) = estado.emision.paso else {
            Issue.record("Quedó en \(estado.emision.paso).")
            return
        }
        #expect(motivo.contains("no se pudo borrar") && !motivo.contains("espacio"))
        #expect(try await hechos().count == 1)

        // Arreglado eso, sigue sin reabrir la ventana.
        try archivos.setAttributes([.immutable: false], ofItemAtPath: anotado)
        estado.emision.corregir()
        await estado.hacer()
        #expect(try await hechos().count == 2)
        #expect(!hayAnotado)
    }

    @Test func siNoSePuedeAnotarNoSeManda() async throws {
        // Una carpeta con ese nombre: ahí no se puede escribir.
        try FileManager.default.createDirectory(
            atPath: anotado + "-nuevo", withIntermediateDirectories: false)
        let estado = try await hoja()
        estado.elegir(0)
        await estado.calculando?.value
        await estado.hacer()
        guard case .noSeHizo = estado.emision.paso else {
            Issue.record("Quedó en \(estado.emision.paso).")
            return
        }
        #expect(try await hechos().isEmpty)
        #expect(!hayAnotado)
    }

    // MARK: ficha, lista y notas

    /// Hace uno desde el borrador abierto y deja su ficha a la vista.
    private func hacer(_ cual: Int) async throws -> DocumentoHecho {
        let estado = try await hoja()
        estado.elegir(cual)
        await estado.calculando?.value
        await estado.hacer()
        return try #require(prueba.hecho, "\(estado.emision.paso)")
    }

    private func nota(_ cual: Int, monto: String? = nil, exento: String? = nil) async throws -> EstadoNota {
        await prueba.documento?.cargando?.value
        prueba.hacerNota()
        guard case .nota(let estado) = prueba.hoja else {
            throw NuncaPaso(description: "No se abrió la nota.")
        }
        estado.elegir(cual)
        if let monto { estado.escribir(monto: monto) }
        if let exento { estado.escribir(exento: exento) }
        estado.escribir(razon: "Se devolvió")
        await estado.calculando?.value
        return estado
    }

    @Test func seGuardanElPdfYElXmlTalComoSalieron() async throws {
        let hecho = try await hacer(0)
        let ficha = try #require(prueba.documento)
        await ficha.cargando?.value
        let elegidos = Caja<[ArchivoDelDocumento]>([])
        prueba.alElegirDonde = { _, archivo in elegidos.valor.append(archivo) }
        prueba.guardarPdf()
        await prueba.guardarXml()
        #expect(elegidos.valor.count == 2)
        #expect(elegidos.valor.last == (try await puente.xml(empresa: empresa, id: hecho.id)))
        let xml = try #require(elegidos.valor.last)
        let lugar = base.carpeta.appending(path: xml.nombre)
        ficha.guardar(xml, en: lugar)
        #expect(try Data(contentsOf: lugar) == xml.contenido)
        #expect(ficha.guardado?.contains(xml.nombre) == true)

        ficha.guardar(xml, en: base.carpeta.appending(path: "no-existe/uno.xml"))
        #expect(ficha.falla != nil)
        #expect(ficha.guardado == nil)
    }

    /// Si no se ve el PDF, se sigue diciendo después de guardar, y queda «Reintentar».
    @Test func guardarNoBorraLaFallaDelPdf() async throws {
        let hecho = try await hacer(0)
        let xml = try await puente.xml(empresa: empresa, id: hecho.id)
        var perdido = hecho
        perdido.id = "no-existe"
        let ficha = EstadoDocumento(documento: perdido, puente: puente, empresa: empresa)
        await ficha.cargando?.value
        #expect(ficha.fallaDelPdf != nil)
        #expect(ficha.hojas == nil)
        ficha.guardar(xml, en: base.carpeta.appending(path: xml.nombre))
        #expect(ficha.guardado != nil)
        #expect(ficha.falla == nil)
        #expect(ficha.fallaDelPdf != nil)
    }

    /// De la factura, de la boleta, y de la nota que anuló: cada una exige los mismos montos.
    @Test(arguments: [0, 2]) func seAnulaYSeAnulaLaNota(cual: Int) async throws {
        let editor = try #require(prueba.app.editor)
        editor.escribir(0, .precio, "14.993")
        editor.escribir(0, .cantidad, "3")
        let hecho = try await hacer(cual)
        let anula = try await nota(0)
        #expect(anula.tipo == .notaDeCredito)
        #expect(anula.sePuede)
        await anula.hacer()
        #expect(anula.emision.paso == .lista)
        let credito = try #require(prueba.hecho)
        #expect(credito.tipo == .notaDeCredito)
        #expect(credito.total == hecho.total)
        #expect(try await puente.hecho(empresa: empresa, id: hecho.id).anuladoPor?.folio == credito.folio)
        let xml = try await puente.xml(empresa: empresa, id: credito.id).contenido
        #expect(xml.range(of: Data("Anula \(cual == 0 ? "factura" : "boleta") N".utf8)) != nil)

        let otra = try await nota(0)
        #expect(otra.opciones == [.anular])
        #expect(otra.tipo == .notaDeDebito)
        await otra.hacer()
        #expect(otra.emision.paso == .lista)
        #expect(prueba.hecho?.tipo == .notaDeDebito)
    }

    @Test func seRebajaSeCobraYSeCorrigeUnTexto() async throws {
        let hecho = try await hacer(0)
        func volver() { prueba.cerrarHoja(); prueba.ver(hecho) }

        let menos = try await nota(2, monto: "10.000")
        #expect(menos.total == "11900")
        await menos.hacer()
        #expect(prueba.hecho?.total == "11900")
        #expect(prueba.hecho?.tipo == .notaDeCredito)
        volver()
        let mas = try await nota(3, monto: "1.000")
        await mas.hacer()
        #expect(prueba.hecho?.total == "1190")
        #expect(prueba.hecho?.tipo == .notaDeDebito)
        volver()
        let texto = try await nota(1)
        #expect(texto.total == "0")
        await texto.hacer()
        #expect(prueba.hecho?.total == "0")
        volver()

        // Más de lo que queda: el motor no la hace y se puede corregir.
        let mucho = try await nota(2, monto: "900.000")
        await mucho.hacer()
        guard case .noSeHizo = mucho.emision.paso else {
            Issue.record("Quedó en \(mucho.emision.paso).")
            return
        }
        mucho.escribir(monto: "0")
        #expect(mucho.problemaDelMonto != nil)
        #expect(!mucho.sePuede)
        #expect(try await hechos().count == 4)
    }

    /// Factura y boleta de $100 más IVA y $9.000 exento. También si ya la anularon y volvió a deberse.
    @Test(arguments: [0, 2], [false, true])
    func conAfectoYExentoQuedaEnCero(cual: Int, anulada: Bool) async throws {
        let editor = try #require(prueba.app.editor)
        editor.escribir(0, .precio, "100")
        let otra = try #require(editor.agregarLinea())
        editor.escribir(1, .descripcion, "Libro inventado")
        editor.escribir(1, .cantidad, "1")
        editor.escribir(1, .precio, "9.000")
        editor.marcar(exento: true, en: otra)
        let hecho = try await hacer(cual)
        #expect(hecho.total == "9119")
        #expect(hecho.exento == "9000")
        if anulada {
            for _ in 1...2 {
                let anula = try await nota(0)
                await anula.hacer()
                #expect(anula.emision.paso == .lista)
            }
            prueba.cerrarHoja()
            prueba.ver(hecho)
        }

        let todo = cual == 0 ? "100" : "119"
        let estado = try await nota(anulada ? 1 : 2, monto: "0", exento: "")
        #expect(estado.eleccion == .rebajar)
        #expect(estado.hayDeLosDos)
        #expect(estado.problemaDelMonto != nil)
        // Con uno basta, cualquiera de los dos.
        estado.escribir(exento: "9.000")
        await estado.calculando?.value
        #expect(estado.problemaDelMonto == nil)
        #expect(estado.total == "9000")
        estado.escribir(exento: "")
        estado.escribir(monto: todo)
        await estado.calculando?.value
        #expect(estado.total == "119")
        // Uno mal escrito no se calla aunque el otro esté bien.
        estado.escribir(exento: "nueve")
        #expect(estado.problemaDelExento != nil)
        #expect(!estado.sePuede)

        estado.escribir(exento: "9.000")
        await estado.calculando?.value
        #expect(estado.total == "9119")
        await estado.hacer()
        #expect(estado.emision.paso == .lista)
        let credito = try #require(prueba.hecho)
        #expect(credito.tipo == .notaDeCredito)
        #expect(credito.total == "9119")
        #expect(credito.exento == "9000")

        // Quedó en cero: ni un peso más, de ninguno de los dos.
        for (monto, exento) in [("1", ""), ("", "1")] {
            prueba.cerrarHoja()
            prueba.ver(hecho)
            let sobra = try await nota(anulada ? 1 : 2, monto: monto, exento: exento)
            await sobra.hacer()
            guard case .noSeHizo = sobra.emision.paso else {
                Issue.record("Quedó en \(sobra.emision.paso).")
                return
            }
            prueba.cerrarHoja()
        }
    }

    /// La nota que lo anuló después se anuló, o se rebajó: se debe otra vez, y solo se corrige.
    @Test(arguments: [false, true]) func siVuelveADeberseSoloSeCorrige(rebajada: Bool) async throws {
        let factura = try await hacer(0)
        let anula = try await nota(0)
        await anula.hacer()
        let credito = try #require(prueba.hecho)
        #expect(credito.tipo == .notaDeCredito)

        // Con la nota entera no hay nada que hacerle.
        prueba.cerrarHoja()
        prueba.ver(factura)
        await prueba.documento?.cargando?.value
        #expect(prueba.documento?.sePuedeCorregir == false)
        prueba.hacerNota()
        #expect(prueba.documento != nil)

        prueba.cerrarHoja()
        prueba.ver(credito)
        if rebajada {
            // La pantalla no la ofrece; otra copia de los datos o la API, sí.
            let rut = try #require(factura.cliente?.identificador)
            let cliente = try #require(
                try await puente.clientes(empresa: empresa, buscar: rut, pagina: 1).datos.first)
            let emision = Emision(prueba: prueba, empresa: empresa)
            await emision.hacer {
                DocumentoNuevo(
                    tipo: .notaDeDebito, fecha: Fecha.hoy(), clienteId: cliente.id,
                    items: [
                        Item(descripcion: "Rebaja", cantidad: "1", precioUnitario: "10000", impuesto: Item.conIva)
                    ],
                    corrige: Corrige(documentoId: credito.id, correccion: .montos, razon: "Era menos"))
            }
            #expect(emision.paso == .lista)
        } else {
            let otra = try await nota(0)
            await otra.hacer()
        }
        #expect(prueba.hecho?.tipo == .notaDeDebito)

        prueba.cerrarHoja()
        prueba.ver(factura)
        await prueba.documento?.cargando?.value
        let ahora = try #require(prueba.documento?.documento)
        #expect(ahora.anuladoPor?.anulada == !rebajada)
        #expect(ahora.anuladoPor?.rebajada == rebajada)
        #expect(ahora.soloSeCorrige)
        #expect(prueba.documento?.sePuedeCorregir == true)

        // Más de lo que se debe: queda el mensaje del motor, que dice cuánto cabe.
        let estado = try await nota(1, monto: "900.000")
        #expect(estado.opciones == [.texto, .rebajar, .cobrar])
        await estado.hacer()
        guard case .noSeHizo(let motivo) = estado.emision.paso else {
            Issue.record("Quedó en \(estado.emision.paso).")
            return
        }
        #expect(motivo.contains("por monto de $ \(rebajada ? "11.900" : "178.500")"))
        estado.escribir(monto: "10.000")
        await estado.calculando?.value
        await estado.hacer()
        #expect(prueba.hecho?.tipo == .notaDeCredito)
        #expect(prueba.hecho?.total == "11900")
    }

    @Test func laNotaPideUnaRazon() async throws {
        _ = try await hacer(0)
        let estado = try await nota(0)
        estado.escribir(razon: "  ")
        #expect(!estado.sePuede)
    }

    @Test func laListaSeRecorreYSeVuelveAElla() async throws {
        let hecho = try await hacer(0)
        prueba.cerrarHoja()
        prueba.verDocumentos()
        guard case .lista(let lista) = prueba.hoja else {
            Issue.record("No se abrió la lista.")
            return
        }
        await lista.pidiendo?.value
        lista.mover(1)
        #expect(lista.elDeEnter == hecho)
        prueba.ver(hecho)
        let anula = try await nota(0)
        await anula.hacer()
        // La ficha es la de la nota; debajo, la lista ya la trae.
        #expect(prueba.documento?.documento.tipo == .notaDeCredito)
        prueba.cerrarHoja()
        await lista.pidiendo?.value
        #expect(lista.datos.count == 2)
        #expect(lista.datos.last?.anulacion != nil)
        prueba.cerrarHoja()
        #expect(prueba.hoja == nil)
    }

    @Test func seDiceQuePasoConLaNotaQueAnulo() throws {
        func leer(anulada: Bool, rebajada: Bool) throws -> DocumentoHecho {
            let texto = """
                {"id": "f", "tipo": 33, "folio": 1, "aviso": "", "moneda": "CLP", "neto": "100", "exento": "0",
                "iva": "19", "total": "119", "anulado_por": {"tipo": 61, "folio": 1,
                "anulada": \(anulada), "rebajada": \(rebajada)}}
                """
            return try JSONDecoder().decode(DocumentoHecho.self, from: Data(texto.utf8))
        }
        let anulada = try leer(anulada: false, rebajada: false)
        #expect(anulada.anulacion == "Anulada por la Nota de crédito N° 1.")
        #expect(!anulada.sigueEnPie && !anulada.llevaNota)
        let deNuevo = try leer(anulada: true, rebajada: false)
        #expect(deNuevo.anulacion == "Anulada por la Nota de crédito N° 1, que después se anuló.")
        #expect(deNuevo.sigueEnPie && deNuevo.llevaNota)
        let enParte = try leer(anulada: false, rebajada: true)
        #expect(enParte.anulacion == "Anulada por la Nota de crédito N° 1, que después se rebajó.")
        #expect(enParte.sigueEnPie && enParte.llevaNota)
    }

    // MARK: el PDF a la vista

    @Test func elPdfSeDibujaYCreceConLaVentana() async throws {
        _ = try await hacer(0)
        let ficha = try #require(prueba.documento)
        await ficha.cargando?.value
        let hojas = HojasDelPdf(try #require(ficha.hojas), nombre: "PDF")
        hojas.ajustar(ancho: 600)
        let chica = try #require(hojas.marcos.first)
        #expect(pareceEscrita(tinta(en: hojas, chica)))
        hojas.ajustar(ancho: 1200)
        let grande = try #require(hojas.marcos.first)
        #expect(grande.width > 1.9 * chica.width && hojas.frame.height >= grande.maxY)
        #expect(pareceEscrita(tinta(en: hojas, grande)))
        #expect((hojas.accessibilityValue() as? String)?.isEmpty == false)
    }

    /// Así falla la prueba de arriba, y el recorrido, si la zona sale en blanco.
    @Test func unaHojaEnBlancoSeNota() throws {
        let vacia = PDFDocument()
        vacia.insert(PDFPage(), at: 0)
        let hojas = HojasDelPdf(vacia, nombre: "PDF")
        hojas.ajustar(ancho: 600)
        #expect(!pareceEscrita(tinta(en: hojas, try #require(hojas.marcos.first))))
    }

    // MARK: la pausa

    /// Sin su testigo, la base puede ser una copia vieja.
    private func abrirSinTestigo() async throws -> EstadoPrueba {
        await puente.cerrar()
        try FileManager.default.removeItem(atPath: base.ruta + ".testigo")
        let otra = EstadoPrueba(ruta: base.ruta, llavero: llavero)
        await otra.iniciar()
        return otra
    }

    @Test func elEnterQueSeRepiteNoDecide() throws {
        func enter(repetido: Bool) throws -> NSEvent {
            try #require(
                NSEvent.keyEvent(
                    with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
                    context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: repetido,
                    keyCode: 36))
        }
        #expect(esRepeticion(try enter(repetido: true)))
        #expect(!esRepeticion(try enter(repetido: false)))
        #expect(!esRepeticion(nil))
    }

    @Test func enPausaSePreguntaSeMuestraYSeConfirma() async throws {
        _ = try await hacer(0)
        let otra = try await abrirSinTestigo()
        #expect(otra.paso == .listo)
        #expect(otra.pausa != nil)
        guard case .pausa(let estado) = otra.hoja else {
            Issue.record("No se mostró la pausa.")
            return
        }
        #expect(estado.campos.map(\.conocido.tipo) == [.factura, .boleta])
        #expect(estado.campos.map(\.conocido.folio) == [1, 0])
        #expect(!estado.sePuede)

        // «Ahora no» deja ver lo que hay, y pedir una nota no hace nada.
        otra.cerrarHoja()
        otra.verDocumentos()
        guard case .lista(let lista) = otra.hoja else {
            Issue.record("En pausa se puede ver la lista.")
            return
        }
        await lista.pidiendo?.value
        otra.ver(try #require(lista.datos.first))
        otra.hacerNota()
        #expect(otra.documento != nil)
        otra.cerrarHoja()
        otra.cerrarHoja()
        otra.resolverPausa()
        guard case .pausa(let estado) = otra.hoja else {
            Issue.record("No se volvió a la pausa.")
            return
        }

        // Enter pasa de un folio al otro, y del último ya no.
        #expect(estado.siguiente(a: 0) == 1)
        #expect(estado.siguiente(a: 1) == nil)
        // Menos de lo que se sabe: lo dice y no sigue.
        estado.escribir(0, "0")
        estado.escribir(1, "0")
        await estado.seguir()
        #expect(estado.falla != nil)
        #expect(estado.paso == .preguntando)

        estado.escribir(0, "5")
        await estado.seguir()
        guard case .porConfirmar(let saltos) = estado.paso else {
            Issue.record("Quedó en \(estado.paso): \(estado.falla ?? "")")
            return
        }
        #expect(saltos.map(\.texto) == ["Factura: del 2 al 5"])
        #expect(estado.siguiente(a: 0) == nil)
        // Un segundo golpe, apenas aparece la lista, no confirma.
        #expect(!estado.sePuede)
        await estado.seguir()
        #expect(estado.paso == .porConfirmar(saltos))
        #expect(otra.pausa != nil)
        #expect(estado.viendo == saltos)
        #expect(estado.resumen == "Se saltan 4 folios.")
        // «Volver» deja lo escrito, y hay que verlo de nuevo.
        estado.volver()
        #expect(estado.paso == .preguntando && estado.viendo == nil && estado.resumen == nil)
        #expect(estado.campos[0].texto == "5")
        estado.escribir(0, "3")
        #expect(estado.paso == .preguntando)
        await estado.seguir()
        #expect(!estado.sePuede, "la lista es otra: se lee de nuevo")
        await estado.dejarLeer()
        #expect(estado.sePuede)
        await estado.seguir()
        #expect(otra.pausa == nil)
        #expect(otra.hoja == nil)

        // El que sigue parte después de lo saltado.
        let borrador = try #require(prueba.hecho?.borradorId)
        otra.app.hacer(.borrador(borrador))
        await otra.app.abriendo?.value
        await otra.pedirDocumento()
        guard case .hacer(let nueva) = otra.hoja else {
            Issue.record("No se abrió la hoja.")
            return
        }
        nueva.elegir(0)
        await nueva.calculando?.value
        await nueva.hacer()
        #expect(otra.hecho?.folio == 4)
    }

    /// Quedó, y lo que sigue no se pudo leer: ni pegada en «Revisando…» ni pidiendo los folios otra vez.
    @Test func siTrasReanudarNoSeLeeSePuedeReintentar() async throws {
        _ = try await hacer(0)
        let otra = try await abrirSinTestigo()
        guard case .pausa(let estado) = otra.hoja else {
            Issue.record("No se mostró la pausa.")
            return
        }
        estado.escribir(0, "1")
        estado.escribir(1, "0")
        await estado.seguir()
        await estado.dejarLeer()
        let leer = otra.leerFolios
        otra.leerFolios = { _ in throw ErrorPuente.interno }
        await estado.seguir()
        #expect(estado.paso == .porMirar)
        #expect(estado.falla != nil && estado.sePuede && !estado.trabajando)
        await estado.seguir()
        #expect(estado.paso == .porMirar, "sigue sin leerse")

        otra.leerFolios = leer
        await estado.seguir()
        #expect(otra.pausa == nil && otra.hoja == nil)
    }

    /// Cerró la hoja sin poder leer y volvió a entrar: el motor dice que ya no hay pausa.
    @Test func siYaNoHabiaPausaSeSale() async throws {
        _ = try await hacer(0)
        let otra = try await abrirSinTestigo()
        guard case .pausa(let estado) = otra.hoja else {
            Issue.record("No se mostró la pausa.")
            return
        }
        estado.escribir(0, "1")
        estado.escribir(1, "0")
        await estado.seguir()
        await estado.dejarLeer()
        let leer = otra.leerFolios
        otra.leerFolios = { _ in throw ErrorPuente.interno }
        await estado.seguir()
        otra.cerrarHoja()
        otra.leerFolios = leer
        otra.resolverPausa()
        guard case .pausa(let nueva) = otra.hoja else {
            Issue.record("No volvió a la pausa.")
            return
        }
        nueva.escribir(0, "1")
        nueva.escribir(1, "0")
        await nueva.seguir()
        #expect(otra.pausa == nil && otra.hoja == nil)
    }

    @Test func siNoSePuedeMirarSiYaSalioOtroSeDice() async throws {
        _ = try await hacer(0)
        prueba.leerUltimos = { _ in throw ErrorPuente.interno }
        let estado = try await hoja()
        #expect(estado.anterior == nil)
        #expect(estado.noSeReviso == ErrorPuente.interno.message)
    }

    @Test func enPausaHacerUnoLlevaAResolverla() async throws {
        let borrador = try await hacer(0).borradorId
        let otra = try await abrirSinTestigo()
        otra.cerrarHoja()
        otra.app.hacer(.borrador(try #require(borrador)))
        await otra.app.abriendo?.value
        await otra.pedirDocumento()
        guard case .pausa = otra.hoja else {
            Issue.record("No llevó a la pausa.")
            return
        }
    }
}
