import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

/// Lo que falta para completar un borrador se arregla desde el mismo borrador.
@MainActor
@Suite(.conTope) struct CompletarTests {
    let base: BaseDePrueba
    let app: EstadoApp

    /// Una empresa y un cliente con lo mínimo, y un borrador guardado y abierto.
    init() async throws {
        base = try BaseDePrueba()
        let empresa = try await base.conEmpresa(
            Ficha(identificador: "11111111-1", nombre: "Ejemplo SpA"))
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(
                empresa: empresa,
                cliente: Ficha(identificador: "22222222-2", nombre: "Almacén Inventado Ltda.")))
        app = EstadoApp(puente: base.puente, ruta: base.ruta)
        await app.iniciar()
        app.ir(a: .nuevo)
        let editor = try #require(app.editor)
        editor.escribir(0, .descripcion, "Asesoría")
        editor.escribir(0, .precio, "50.000")
        editor.elegir(cliente)
        #expect(await editor.guardar())
    }

    private func faltan(_ quien: String) -> Int {
        app.editor?.faltantes.filter { $0.campo.hasPrefix("\(quien).") }.count ?? -1
    }

    private func abrirMisDatos() async throws -> EstadoFicha {
        app.misDatos()
        await app.abriendo?.value
        return try #require(app.ficha)
    }

    private func completar(_ ficha: EstadoFicha) {
        ficha.escribir(.actividad, "Diseño gráfico")
        ficha.escribir(.direccion, "Calle Inventada 123")
        ficha.escribir(.localidad, "Ñuñoa")
    }

    @Test func misDatosTambienDesdeLaLista() async throws {
        app.ir(a: .lista)
        #expect(app.editor == nil && app.sePuedenVerMisDatos)
        let ficha = try await abrirMisDatos()
        ficha.escribir(.nombre, "Ejemplo Tres SpA")
        #expect(await ficha.guardar())
        #expect(app.ficha == nil && app.empresa?.nombre == "Ejemplo Tres SpA")
    }

    @Test func misDatosSeCompletanYLoEscritoSigue() async throws {
        let editor = try #require(app.editor)
        #expect(faltan("empresa") == 3)
        editor.escribir(0, .precio, "75.000")

        let ficha = try await abrirMisDatos()
        #expect(!ficha.sinGuardar)
        #expect(ficha.texto(.identificador) == "11.111.111-1")
        // Parte en lo que falta, y Enter pasa por cada vacío antes de guardar.
        #expect(ficha.primerCampo == .actividad)
        #expect(ficha.siguiente(a: .actividad) == .direccion)
        completar(ficha)
        #expect(ficha.siguiente(a: .actividad) == nil)
        ficha.escribir(.nombre, "Ejemplo Dos SpA")
        #expect(app.sinGuardar)
        #expect(await ficha.guardar())

        #expect(app.ficha == nil)
        #expect(app.empresa?.nombre == "Ejemplo Dos SpA")
        #expect(app.editor === editor)
        #expect(faltan("empresa") == 0)
        #expect(editor.lineas[0].precio == "75.000")
        #expect(editor.aviso == .sinGuardar)
        #expect(await editor.guardar())
        #expect(editor.visto?.contenido.items.first?.precioUnitario == "75000")
    }

    @Test func siOtraVentanaCambioMisDatosNoSePisan() async throws {
        let empresa = try #require(app.empresa?.id)
        let ficha = try await abrirMisDatos()
        completar(ficha)
        let antes = try await base.puente.empresa(empresa)
        var otra = antes.ficha
        otra.telefono = "+56 2 2345"
        _ = try await base.puente.editar(empresa: empresa, ficha: otra, version: antes.version)

        #expect(await !ficha.guardar())
        #expect(ficha.conflicto?.ficha.telefono == "+56 2 2345")
        #expect(ficha.texto(.actividad) == "Diseño gráfico")
        #expect(app.ficha === ficha)
        // Insistir con Enter no pisa nada.
        #expect(await !ficha.guardar())
        #expect(try await base.puente.empresa(empresa).ficha == otra)

        ficha.usarLoGuardado()
        #expect(ficha.texto(.telefono) == "+56 2 2345")
        #expect(ficha.texto(.actividad) == "")
        #expect(!ficha.sinGuardar)
        completar(ficha)
        #expect(await ficha.guardar())
        #expect(try await base.puente.empresa(empresa).ficha.telefono == "+56 2 2345")
    }

    @Test func despuesDelChoqueSePuedeGuardarLoMio() async throws {
        let empresa = try #require(app.empresa?.id)
        let ficha = try await abrirMisDatos()
        completar(ficha)
        let antes = try await base.puente.empresa(empresa)
        _ = try await base.puente.editar(
            empresa: empresa, ficha: antes.ficha, version: antes.version)
        #expect(await !ficha.guardar())
        #expect(await ficha.guardarLoMio())
        #expect(try await base.puente.empresa(empresa).ficha.localidad == "Ñuñoa")
        #expect(app.ficha == nil)
    }

    @Test func elClienteSeCorrigeYLoEscritoSigue() async throws {
        let editor = try #require(app.editor)
        #expect(faltan("cliente") == 3)
        editor.escribir(0, .descripcion, "Asesoría de marca")
        app.verCliente()
        await app.abriendo?.value
        let ficha = try #require(app.ficha)
        #expect(ficha.texto(.nombre) == "Almacén Inventado Ltda.")
        completar(ficha)
        ficha.escribir(.nombre, "Almacén Dos Ltda.")
        #expect(await ficha.guardar())
        #expect(app.ficha == nil)
        #expect(editor.cliente?.nombre == "Almacén Dos Ltda.")
        #expect(faltan("cliente") == 0)
        #expect(editor.lineas[0].descripcion == "Asesoría de marca")
        #expect(editor.sinGuardar)
    }

    @Test func siOtraVentanaCambioElClienteNoSePisa() async throws {
        let empresa = try #require(app.empresa?.id)
        let id = try #require(app.editor?.cliente?.id)
        app.verCliente()
        await app.abriendo?.value
        let ficha = try #require(app.ficha)
        completar(ficha)
        let antes = try await base.puente.cliente(empresa: empresa, id: id)
        var otra = antes.ficha
        otra.correo = "compras@ejemplo.invalid"
        _ = try await base.puente.editar(
            empresa: empresa, cliente: id, ficha: otra, version: antes.version)
        #expect(await !ficha.guardar())
        #expect(ficha.conflicto != nil)
        #expect(ficha.texto(.localidad) == "Ñuñoa")
        #expect(try await base.puente.cliente(empresa: empresa, id: id).ficha == otra)
    }

    @Test func unBorradorCompletoSigueCompletoYDiceLoQueFalta() async throws {
        let editor = try #require(app.editor)
        completar(try await abrirMisDatos())
        #expect(await app.ficha?.guardar() == true)
        app.verCliente()
        await app.abriendo?.value
        completar(try #require(app.ficha))
        #expect(await app.ficha?.guardar() == true)
        #expect(editor.sePuedeCompletar)
        await editor.cambiarEstado(a: .completo)
        #expect(editor.estado == .completo)

        app.verCliente()
        await app.abriendo?.value
        app.ficha?.escribir(.localidad, "")
        #expect(await app.ficha?.guardar() == true)
        #expect(editor.estado == .completo)
        #expect(faltan("cliente") == 1)
    }

    @Test func conOtroClienteNoSeDiceLoQueLeFaltabaAlAnterior() throws {
        let editor = try #require(app.editor)
        editor.elegir(Cliente(id: "otro", nombre: "Otro", identificador: "1-9"))
        #expect(faltan("cliente") == 0)
        #expect(faltan("empresa") == 3)
    }

    @Test func descartarEsFinalYSeSigueViendoConSuEstado() async throws {
        let editor = try #require(app.editor)
        // Con algo sin guardar no se ofrece: se perdería sin decirlo.
        editor.escribir(0, .precio, "75.000")
        #expect(!editor.sePuedeDescartar)
        #expect(await editor.guardar())
        #expect(editor.sePuedeDescartar)
        await editor.cambiarEstado(a: .descartado)
        #expect(editor.estado == .descartado)
        #expect(!editor.seEscribe && !editor.sePuedeDescartar && !editor.sePuedeCompletar)
        #expect(editor.faltantes.isEmpty)

        app.ir(a: .lista)
        let lista = try #require(app.lista)
        await lista.pidiendo?.value
        #expect(lista.datos.isEmpty)
        // No se dice «todavía no tienes»: están ahí.
        #expect(app.hayDescartados)
        #expect(lista.porQueVacia(hayDescartados: app.hayDescartados).hasPrefix("Todos tus borradores"))
        lista.mostrar(estado: .descartado)
        await lista.pidiendo?.value
        #expect(lista.datos.map(\.estado.nombre) == ["Descartado"])
    }

    @Test func unBorradorNuevoNoSePuedeDescartar() {
        app.ir(a: .nuevo)
        #expect(app.editor?.sePuedeDescartar == false)
    }

    @Test func siCambioEnOtraVentanaNoSeDescartaSinMirarlo() async throws {
        let editor = try #require(app.editor)
        let empresa = try #require(app.empresa?.id)
        let otra = EstadoEditor(puente: base.puente, empresa: empresa, visto: editor.visto)
        otra.escribir(0, .precio, "90.000")
        #expect(await otra.guardar())
        await editor.cambiarEstado(a: .descartado)
        #expect(editor.estado == .borrador)
        #expect(editor.lineas.map(\.precio) == ["90.000"])
        guard case .noGuardado = editor.aviso else {
            Issue.record("\(editor.aviso)")
            return
        }
        // Visto lo último, se puede decidir de nuevo.
        #expect(editor.sePuedeDescartar)
        await editor.cambiarEstado(a: .descartado)
        #expect(editor.estado == .descartado)
    }

    /// La ventana lo dice si demora: tiene que saber qué se abre, y olvidarlo al terminar.
    @Test func seSabeQueSeEstaAbriendo() async throws {
        let id = try #require(app.editor?.visto?.id)
        app.misDatos()
        #expect(app.esperando == "«Mis datos»")
        await app.abriendo?.value
        #expect(app.ficha != nil && app.esperando == nil)
        app.cerrarFicha()

        app.ir(a: .borrador(id))
        #expect(app.esperando == "el borrador")
        let vieja = app.abriendo
        app.verCliente()
        #expect(app.esperando == "la ficha del cliente")
        await vieja?.value
        await app.abriendo?.value
        #expect(app.ficha != nil && app.esperando == nil)
        app.cerrarFicha()

        // Se fue a otra parte: ya no se espera, y lo viejo no se abre.
        app.ir(a: .borrador(id))
        let otra = app.abriendo
        app.ir(a: .lista)
        #expect(app.esperando == nil)
        await otra?.value
        #expect(app.editor == nil && app.esperando == nil)
    }

    /// Con la base cerrada nada responde. Dice qué era, y «Reintentar» abre eso mismo.
    @Test func loQueNoSeAbreSeDiceYSeReintenta() async throws {
        let id = try #require(app.editor?.visto?.id)
        func fallo(_ que: String) async throws {
            let falla = try #require(app.falla)
            #expect(falla.que == que && !falla.motivo.isEmpty && app.esperando == nil)
            // Como el cartel, que al apretar un botón se va.
            app.falla = nil
            try await base.puente.abrir(base.ruta)
            app.reintentar(falla, tras: .zero)
            await app.abriendo?.value
            #expect(app.falla == nil)
        }
        await base.puente.cerrar()
        app.verCliente()
        await app.abriendo?.value
        try await fallo("la ficha del cliente")
        #expect(app.ficha?.titulo == "Cliente")
        app.cerrarFicha()

        await base.puente.cerrar()
        await app.verPrevia()
        try await fallo("la vista previa")
        #expect(app.previa?.borrador.id == id)
        app.previa = nil

        app.ir(a: .lista)
        await base.puente.cerrar()
        app.ir(a: .borrador(id))
        await app.abriendo?.value
        try await fallo("el borrador")
        #expect(app.editor?.visto?.id == id)
    }

    /// La vista previa falla cuando ya se está en otro borrador: no se dice nada, y nada se abre.
    @Test func laFallaDeUnoQueYaNoEstaNoSeDice() async throws {
        // Se detiene en la puerta: siempre falla después de irse, por rápido que conteste.
        let puerta = Puerta()
        await base.puente.retenerRespuesta { await puerta.pasar() }
        await base.puente.cerrar()
        let pedida = Task { await app.verPrevia() }
        try await puerta.alguienEspera()
        #expect(app.esperando == "la vista previa")
        app.ir(a: .nuevo)
        puerta.abrir()
        await pedida.value
        #expect(app.falla == nil && app.previa == nil && app.esperando == nil)
    }

    /// Aunque el cartel siga ahí, «Reintentar» no muestra ni imprime el que está abierto ahora.
    @Test func reintentarNuncaTomaOtroBorrador() async throws {
        let impresos = Caja<[Documento]>([])
        app.alImprimir = { impresos.valor.append($0) }
        await base.puente.cerrar()
        await app.verPrevia()
        let deVer = try #require(app.falla)
        await app.imprimir()
        let deImprimir = try #require(app.falla)
        try await base.puente.abrir(base.ruta)

        // En el mismo, sí.
        app.reintentar(deImprimir, tras: .zero)
        await app.abriendo?.value
        #expect(impresos.valor.count == 1)

        app.ir(a: .nuevo)
        let otro = try #require(app.editor)
        otro.escribir(0, .descripcion, "Otro")
        otro.escribir(0, .precio, "1.000")
        #expect(await otro.guardar())
        for falla in [deVer, deImprimir] {
            app.reintentar(falla, tras: .zero)
            await app.abriendo?.value
        }
        #expect(app.previa == nil && impresos.valor.count == 1)
    }

    /// Entre apretar «Reintentar» y que empiece se pide otra cosa: vale lo último.
    @Test func loQueSePideDespuesLeGanaAlReintento() async throws {
        let id = try #require(app.editor?.visto?.id)
        app.ir(a: .nuevo)
        await base.puente.cerrar()
        app.ir(a: .borrador(id))
        await app.abriendo?.value
        let falla = try #require(app.falla)
        try await base.puente.abrir(base.ruta)

        app.reintentar(falla, tras: .zero)
        var viejo = app.abriendo
        app.ir(a: .nuevo)
        let nuevo = try #require(app.editor)
        await viejo?.value
        #expect(app.editor === nuevo && nuevo.visto == nil)

        // Con algo sin guardar se pregunta, y mientras tanto tampoco se abre nada.
        let preguntas = Caja(0)
        app.alPreguntar = { _ in preguntas.valor += 1 }
        nuevo.escribir(0, .descripcion, "Sin guardar")
        app.reintentar(falla, tras: .zero)
        viejo = app.abriendo
        app.ir(a: .lista)
        await viejo?.value
        #expect(preguntas.valor == 1)
        #expect(app.editor === nuevo && nuevo.lineas[0].descripcion == "Sin guardar")

        // Solo escribir también cuenta: el reintento pregunta antes de abrir encima.
        app.reintentar(falla, tras: .zero)
        await app.abriendo?.value
        #expect(preguntas.valor == 2 && app.editor === nuevo)

        // Y si nadie pide nada, se abre.
        nuevo.escribir(0, .descripcion, "")
        app.reintentar(falla, tras: .zero)
        await app.abriendo?.value
        #expect(app.editor?.visto?.id == id)
    }
}
