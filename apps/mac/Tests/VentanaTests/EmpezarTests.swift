import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

@MainActor
@Suite(.conTope) struct EmpezarTests {
    let base: BaseDePrueba
    private var anotado: String { base.ruta + ".empezar" }

    init() throws { base = try BaseDePrueba() }

    /// La app después de cerrarla y abrirla.
    private func abrir() async -> EstadoApp {
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        await app.lista?.pidiendo?.value
        return app
    }

    private func conBorrador() async -> EstadoApp {
        let app = await abrir()
        #expect(!app.sePuedeEmpezar)
        app.primero.escribir(descripcion: "Asesoría")
        app.primero.escribir(precio: "50.000")
        #expect(await app.guardar())
        return app
    }

    private func borradores(_ app: EstadoApp) async throws -> [BorradorResumido] {
        let empresa = try #require(app.empresa?.id)
        return try await base.puente.borradores(
            empresa: empresa, estado: nil, buscar: "", pagina: 1
        ).datos
    }

    /// Con ⌘N, antes de tener empresa.
    @Test func hacerOtroLlevaAMisDatosODiceQueFalta() async throws {
        let app = await abrir()
        #expect(app.primero.loQueSigue == nil)
        app.primero.escribir(descripcion: "Asesoría")
        app.primero.escribir(precio: "50.000")
        #expect(app.sePuedeHacerOtro)
        app.hacerOtro()
        #expect(app.ficha == nil)
        #expect(app.primero.loQueSigue?.contains("primero guarda") == true)
        #expect(await app.guardar())
        #expect(app.primero.loQueSigue?.contains("cliente") == true)
        // Si cambia algo después, no se insiste con lo que ya se hizo.
        app.primero.escribir(precio: "60.000")
        #expect(app.primero.loQueSigue == nil)
        #expect(await app.guardar())
        app.hacerOtro()
        let ficha = try #require(app.ficha)
        #expect(!app.sePuedeHacerOtro)
        // Y es verdad que bastan esos dos.
        ficha.escribir(.identificador, "11111111-1")
        ficha.escribir(.nombre, "Ana Inventada Pérez")
        #expect(await ficha.guardar())
        let anterior = try #require(app.editor)
        app.hacerOtro()
        #expect(app.editor != nil && app.editor !== anterior)
    }

    @Test func elBorradorPasaALaEmpresaYSeSigueViendo() async throws {
        let app = await conBorrador()
        app.agregarDatos()
        let ficha = try #require(app.ficha)
        #expect(app.sinGuardar == false)
        ficha.escribir(.identificador, "11111111-2")
        ficha.escribir(.nombre, "Ejemplo SpA")
        #expect(app.sinGuardar)
        // Rechazado: nada cambió y no queda nada anotado.
        #expect(await !ficha.guardar())
        #expect(ficha.errores[.identificador] != nil)
        #expect(!FileManager.default.fileExists(atPath: anotado))
        #expect(app.enPrimero)

        ficha.escribir(.identificador, "11111111-1")
        let vistos = Caja<[Any?]>([])
        app.antesDeEmpezar = {
            let datos = try? FileManager.default.attributesOfItem(atPath: anotado)
            vistos.valor.append(datos?[.posixPermissions])
        }
        #expect(await ficha.guardar())
        // El pedido estaba en el disco antes de llamar, y solo lo lee esta cuenta.
        #expect(vistos.valor.first as? Int == 0o600)
        #expect(app.ficha == nil)
        #expect(app.empresa?.nombre == "Ejemplo SpA")
        #expect(app.editor?.lineas.map(\.descripcion) == ["Asesoría"])
        #expect(app.editor?.lineas.map(\.precio) == ["50.000"])
        #expect(app.editor?.visto?.contenido.fecha == Fecha.hoy())
        #expect(app.editor?.faltantes.isEmpty == false)
        #expect(!FileManager.default.fileExists(atPath: anotado))

        // Con empresa, se parte en la lista.
        let otraVez = await abrir()
        guard case .lista = otraVez.pantalla else {
            Issue.record("No partió en la lista.")
            return
        }
        #expect(otraVez.lista?.datos.count == 1)
        #expect(!otraVez.hayMasEmpresas)
    }

    @Test func siCayoAntesDeLlamarSeTerminaAlAbrir() async throws {
        _ = await conBorrador()
        let pedido = try PedidoEmpezar(empresa: EmpresaNueva(.inventada))
        try Data(pedido.texto.utf8).write(to: URL(filePath: anotado))
        let app = await abrir()
        #expect(app.empresa?.nombre == "Ejemplo SpA")
        #expect(app.noticia?.contains("Ejemplo SpA") == true)
        #expect(app.editor?.lineas.first?.descripcion == "Asesoría")
        #expect(try await borradores(app).count == 1)
        #expect(!FileManager.default.fileExists(atPath: anotado))
    }

    @Test func siCayoDespuesDeGuardarNoQuedanDos() async throws {
        _ = await conBorrador()
        let pedido = try PedidoEmpezar(empresa: EmpresaNueva(.inventada))
        try Data(pedido.texto.utf8).write(to: URL(filePath: anotado))
        _ = try await base.puente.mandar(pedido)
        let app = await abrir()
        #expect(try await base.puente.inicio().empresas.count == 1)
        #expect(try await borradores(app).count == 1)
        #expect(!FileManager.default.fileExists(atPath: anotado))
    }

    /// «Mis datos» abierto, con un pedido que quedó sin respuesta.
    private func conFichaSinRespuesta() async throws -> (EstadoApp, PedidoEmpezar) {
        let app = await conBorrador()
        app.agregarDatos()
        let ficha = try #require(app.ficha)
        ficha.escribir(.nombre, "Ejemplo SpA")
        let pedido = try PedidoEmpezar(empresa: EmpresaNueva(.inventada))
        try Data(pedido.texto.utf8).write(to: URL(filePath: anotado))
        return (app, pedido)
    }

    @Test func salirSinGuardarNoCreaLaEmpresaDespues() async throws {
        let (app, _) = try await conFichaSinRespuesta()
        app.cerrarFicha()
        await app.abriendo?.value
        #expect(app.enPrimero && app.noticia == nil)
        #expect(!FileManager.default.fileExists(atPath: anotado))
        let otraVez = await abrir()
        #expect(otraVez.enPrimero && otraVez.noticia == nil)
        #expect(otraVez.primero.descripcion == "Asesoría")
        #expect(try await base.puente.inicio().empresas.isEmpty)
    }

    @Test func siAlSalirYaEstabaHechaLoCuenta() async throws {
        let (app, pedido) = try await conFichaSinRespuesta()
        _ = try await base.puente.mandar(pedido)
        app.cerrarFicha()
        await app.abriendo?.value
        #expect(app.empresa?.nombre == "Ejemplo SpA")
        #expect(app.noticia?.contains("11.111.111-1") == true)
        #expect(!FileManager.default.fileExists(atPath: anotado))
    }

    /// Falló sin saberse que sí se hizo; la persona corrige algo y guarda otra vez.
    @Test func loQueCambioDespuesNoSeDaPorGuardado() async throws {
        let (app, pedido) = try await conFichaSinRespuesta()
        _ = try await base.puente.mandar(pedido)
        let ficha = try #require(app.ficha)
        ficha.escribir(.identificador, "11111111-1")
        ficha.escribir(.direccion, "Otra Calle 456")
        #expect(await ficha.guardar())
        let empresa = try #require(app.empresa)
        #expect(try await base.puente.empresa(empresa.id).ficha.direccion == "Calle Inventada 123")
        #expect(app.noticia?.contains("un intento anterior") == true)
        #expect(app.noticia?.contains("Si después cambiaste algo, eso no quedó") == true)
    }

    /// El motor tampoco responde al salir: se sabe al abrir de nuevo, y se cuenta.
    @Test func siNoSePudoAveriguarSeCuentaAlAbrir() async throws {
        let (app, _) = try await conFichaSinRespuesta()
        await base.puente.cerrar()
        app.cerrarFicha()
        await app.abriendo?.value
        #expect(app.enPrimero)
        #expect(FileManager.default.fileExists(atPath: anotado))
        let otraVez = await abrir()
        #expect(otraVez.empresa?.nombre == "Ejemplo SpA")
        #expect(otraVez.noticia?.contains("Ejemplo SpA") == true)
        // Se cuenta una vez.
        #expect(await abrir().noticia == nil)
    }

    @Test func siSeAnotoAMediasSigueElPrimerBorrador() async throws {
        _ = await conBorrador()
        try Data(#"{"accion":"empezar","da"#.utf8).write(to: URL(filePath: anotado))
        let app = await abrir()
        #expect(app.enPrimero)
        #expect(app.primero.descripcion == "Asesoría")
        #expect(app.sePuedeEmpezar)
        #expect(!FileManager.default.fileExists(atPath: anotado))
    }

    /// El archivo solo puede traer un `empezar`: otra acción no se manda.
    @Test func loAnotadoSoloValeSiEsEmpezar() async throws {
        _ = await conBorrador()
        let copia = base.ruta + "-copia"
        let ajeno = #"{"accion":"respaldar","datos":{"archivo":"\#(copia)"}}"#
        try Data(ajeno.utf8).write(to: URL(filePath: anotado))
        let app = await abrir()
        #expect(app.enPrimero && app.sePuedeEmpezar)
        #expect(!FileManager.default.fileExists(atPath: copia))
        #expect(!FileManager.default.fileExists(atPath: anotado))
    }

    @Test func conMasDeUnaEmpresaSeDice() async throws {
        _ = try await base.conEmpresa()
        _ = try await base.conEmpresa(.almacen)
        let app = await abrir()
        #expect(app.hayMasEmpresas)
        #expect(app.empresa != nil)
    }

    @Test func irAOtraParteConCambiosPregunta() async throws {
        _ = try await base.conEmpresa()
        let app = await abrir()
        let preguntas = Caja<[EstadoApp.Destino]>([])
        app.alPreguntar = { preguntas.valor.append($0) }
        app.ir(a: .nuevo)
        let editor = try #require(app.editor)
        editor.escribir(0, .descripcion, "Asesoría")
        app.ir(a: .lista)
        #expect(preguntas.valor == [.lista])
        #expect(app.editor === editor)
        editor.escribir(0, .precio, "50.000")
        #expect(await app.guardar())
        app.ir(a: .lista)
        #expect(preguntas.valor.count == 1)
        await app.lista?.pidiendo?.value
        let fila = try #require(app.lista?.datos.first)
        app.ir(a: .borrador(fila.id))
        await app.abriendo?.value
        #expect(app.editor?.lineas.first?.precio == "50.000")
    }

    @Test func elClienteNuevoQuedaEnElBorrador() async throws {
        _ = try await base.conEmpresa()
        let app = await abrir()
        app.crearCliente()
        #expect(app.ficha == nil)
        app.ir(a: .nuevo)
        app.crearCliente()
        let ficha = try #require(app.ficha)
        ficha.escribir(.identificador, "22222222-2")
        ficha.escribir(.nombre, "Almacén Inventado Ltda.")
        #expect(await ficha.guardar())
        #expect(app.ficha == nil)
        #expect(app.editor?.cliente?.nombre == "Almacén Inventado Ltda.")
        #expect(app.editor?.sinGuardar == true)
    }
}

@Test func losEnsayosNoTocanLaBaseDeVerdad() throws {
    let archivos = FileManager.default
    let temporal = ProcessInfo.processInfo.environment["TMPDIR"].map { URL(filePath: $0) }
    let casa = (temporal ?? archivos.temporaryDirectory).appending(path: "casa-\(UUID())")
    defer { try? archivos.removeItem(at: casa) }
    let carpeta = casa.appending(path: "Library/Application Support/getfactura")
    try archivos.createDirectory(at: carpeta, withIntermediateDirectories: true)
    let enlace = casa.appending(path: "prueba")
    try archivos.createSymbolicLink(at: enlace, withDestinationURL: carpeta)
    let roto = casa.appending(path: "roto.db")
    try archivos.createSymbolicLink(
        at: roto, withDestinationURL: carpeta.appending(path: "getfactura.db"))

    let deVerdad = [
        carpeta.path + "/getfactura.db", carpeta.path + "/otra.db", enlace.path + "/getfactura.db",
        roto.path, casa.path + "/library/application support/GETFACTURA/getfactura.db",
        casa.path + "/x/../Library/Application Support/getfactura/getfactura.db",
    ]
    for base in deVerdad { #expect(Ensayo.esDeVerdad(base, casa: casa.path), "\(base)") }
    for base in [casa.path + "/getfactura.db", carpeta.path + "-prueba/getfactura.db"] {
        #expect(!Ensayo.esDeVerdad(base, casa: casa.path), "\(base)")
    }
}
