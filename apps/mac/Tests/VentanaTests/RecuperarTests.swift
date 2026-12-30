import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

@MainActor
@Suite(.conTope) struct RecuperarTests {
    private let base: BaseDePrueba
    private let app: EstadoApp
    /// Trae «Ejemplo SpA», un cliente y dos borradores, uno descartado.
    private let archivo: URL

    init() async throws {
        base = try BaseDePrueba()
        let empresa = try await base.conEmpresa()
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        let item = Item(
            descripcion: "Leña seca", cantidad: "1", precioUnitario: "1000", impuesto: "iva")
        for descartar in [false, true] {
            let visto = try await base.puente.mandar(
                PedidoConClave<BorradorVisto>(
                    empresa: empresa, borrador: Contenido(clienteId: cliente.id, items: [item])))
            if descartar {
                _ = try await base.puente.cambiarEstado(
                    empresa: empresa, id: visto.id, a: .descartado, version: visto.version)
            }
        }
        // Fuera de la carpeta de la base, como lo tendría una persona.
        let aparte = base.carpeta.appending(path: "aparte")
        try FileManager.default.createDirectory(at: aparte, withIntermediateDirectories: false)
        archivo = aparte.appending(path: "mi respaldo ñandú.db")
        try await base.puente.respaldar(en: archivo.path(percentEncoded: false))
        app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
    }

    /// Algo que el respaldo no trae.
    private func trabajarMas() async throws {
        let empresa = try #require(app.empresa?.id)
        let taller = Ficha(identificador: "33333333-3", nombre: "Taller Inventado SpA")
        _ = try await base.puente.mandar(PedidoConClave<Cliente>(empresa: empresa, cliente: taller))
    }

    private func propuesta() throws -> EstadoApp.Propuesta {
        guard case .porConfirmar(let propuesta) = app.recuperacion else {
            Issue.record("\(String(describing: app.recuperacion))")
            throw ErrorPuente.interno
        }
        return propuesta
    }

    private func fin() throws -> FinDeRecuperar {
        guard case .termino(let fin) = app.recuperacion else {
            Issue.record("\(String(describing: app.recuperacion))")
            throw ErrorPuente.interno
        }
        return fin
    }

    @Test func seRevisaYSeComparaSinCambiarNada() async throws {
        try await trabajarMas()
        await app.revisarRespaldo(archivo)
        let propuesta = try self.propuesta()
        #expect(propuesta.visto.conHuella)
        for lado in [propuesta.visto.trae, propuesta.hoy] {
            #expect(lado?.ultimoCambio.flatMap { Fecha.conHora($0) } != nil)
        }
        #expect(propuesta.visto.trae.empresas == [.init(nombre: "Ejemplo SpA", clientes: 1, borradores: 2)])
        #expect(propuesta.hoy?.empresas == [.init(nombre: "Ejemplo SpA", clientes: 2, borradores: 2)])
        #expect(!propuesta.visto.trae.primerBorrador && propuesta.hoy?.primerBorrador == false)
        let clientes = filasParaComparar(propuesta.visto.trae, propuesta.hoy)[1]
        #expect(clientes == FilaParaComparar(nombre: "Clientes", trae: "1", hoy: "2"))
        #expect(filasParaComparar(propuesta.visto.trae, nil)[1].hoy == "—")

        app.cerrarRecuperacion()
        #expect(app.recuperacion == nil)
        #expect(try await base.puente.resumen() == propuesta.hoy)
    }

    @Test func seNotaSiElRespaldoEsMasViejo() {
        func con(_ cambio: String?) -> LoQueHay {
            LoQueHay(empresas: [], primerBorrador: true, ultimoCambio: cambio)
        }
        let ayer = con("2026-12-23T15:10:00Z")
        let hoy = con("2026-12-24T15:10:00Z")
        #expect(ayer.esMasViejo(que: hoy))
        #expect(!hoy.esMasViejo(que: ayer) && !hoy.esMasViejo(que: hoy))
        #expect(!con(nil).esMasViejo(que: hoy) && !ayer.esMasViejo(que: con(nil)))
        #expect(filasParaComparar(ayer, con(nil)).last?.hoy == "Ninguno")
        #expect(filasParaComparar(ayer, hoy).last?.trae.contains("-12-2026, a las ") == true)
    }

    /// Una copia de la base sin la cola que agrega «Respaldar…».
    @Test func sinHuellaSeDice() async throws {
        let copia = base.carpeta.appending(path: "aparte/copia.db")
        try Data(contentsOf: archivo).dropLast(48).write(to: copia)
        await app.revisarRespaldo(copia)
        #expect(try !propuesta().visto.conHuella)
    }

    @Test func loQueNoSirveSeRechazaYSeSigueIgual() async throws {
        let bueno = try [UInt8](Data(contentsOf: archivo))
        let aparte = archivo.deletingLastPathComponent()
        func malo(_ nombre: String, _ bytes: [UInt8]) throws -> URL {
            let malo = aparte.appending(path: nombre)
            try Data(bytes).write(to: malo)
            return malo
        }
        var danado = bueno
        danado[bueno.count / 2] ^= 0x10
        // La versión de la base, en su encabezado.
        var nuevo = Array(bueno.dropLast(48))
        nuevo[63] = 99
        let conClave = URL(filePath: #filePath).deletingLastPathComponent()
            .appending(path: "../../../../crates/storage/tests/respaldos/v1.respaldo").standardized
        let casos = [
            (try malo("danado.db", danado), "está dañado"),
            (try malo("nuevo.db", nuevo), "versión más nueva"),
            (try malo("notas.txt", Array("mis notas".utf8)), "'notas.txt' no es"),
            (conClave, "cuentas con clave"),
            (URL(filePath: base.ruta), "la base que ya estás usando"),
            (aparte.appending(path: "no-existe.db"), "ya no está"),
        ]
        let hoy = try await base.puente.resumen()
        for (archivo, pista) in casos {
            await app.revisarRespaldo(archivo)
            let fin = try self.fin()
            let texto = fin.textos.joined()
            #expect(texto.contains(pista), "\(texto)")
            #expect(!fin.bien && fin.archivo == nil && !texto.contains(aparte.path))
            #expect(texto.components(separatedBy: "Tus datos no cambiaron").count == 2, "una vez: \(texto)")
            app.cerrarRecuperacion()
            #expect(app.recuperacion == nil && app.empresa != nil)
            #expect(try await base.puente.resumen() == hoy)
        }
    }

    @Test func vuelveLoDelRespaldoYLoDeHoyQuedaAparte() async throws {
        try await trabajarMas()
        app.ir(a: .nuevo)
        await app.revisarRespaldo(archivo)
        // Mientras recupera no se cierra ni se empieza otra cosa.
        let vistos = Caja<[Bool]>([])
        app.antesDeReabrir = { [unowned app = self.app] in
            vistos.valor = [
                app.cerrarEspera(), !app.cerrarAlTerminar, !app.sePuedeRespaldar, !app.sePuedeRecuperar,
            ]
            app.cerrarRecuperacion()
        }
        await app.recuperar()
        #expect(vistos.valor == [true, true, true, true])
        let fin = try self.fin()
        #expect(fin.bien && fin.titulo == "Respaldo recuperado")
        let anterior = try #require(fin.archivo)
        #expect(fin.textos.contains { $0.contains(anterior.path(percentEncoded: false)) })
        guard case .lista = app.pantalla else {
            Issue.record("No muestra la lista.")
            return
        }
        await app.lista?.pidiendo?.value
        #expect(app.lista?.datos.map(\.vendido) == ["Leña seca"])
        #expect(!app.cerrarEspera())
        app.cerrarRecuperacion()
        #expect(app.recuperacion == nil && app.sePuedeRecuperar)
        #expect(try await base.puente.resumen().clientes == 1)

        // Con lo que quedó aparte se vuelve a lo de antes. No trae huella, y se dice.
        app.antesDeReabrir = {}
        await app.revisarRespaldo(anterior)
        #expect(try !propuesta().visto.conHuella)
        await app.recuperar()
        #expect(try self.fin().textos.contains("Revisa que estén bien."))
        #expect(try await base.puente.resumen().clientes == 2)
    }

    /// Un respaldo de antes de tener empresa: se vuelve al primer borrador, y se puede guardar.
    @Test func vuelveAlPrimerBorrador() async throws {
        let otra = try BaseDePrueba()
        try await otra.puente.abrir(otra.ruta)
        let item = Item(
            descripcion: "Asesoría", cantidad: "1", precioUnitario: "70000", impuesto: "iva")
        _ = try await otra.puente.guardar(
            pais: "CL", borrador: Contenido(fecha: Fecha.hoy(), items: [item]), version: nil)
        let suyo = base.carpeta.appending(path: "aparte/suyo.db")
        try await otra.puente.respaldar(en: suyo.path(percentEncoded: false))

        await app.revisarRespaldo(suyo)
        let trae = try propuesta().visto.trae
        #expect(trae.empresas.isEmpty && trae.primerBorrador)
        await app.recuperar()
        #expect(try self.fin().bien)
        #expect(app.enPrimero && app.empresa == nil && app.lista == nil)
        #expect(app.primero.descripcion == "Asesoría" && app.primero.aviso == .guardado)
        app.cerrarRecuperacion()
        app.primero.escribir(precio: "80.000")
        #expect(await app.guardar())
    }

    /// El archivo cambió entre mirarlo y decir que sí.
    @Test func siNoSePuedeSigueConLoDeHoy() async throws {
        try await trabajarMas()
        await app.revisarRespaldo(archivo)
        var bytes = try Data(contentsOf: archivo)
        bytes[bytes.count / 2] ^= 0x10
        try bytes.write(to: archivo)
        await app.recuperar()
        let fin = try self.fin()
        #expect(!fin.bien && fin.titulo == "No se pudo recuperar" && fin.archivo == nil)
        #expect(fin.textos.count == 1 && fin.textos[0].contains("está dañado"))
        app.cerrarRecuperacion()
        #expect(app.empresa?.nombre == "Ejemplo SpA" && !app.primero.noAbrio)
        #expect(try await base.puente.resumen().clientes == 2)
    }

    @Test func siDespuesNoAbreDiceDondeEstaLoDeAntes() async throws {
        try await trabajarMas()
        await app.revisarRespaldo(archivo)
        let ruta = base.ruta
        app.antesDeReabrir = { try? Data("destruida".utf8).write(to: URL(filePath: ruta)) }
        await app.recuperar()
        let fin = try self.fin()
        #expect(!fin.bien && fin.titulo == "No se pudo abrir lo recuperado")
        let anterior = try #require(fin.archivo)
        #expect(fin.textos.contains { $0.contains(anterior.path(percentEncoded: false)) })
        #expect(app.primero.noAbrio && app.enPrimero && app.empresa == nil)
        app.cerrarRecuperacion()

        // Lo de antes está entero, y desde aquí mismo se recupera.
        app.antesDeReabrir = {}
        await app.revisarRespaldo(anterior)
        #expect(try propuesta().hoy == nil)
        await app.recuperar()
        #expect(try self.fin().bien)
        #expect(try await base.puente.resumen().clientes == 2)
    }

    @Test func seRecuperaDesdeNoSePudoAbrir() async throws {
        await base.puente.cerrar()
        for cola in ["-wal", "-shm"] {
            try? FileManager.default.removeItem(atPath: base.ruta + cola)
        }
        try Data("destruida".utf8).write(to: URL(filePath: base.ruta))
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        #expect(!app.sePuedeRecuperar)
        await app.iniciar()
        #expect(app.primero.noAbrio && !app.sePuedeRespaldar)
        let elige = Caja(0)
        app.alElegirRespaldo = { elige.valor += 1 }
        app.pedirRecuperar()
        #expect(elige.valor == 1)

        await app.revisarRespaldo(archivo)
        guard case .porConfirmar(let propuesta) = app.recuperacion else {
            Issue.record("\(String(describing: app.recuperacion))")
            return
        }
        #expect(propuesta.hoy == nil && propuesta.visto.trae.clientes == 1)
        await app.recuperar()
        guard case .termino(let fin) = app.recuperacion else {
            Issue.record("\(String(describing: app.recuperacion))")
            return
        }
        #expect(fin.bien && app.empresa?.nombre == "Ejemplo SpA")
        // Hasta lo que no abría queda guardado.
        let anterior = try #require(fin.archivo)
        #expect(try Data(contentsOf: anterior) == Data("destruida".utf8))
    }

    /// Con un pedido de «Mis datos» sin respuesta, anotado junto a la base vieja.
    private func conPedido() async throws -> (app: EstadoApp, otra: BaseDePrueba, anotado: String) {
        let otra = try BaseDePrueba()
        try Data("destruida".utf8).write(to: URL(filePath: otra.ruta))
        let pedido = try PedidoEmpezar(empresa: EmpresaNueva(.inventada))
        let anotado = otra.ruta + ".empezar"
        try Data(pedido.texto.utf8).write(to: URL(filePath: anotado))
        let app = EstadoApp(puente: otra.puente, ruta: otra.ruta)
        await app.iniciar()
        #expect(app.primero.noAbrio)
        return (app, otra, anotado)
    }

    /// Uno sin empresa: ahí el pedido viejo sí se aplicaría.
    private func respaldoSinEmpresa() async throws -> URL {
        let sola = try BaseDePrueba()
        try await sola.puente.abrir(sola.ruta)
        let suyo = base.carpeta.appending(path: "aparte/sin-empresa.db")
        try await sola.puente.respaldar(en: suyo.path(percentEncoded: false))
        return suyo
    }

    private func pedidos(junto anotado: String) -> [String] {
        let suyo = URL(filePath: anotado)
        let nombres = try? FileManager.default.contentsOfDirectory(
            atPath: suyo.deletingLastPathComponent().path(percentEncoded: false))
        return (nombres ?? []).filter { $0.hasPrefix(suyo.lastPathComponent) }
    }

    @Test func elPedidoDeLaBaseViejaNoSeAplica() async throws {
        let (app, otra, anotado) = try await conPedido()
        let suyo = try await respaldoSinEmpresa()
        await app.revisarRespaldo(suyo)
        // Y si la app muere entre cerrar y abrir: así queda la carpeta.
        let muerta = try BaseDePrueba()
        let caja = Caja<[String]>([])
        app.antesDeReabrir = {
            caja.valor = self.pedidos(junto: anotado)
            let carpeta = otra.carpeta
            for nombre in ["getfactura.db"] + caja.valor {
                try? FileManager.default.copyItem(
                    at: carpeta.appending(path: nombre), to: muerta.carpeta.appending(path: nombre))
            }
        }
        await app.recuperar()
        #expect(caja.valor.count == 1 && caja.valor[0].hasPrefix("getfactura.db.empezar.apartado-"))
        #expect(app.recuperacion != nil && app.empresa == nil && app.primero.aviso == .nuevo)
        #expect(pedidos(junto: anotado).isEmpty)

        let otraVez = EstadoApp(puente: muerta.puente, ruta: muerta.ruta)
        await otraVez.iniciar()
        #expect(otraVez.empresa == nil && otraVez.primero.aviso == .nuevo)
        #expect(pedidos(junto: muerta.ruta + ".empezar").isEmpty)
    }

    @Test func siNoSeRecuperoElPedidoSigueConSuBase() async throws {
        let (app, otra, anotado) = try await conPedido()
        let suyo = try await respaldoSinEmpresa()
        await app.revisarRespaldo(suyo)
        try FileManager.default.removeItem(at: suyo)
        await app.recuperar()
        guard case .termino(let fin) = app.recuperacion else {
            Issue.record("\(String(describing: app.recuperacion))")
            return
        }
        #expect(!fin.bien && fin.textos[0].contains("ya no está"))
        #expect(!fin.textos.contains(FinDeRecuperar.sinCambios), "no se pudieron mirar")
        // Tampoco abre: se dice dónde están los datos.
        #expect(fin.archivo?.lastPathComponent == otra.carpeta.lastPathComponent)
        // Sigue apartado, a nombre de esa base. Con otra que sí se recupera, se olvida.
        #expect(pedidos(junto: anotado).count == 1 && pedidos(junto: anotado) != ["getfactura.db.empezar"])
        app.cerrarRecuperacion()
        await app.revisarRespaldo(archivo)
        await app.recuperar()
        #expect(app.empresa?.nombre == "Ejemplo SpA" && app.noticia == nil)
        #expect(pedidos(junto: anotado).isEmpty)
    }

    /// La app murió con el pedido apartado y la base todavía sin cambiar.
    @Test func siMurioAntesDeCambiarLaBaseElPedidoVuelve() async throws {
        let sola = try BaseDePrueba()
        try await sola.puente.abrir(sola.ruta)
        await sola.puente.cerrar()
        let datos = try FileManager.default.attributesOfItem(atPath: sola.ruta)
        let numero = try #require(datos[.systemFileNumber] as? Int)
        let pedido = try PedidoEmpezar(empresa: EmpresaNueva(.almacen))
        // Uno suyo, y uno de otra base que ya no está.
        try Data(pedido.texto.utf8).write(to: URL(filePath: sola.ruta + ".empezar.apartado-\(numero)"))
        let ajeno = try PedidoEmpezar(empresa: EmpresaNueva(.inventada))
        try Data(ajeno.texto.utf8).write(to: URL(filePath: sola.ruta + ".empezar.apartado-1"))
        let app = EstadoApp(puente: sola.puente, ruta: sola.ruta)
        await app.iniciar()
        #expect(app.empresa?.nombre == "Almacén Inventado Ltda.")
        #expect(app.noticia?.contains("un intento anterior") == true)
        #expect(pedidos(junto: sola.ruta + ".empezar").isEmpty)
    }

    /// El motor avisa que falló, pero la base ya es otra.
    @Test func siFallaConLaBaseCambiadaNoDiceQueNoSeRecupero() async throws {
        await app.revisarRespaldo(archivo)
        try FileManager.default.removeItem(at: archivo)
        let base = URL(filePath: self.base.ruta)
        app.antesDeReabrir = {
            let otra = base.appendingPathExtension("otra")
            try? FileManager.default.copyItem(at: base, to: otra)
            try? FileManager.default.removeItem(at: base)
            try? FileManager.default.moveItem(at: otra, to: base)
        }
        await app.recuperar()
        #expect(try self.fin().titulo == "El respaldo quedó puesto, pero algo falló")
        #expect(try !self.fin().textos.contains(FinDeRecuperar.sinCambios))
    }

    /// El motor no lo dijo, pero la base es la misma y trae lo mismo: se dice.
    @Test func siFallaSinCambiarNadaSeDice() async throws {
        await app.revisarRespaldo(archivo)
        try FileManager.default.removeItem(at: archivo)
        await app.recuperar()
        let fin = try self.fin()
        #expect(fin.titulo == "No se pudo recuperar" && fin.textos.last == FinDeRecuperar.sinCambios)
    }

    /// Sin base a la vista no se sabe qué quedó: no se dice que el respaldo está puesto.
    @Test func siNoSeVeLaBaseNoDiceQueQuedoPuesto() async throws {
        await app.revisarRespaldo(archivo)
        try FileManager.default.removeItem(at: archivo)
        let ruta = base.ruta
        app.antesDeReabrir = { try? FileManager.default.removeItem(atPath: ruta) }
        await app.recuperar()
        #expect(try self.fin().titulo == "No se pudo recuperar")
        #expect(try !self.fin().textos.contains(FinDeRecuperar.sinCambios))
    }

    /// La base estaba dañada: su `-wal` no se pudo juntar y queda al lado de la copia.
    @Test func siLaCopiaTieneSuWalVanJuntos() async throws {
        await base.puente.cerrar()
        try Data("destruida".utf8).write(to: URL(filePath: base.ruta))
        try Data("resto".utf8).write(to: URL(filePath: base.ruta + "-wal"))
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        await app.revisarRespaldo(archivo)
        await app.recuperar()
        guard case .termino(let fin) = app.recuperacion else {
            Issue.record("\(String(describing: app.recuperacion))")
            return
        }
        let copia = try #require(app.copiaAnterior)
        let nombre = copia.lastPathComponent
        #expect(FinDeRecuperar.partes(de: copia).map(\.lastPathComponent) == [nombre, nombre + "-wal"])
        #expect(fin.bien && fin.textos.contains { $0.contains("van juntos") })
    }

    /// Sana, es un solo archivo y no se habla de más.
    @Test func siLaCopiaEsUnSoloArchivoNoDiceQueVanJuntos() async throws {
        await app.revisarRespaldo(archivo)
        await app.recuperar()
        let copia = try #require(app.copiaAnterior)
        #expect(FinDeRecuperar.partes(de: copia) == [copia])
        #expect(try !self.fin().textos.contains { $0.contains("van juntos") })
    }

    @Test func loAnteriorEsLaCopiaMasNuevaDeEstaBase() async throws {
        #expect(app.copiaAnterior == nil)
        // De otra base en la misma carpeta, y restos que no son una copia.
        let ajenas = [
            "otra.db.antes-de-restaurar-2099-01-01", "mi-getfactura.db.antes-de-restaurar-2099-01-01",
            "getfactura.db.antes-de-v2", "getfactura.db.antes-de-restaurar-2099-01-01-wal",
            "getfactura.db.antes-de-restaurar-2099-01-01.a-medias",
        ]
        func dejar(_ nombre: String) throws {
            try Data("x".utf8).write(to: base.carpeta.appending(path: nombre))
        }
        for nombre in ajenas { try dejar(nombre) }
        #expect(app.copiaAnterior == nil)
        // Se movió la primera del día, y la última ocupó su nombre. Minutos desde que se creó.
        // La del día anterior se volvió a crear al duplicarla, y no por eso es la más nueva.
        for (cola, minutos) in [("2025-12-31", 5), ("2026-01-02", 10), ("2026-01-02-2", 30), ("2026-01-02-3", 20)] {
            let nombre = "getfactura.db.antes-de-restaurar-\(cola)"
            try dejar(nombre)
            try FileManager.default.setAttributes(
                [.creationDate: Date(timeIntervalSinceNow: -60 * Double(minutos))],
                ofItemAtPath: base.carpeta.appending(path: nombre).path(percentEncoded: false))
        }
        #expect(app.copiaAnterior?.lastPathComponent == "getfactura.db.antes-de-restaurar-2026-01-02")
        // Y la que deja recuperar de verdad.
        await app.revisarRespaldo(archivo)
        await app.recuperar()
        #expect(try app.copiaAnterior?.lastPathComponent == self.fin().archivo?.lastPathComponent)
    }

    @Test func primeroSeDecideLoQueNoEstaGuardado() throws {
        let vistos = Caja<[String]>([])
        app.alPreguntar = { vistos.valor.append("pregunta \($0)") }
        app.alElegirRespaldo = { vistos.valor.append("elige") }
        app.pedirRecuperar()
        #expect(vistos.valor == ["elige"])
        app.ir(a: .nuevo)
        try #require(app.editor).escribir(0, .descripcion, "Algo")
        app.pedirRecuperar()
        #expect(vistos.valor == ["elige", "pregunta recuperar"])
        // Ya se decidió: se elige el archivo, y lo escrito sigue ahí por si se arrepiente.
        app.hacer(.recuperar)
        #expect(vistos.valor.last == "elige" && app.sinGuardar)
    }

    /// Los textos son los del motor, en `crates/storage/src/archivo.rs`.
    @Test func noSeContradiceConLoQueDijoElMotor() {
        for motivo in [
            "No se pudo recuperar el respaldo: el disco falló y tus datos pueden haber quedado incompletos.",
            "El disco falló y no se sabe si el respaldo quedó puesto. Revisa el disco.",
            "El archivo está dañado. Tus datos no cambiaron.",
        ] {
            var fin = FinDeRecuperar.noSePudo(motivo)
            fin.decirQueNoCambiaron()
            #expect(fin.textos == [motivo])
        }
        var fin = FinDeRecuperar.noSePudo("No hay espacio.")
        fin.decirQueNoCambiaron()
        #expect(fin.textos == ["No hay espacio.", FinDeRecuperar.sinCambios])
    }
}
