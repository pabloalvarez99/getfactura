import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

/// El disco falla cuando el motor ya guardó: no se sabe si quedó, y reintentar no crea dos.
@MainActor
@Suite(.conTope) struct DiscoTests {
    let base: BaseDePrueba

    init() throws { base = try BaseDePrueba() }

    nonisolated static let inciertos = ["error_interno", "sin_espacio", "disco_no_responde"]
    private func falla(_ codigo: String) -> ErrorPuente { ErrorPuente(code: codigo, message: "Falló.") }

    /// «No quedó guardado» solo se dice si es cierto. En los tres lugares donde se guarda.
    @Test(arguments: inciertos + ["datos_invalidos"])
    func elAvisoNoSeContradice(codigo: String) async throws {
        let debe = codigo == "datos_invalidos" ? "No quedó guardado. Falló." : "Falló."
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.primero.escribir(descripcion: "Asesoría")
        app.primero.escribir(precio: "50.000")
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !app.guardar())
        #expect(app.primero.aviso.falla == debe)

        let empresa = try await base.conEmpresa()
        let editor = EstadoEditor(puente: base.puente, empresa: empresa)
        editor.escribir(0, .descripcion, "Asesoría")
        editor.escribir(0, .precio, "50.000")
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !editor.guardar())
        #expect(editor.aviso.falla == debe)

        let error = falla(codigo)
        let ficha = EstadoFicha(titulo: "Crear cliente") { _, _ in throw error }
        ficha.escribir(.identificador, "22222222-2")
        ficha.escribir(.nombre, "Almacén Inventado Ltda.")
        #expect(await !ficha.guardar())
        #expect(ficha.falla == debe)
    }

    @Test func soloEsosTresSonInciertos() {
        for codigo in Self.inciertos { #expect(falla(codigo).esIncierto) }
        for codigo in ["datos_invalidos", "version_desactualizada", "base_no_disponible", "no_se_anoto"] {
            #expect(!falla(codigo).esIncierto)
        }
    }

    @Test(arguments: inciertos)
    func elBorradorNoQuedaDosVeces(codigo: String) async throws {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !estado.guardar())
        #expect(estado.aviso == .noSeSabe("Falló.") && estado.sinGuardar)
        #expect(estado.lineas[0].descripcion == "Asesoría")
        // Aunque entre medio se siga escribiendo.
        estado.escribir(0, .precio, "60.000")
        #expect(await estado.guardar())
        let hay = try await base.puente.borradores(empresa: empresa, estado: nil, buscar: "", pagina: 1)
        #expect(hay.datos.count == 1)
        #expect(estado.visto?.contenido.items.first?.precioUnitario == "60000")
    }

    @Test(arguments: inciertos)
    func laEmpresaNoQuedaDosVeces(codigo: String) async throws {
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.primero.escribir(descripcion: "Asesoría")
        app.primero.escribir(precio: "50.000")
        #expect(await app.guardar())
        app.agregarDatos()
        let ficha = try #require(app.ficha)
        ficha.escribir(.identificador, "11111111-1")
        ficha.escribir(.nombre, "Ejemplo SpA")
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !ficha.guardar())
        // Sigue escrito y anotado, por si la app se cierra.
        #expect(ficha.falla == "Falló." && ficha.texto(.nombre) == "Ejemplo SpA")
        #expect(FileManager.default.fileExists(atPath: base.ruta + ".empezar"))
        #expect(await ficha.guardar())
        #expect(app.empresa?.nombre == "Ejemplo SpA")
        #expect(try await base.puente.inicio().empresas.count == 1)
        #expect(!FileManager.default.fileExists(atPath: base.ruta + ".empezar"))
    }

    @Test(arguments: inciertos)
    func elClienteSeReintentaConLaMismaClave(codigo: String) async throws {
        _ = try await base.conEmpresa()
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.ir(a: .nuevo)
        app.crearCliente()
        let ficha = try #require(app.ficha)
        ficha.escribir(.identificador, "22222222-2")
        ficha.escribir(.nombre, "Almacén Inventado Ltda.")
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !ficha.guardar())
        #expect(ficha.falla == "Falló." && app.ficha != nil)
        // Con otra clave diría que ese RUT ya está.
        #expect(await ficha.guardar())
        #expect(app.ficha == nil && app.editor?.cliente?.nombre == "Almacén Inventado Ltda.")
    }

    /// La app con la ficha de un cliente que quedó guardado sin saberse.
    private func conClienteSinRespuesta(_ codigo: String) async throws -> (EstadoApp, EstadoFicha, String) {
        let empresa = try await base.conEmpresa()
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.ir(a: .nuevo)
        app.crearCliente()
        let ficha = try #require(app.ficha)
        ficha.escribir(.identificador, "22222222-2")
        ficha.escribir(.nombre, "Almacén Inventado Ltda.")
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !ficha.guardar())
        return (app, ficha, empresa)
    }

    /// Quedó con el RUT equivocado, y se corrige antes de reintentar: es el mismo cliente.
    @Test(arguments: inciertos)
    func corregirElRutNoDejaDosClientes(codigo: String) async throws {
        let (app, ficha, empresa) = try await conClienteSinRespuesta(codigo)
        ficha.escribir(.identificador, "33333333-3")
        // Y si la corrección tampoco responde, se insiste igual.
        await base.puente.fallarAlResponder(falla(codigo))
        #expect(await !ficha.guardar())
        ficha.escribir(.nombre, "Almacén Corregido Ltda.")
        #expect(await ficha.guardar())
        #expect(app.ficha == nil && ficha.conflicto == nil)
        let quedo = try #require(app.editor?.cliente)
        #expect(quedo.identificador == "33333333-3" && quedo.nombre == "Almacén Corregido Ltda.")
        let hay = try await base.puente.clientes(empresa: empresa, buscar: "", pagina: 1)
        #expect(hay.datos == [quedo])
    }

    /// Mientras tanto, otra ventana le agregó datos: no se pisan callados.
    @Test(arguments: [false, true])
    func corregirElClienteNoPisaLoDeOtraVentana(guardaLoMio: Bool) async throws {
        let (app, ficha, empresa) = try await conClienteSinRespuesta("sin_espacio")
        let suyo = try await base.puente.clientes(empresa: empresa, buscar: "", pagina: 1).datos
        let id = try #require(suyo.first?.id)
        let antes = try await base.puente.cliente(empresa: empresa, id: id)
        var otra = antes.ficha
        otra.direccion = "Pasaje Falso 45"
        _ = try await base.puente.editar(empresa: empresa, cliente: id, ficha: otra, version: antes.version)

        ficha.escribir(.nombre, "Almacén Corregido Ltda.")
        #expect(await !ficha.guardar())
        #expect(ficha.conflicto?.ficha.direccion == "Pasaje Falso 45")
        #expect(try await base.puente.cliente(empresa: empresa, id: id).ficha == otra)
        if guardaLoMio {
            #expect(await ficha.guardarLoMio())
        } else {
            ficha.usarLoGuardado()
            #expect(await ficha.guardar())
        }
        #expect(app.ficha == nil && app.editor?.cliente?.id == id)
        let quedo = try await base.puente.cliente(empresa: empresa, id: id).ficha
        #expect(quedo.direccion == (guardaLoMio ? "" : "Pasaje Falso 45"))
        #expect(quedo.nombre == (guardaLoMio ? "Almacén Corregido Ltda." : "Almacén Inventado Ltda."))
    }

    /// Lo mismo con un borrador nuevo: repetir el pedido trae lo que hay ahora.
    @Test func elBorradorNuevoNoPisaLoDeOtraVentana() async throws {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        await base.puente.fallarAlResponder(falla("sin_espacio"))
        #expect(await !estado.guardar())
        let filas = try await base.puente.borradores(empresa: empresa, estado: nil, buscar: "", pagina: 1)
        let id = try #require(filas.datos.first?.id)
        let otra = EstadoEditor(
            puente: base.puente, empresa: empresa,
            visto: try await base.puente.borrador(empresa: empresa, id: id))
        otra.escribir(0, .precio, "90.000")
        #expect(await otra.guardar())
        #expect(await !estado.guardar())
        guard case .otroCambio(let actual) = estado.aviso else {
            Issue.record("\(estado.aviso)")
            return
        }
        #expect(actual.contenido.items[0].precioUnitario == "90000")
        // Insistir con Enter no pisa nada.
        #expect(await !estado.guardar())
        #expect(try await base.puente.borrador(empresa: empresa, id: id).contenido == actual.contenido)
        await estado.guardarLoMio()
        #expect(try await base.puente.borrador(empresa: empresa, id: id).contenido.items[0].precioUnitario == "50000")
    }

    /// Fallan dos seguidos con textos distintos y quedó el primero: tampoco fue otra ventana.
    @Test func dosSinRespuestaNoCulpanAOtraVentana() async throws {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        estado.escribir(0, .descripcion, "Asesoría")
        for precio in ["50.000", "60.000"] {
            estado.escribir(0, .precio, precio)
            await base.puente.fallarAlResponder(falla("disco_no_responde"))
            #expect(await !estado.guardar())
        }
        estado.escribir(0, .precio, "70.000")
        #expect(await estado.guardar())
        #expect(estado.aviso == .guardado)
    }

    /// Lo mismo que se mandó, u otra cosa escrita después: nadie más lo cambió.
    @Test(arguments: ["60.000", "70.000"])
    func unaEdicionSinRespuestaNoCulpaAOtraVentana(precio: String) async throws {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        estado.escribir(0, .descripcion, "  Asesoría ")
        estado.escribir(0, .precio, "50.000")
        #expect(await estado.guardar())
        estado.escribir(0, .precio, "60.000")
        estado.escribir(0, .descripcion, " Asesoría larga ")
        await base.puente.fallarAlResponder(falla("disco_no_responde"))
        #expect(await !estado.guardar())
        estado.escribir(0, .precio, precio)
        #expect(await estado.guardar())
        #expect(estado.aviso == .guardado && !estado.sinGuardar)
        let id = try #require(estado.visto?.id)
        let hay = try await base.puente.borrador(empresa: empresa, id: id)
        #expect(Numero.mostrar(hay.contenido.items[0].precioUnitario) == precio)
    }

    /// Volver a lo de antes tampoco lo da por guardado: en la base puede estar lo otro.
    @Test func volverALoDeAntesTambienSeGuarda() async throws {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        #expect(await estado.guardar())
        estado.escribir(0, .precio, "60.000")
        await base.puente.fallarAlResponder(falla("sin_espacio"))
        #expect(await !estado.guardar())
        estado.escribir(0, .precio, "50.000")
        #expect(estado.sinGuardar)
        #expect(await estado.guardar())
        let id = try #require(estado.visto?.id)
        let hay = try await base.puente.borrador(empresa: empresa, id: id)
        #expect(hay.contenido.items[0].precioUnitario == "50000")
    }

    /// Si de verdad otra ventana lo cambió después, se sigue preguntando.
    @Test func siOtraVentanaLoCambioDespuesSePregunta() async throws {
        let empresa = try await base.conEmpresa()
        let estado = EstadoEditor(puente: base.puente, empresa: empresa)
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        #expect(await estado.guardar())
        estado.escribir(0, .precio, "60.000")
        await base.puente.fallarAlResponder(falla("sin_espacio"))
        #expect(await !estado.guardar())
        let id = try #require(estado.visto?.id)
        let otra = EstadoEditor(
            puente: base.puente, empresa: empresa,
            visto: try await base.puente.borrador(empresa: empresa, id: id))
        otra.escribir(0, .precio, "90.000")
        #expect(await otra.guardar())
        #expect(await !estado.guardar())
        guard case .otroCambio = estado.aviso else {
            Issue.record("\(estado.aviso)")
            return
        }
    }

    /// El primer borrador, sin empresa: al crearlo y al cambiarlo.
    @Test func elPrimerBorradorTampocoCulpaAOtraVentana() async throws {
        let estado = EstadoBorrador(puente: base.puente, ruta: base.ruta)
        await estado.iniciar()
        estado.escribir(descripcion: " Asesoría ")
        for (precio, despues) in [("50.000", "50.000"), ("60.000", "70.000")] {
            estado.escribir(precio: precio)
            await base.puente.fallarAlResponder(falla("disco_no_responde"))
            #expect(await !estado.guardar())
            estado.escribir(precio: despues)
            #expect(await estado.guardar())
            #expect(estado.aviso == .guardado)
            let hay = try await base.puente.inicio().inicial
            #expect(hay.map { Numero.mostrar($0.contenido.items[0].precioUnitario) } == despues)
        }
    }

    /// «Mis datos» y el cliente usan la misma ficha.
    @Test(arguments: ["Calle Nueva 1", "Calle Nueva 2"])
    func unaFichaSinRespuestaNoCulpaAOtraVentana(direccion: String) async throws {
        let empresa = try await base.conEmpresa()
        let app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.misDatos()
        await app.abriendo?.value
        let ficha = try #require(app.ficha)
        ficha.escribir(.direccion, " Calle Nueva 1 ")
        await base.puente.fallarAlResponder(falla("disco_no_responde"))
        #expect(await !ficha.guardar())
        #expect(ficha.falla == "Falló." && ficha.conflicto == nil)
        ficha.escribir(.direccion, direccion)
        #expect(await ficha.guardar())
        #expect(app.ficha == nil)
        #expect(try await base.puente.empresa(empresa).ficha.direccion == direccion)
    }
}
