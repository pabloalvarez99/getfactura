import Apoyo
import Foundation
import Testing

@testable import Comun
@testable import Ventana

@Test func elRutSeOrdenaSoloSiNoHayDuda() {
    for texto in ["11.111.111-1", "11111111-1", "111111111", " 11 111 111 1 ", "11.111.1111"] {
        #expect(Rut.ordenar(texto) == "11.111.111-1", "\(texto)")
    }
    for texto in ["22222229k", "22222229-k", "22.222.229K"] {
        #expect(Rut.ordenar(texto) == "22.222.229-K", "\(texto)")
    }
    for texto in ["1000005-k", "1000005k", "1.000.005K", " 1 000 005 k "] {
        #expect(Rut.ordenar(texto) == "1.000.005-K", "\(texto)")
    }
    for texto in ["", "abc", "11-11-1", "1234567890", "012345678", "1.234,5", "11111111", "100000K", "K"] {
        #expect(Rut.ordenar(texto) == texto)
    }
    #expect(Rut.problema(" ") == "Falta el RUT.")
    #expect(Rut.problema("11.111.111")?.contains("Escribe el RUT con guion y su último dígito") == true)
    #expect(Rut.problema("11.111.111-1") == nil)
}

@Test func laFechaVaYVuelve() throws {
    let dia = try #require(Fecha.leer("2026-02-28"))
    #expect(Fecha.texto(dia) == "2026-02-28")
    #expect(Fecha.mostrar("2026-12-24") == "24-12-2026")
    #expect(Fecha.hoy().count == 10)
}

@MainActor
@Suite(.conTope) struct EditorTests {
    let base: BaseDePrueba
    let empresa: String

    init() async throws {
        base = try BaseDePrueba()
        empresa = try await base.conEmpresa()
    }

    private func nuevo() -> EstadoEditor { EstadoEditor(puente: base.puente, empresa: empresa) }

    private func leer(_ estado: EstadoEditor) async throws -> BorradorVisto {
        let id = try #require(estado.visto?.id)
        return try await base.puente.borrador(empresa: empresa, id: id)
    }

    @Test func dosDatosBastanParaGuardar() async throws {
        let estado = nuevo()
        #expect(!estado.sinGuardar)
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        #expect(estado.sinGuardar)
        await estado.calculando?.value
        #expect(estado.totales?.total == "59500")
        let linea = estado.lineas[0].id
        #expect(await estado.guardar())
        #expect(estado.aviso == .guardado)
        // La misma línea: el foco no se pierde.
        #expect(estado.lineas.map(\.id) == [linea])
        let guardado = try await leer(estado)
        #expect(guardado.contenido.fecha == Fecha.hoy())
        #expect(guardado.contenido.items.first?.cantidad == "1")
        #expect(guardado.faltantes.map(\.campo) == ["cliente"])
        #expect(!estado.sePuedeCompletar)
    }

    @Test func variosItemsYUnoEnBlancoQueNoCuenta() async throws {
        let estado = nuevo()
        _ = estado.agregarLinea()
        _ = estado.agregarLinea()
        estado.escribir(1, .descripcion, "Harina")
        estado.escribir(1, .precio, "15.990")
        estado.escribir(1, .cantidad, "3")
        estado.escribir(2, .descripcion, "Flete")
        estado.escribir(2, .precio, "10.000.000.000")
        #expect(await !estado.guardar())
        // El motor dice «Ítem 2», pero en la ventana es el tercero.
        #expect(estado.error(2, .precio) == "El precio debe ser menor que 10 mil millones.")
        #expect(
            estado.aviso == .noGuardado("Ítem 3: el precio debe ser menor que 10 mil millones."))
        estado.escribir(2, .precio, "2.000")
        #expect(await estado.guardar())
        #expect(try await leer(estado).contenido.items.map(\.descripcion) == ["Harina", "Flete"])
        estado.quitarLinea(estado.lineas[1].id)
        #expect(estado.sinGuardar)
        #expect(await estado.guardar())
        #expect(try await leer(estado).contenido.items.map(\.descripcion) == ["Flete"])
    }

    @Test func losErroresSeMarcanJuntos() async {
        let estado = nuevo()
        #expect(await !estado.guardar())
        #expect(estado.primerError?.campo == .descripcion)
        estado.escribir(0, .precio, "1.5")
        estado.escribir(0, .cantidad, "x")
        #expect(await !estado.guardar())
        #expect(estado.errores.count == 3)
        #expect(estado.visto == nil)
        #expect(estado.sinGuardar)
        estado.escribir(0, .precio, "1.500")
        #expect(estado.error(0, .precio) == nil)
        #expect(estado.errores.count == 2)
    }

    @Test func elPrecioPuedeLlevarSignoPesoYLaCantidadNo() async throws {
        let estado = nuevo()
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "$ 150.000.-")
        await estado.calculando?.value
        #expect(estado.totales?.total == "178500")
        estado.escribir(0, .cantidad, "$1")
        #expect(await !estado.guardar())
        #expect(estado.error(0, .cantidad) != nil && estado.error(0, .precio) == nil)
        estado.escribir(0, .cantidad, "1")
        #expect(await estado.guardar())
        // Queda como se entendió.
        #expect(estado.lineas[0].precio == "150.000")
    }

    @Test func unPrecioConComaYTresCifrasNoSeGuardaCallado() async throws {
        let estado = nuevo()
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "150,000")
        #expect(estado.totales == nil)
        #expect(await !estado.guardar())
        #expect(estado.error(0, .precio)?.contains("150.000") == true)
        #expect(estado.visto == nil)
        // La salida para quien sí usa tres decimales, y sigue sirviendo después de guardar.
        estado.escribir(0, .precio, "150,1250")
        #expect(await estado.guardar())
        estado.escribir(0, .descripcion, "Asesoría larga")
        #expect(await estado.guardar())
        #expect(estado.visto?.contenido.items[0].precioUnitario == "150.125")
    }

    @Test func unNumeroQueNoSeEntiendeSeDiceAlSalir() async throws {
        let estado = nuevo()
        let precio = EstadoEditor.Lugar(linea: estado.lineas[0].id, campo: .precio)
        let cantidad = EstadoEditor.Lugar(linea: estado.lineas[0].id, campo: .cantidad)
        // Pasar por un campo vacío no es un error.
        estado.salir(de: precio)
        #expect(estado.errores.isEmpty)
        estado.escribir(precio, "1.5")
        #expect(estado.errores.isEmpty, "todavía está escribiendo")
        estado.salir(de: precio)
        #expect(estado.errores[precio]?.contains("1,5") == true)
        estado.escribir(cantidad, "dos")
        estado.salir(de: cantidad)
        #expect(estado.errores.count == 2 && estado.aviso == .sinGuardar)
        estado.escribir(precio, "1.500")
        #expect(estado.errores[precio] == nil)
        estado.salir(de: precio)
        #expect(estado.errores[precio] == nil && estado.errores[cantidad] != nil)
    }

    @Test func loQueNoSeVeSeConservaYSeDice() async throws {
        var contenido = Contenido(
            fecha: "2026-12-24", notas: "Entregar temprano", descuentoGlobal: "5",
            items: [
                Item(
                    descripcion: "Harina 25 kg", cantidad: "3", precioUnitario: "15990",
                    descuento: Descuento(tipo: "porcentaje", valor: "10"), impuesto: "iva"),
                Item(
                    descripcion: "Servicio exento", cantidad: "1", precioUnitario: "20000",
                    impuesto: "exento"),
            ])
        let visto = try await base.puente.mandar(
            PedidoConClave<BorradorVisto>(empresa: empresa, borrador: contenido))
        #expect(visto.totales.total == "67807")
        let estado = EstadoEditor(puente: base.puente, empresa: empresa, visto: visto)
        #expect(!estado.sinGuardar)
        for cosa in ["descuentos", "notas"] {
            #expect(estado.loQueNoSeVe?.contains(cosa) == true)
        }
        estado.escribir(0, .descripcion, "Harina 50 kg")
        await estado.calculando?.value
        #expect(estado.totales?.total == "67807")
        #expect(await estado.guardar())
        contenido.items[0].descripcion = "Harina 50 kg"
        #expect(try await leer(estado).contenido == contenido)
        #expect(nuevo().loQueNoSeVe == nil)
    }

    @Test func unItemSeMarcaExentoYSeGuarda() async throws {
        let estado = nuevo()
        estado.escribir(0, .descripcion, "Clase")
        estado.escribir(0, .precio, "100.000")
        let linea = estado.lineas[0].id
        estado.quitarIva(de: linea)
        await estado.quitandoIva?.value
        #expect(estado.lineas[0].precio == "84.034")
        // Sin IVA, el precio es el que se escribió.
        estado.marcar(exento: true, en: linea)
        #expect(estado.lineas[0].precio == "100.000")
        #expect(!estado.sePuedeQuitarIva(estado.lineas[0]))
        await estado.calculando?.value
        #expect(estado.totales?.total == "100000")
        #expect(estado.totales?.titulo == "Total")
        #expect(await estado.guardar())
        #expect(try await leer(estado).contenido.items[0].impuesto == "exento")

        // Desmarcarlo es un cambio, y también se guarda.
        estado.marcar(exento: false, en: linea)
        #expect(estado.sinGuardar)
        #expect(await estado.guardar())
        #expect(try await leer(estado).contenido.items[0].impuesto == "iva")
        #expect(estado.totales?.total == "119000")
        #expect(estado.totales?.titulo == "Total con IVA")
    }

    @Test func clienteCompletoYVolverAEditar() async throws {
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        let estado = nuevo()
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        estado.clientes.escribir(buscar: "almacen")
        await estado.clientes.pidiendo?.value
        #expect(estado.clientes.datos == [cliente])
        estado.elegir(cliente)
        #expect(await estado.guardar())
        #expect(estado.faltantes.isEmpty)
        #expect(estado.sePuedeCompletar)
        #expect(estado.paraQueCompletar?.contains("Sigue siendo un borrador") == true)
        await estado.cambiarEstado(a: .completo)
        #expect(estado.estado == .completo)
        #expect(estado.paraQueCompletar == nil)
        #expect(!estado.seEscribe)
        #expect(await !estado.guardar())
        await estado.cambiarEstado(a: .borrador)
        #expect(estado.seEscribe)
        #expect(estado.cliente == cliente)
    }

    @Test func cambiarClienteSePuedeCancelar() async throws {
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        let estado = nuevo()
        estado.noCambiarCliente()
        #expect(estado.eligiendoCliente, "sin cliente no hay a qué volver")
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        estado.elegir(cliente)
        #expect(await estado.guardar())
        estado.cambiarCliente()
        #expect(estado.eligiendoCliente)
        estado.noCambiarCliente()
        #expect(!estado.eligiendoCliente && estado.cliente == cliente && !estado.sinGuardar)
    }

    @Test func completarGuardaPrimero() async throws {
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        let estado = nuevo()
        #expect(!estado.sePuedeCompletar, "vacío")
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "1.5")
        // Lo que no se puede guardar tampoco se marca.
        #expect(estado.sePuedeCompletar)
        await estado.completar()
        #expect(estado.visto == nil && estado.error(0, .precio) != nil)

        // Falta el cliente: queda guardado, no se marca y se ve qué falta.
        estado.escribir(0, .precio, "50.000")
        await estado.completar()
        #expect(!estado.sinGuardar && estado.estado == .borrador)
        #expect(estado.faltantes.map(\.campo) == ["cliente"])
        #expect(!estado.sePuedeCompletar)
        // Otro cambio no lo arregla: ya se sabe que falta.
        estado.escribir(0, .precio, "60.000")
        #expect(!estado.sePuedeCompletar)

        estado.elegir(cliente)
        #expect(estado.sinGuardar && estado.sePuedeCompletar)
        await estado.completar()
        #expect(estado.estado == .completo && !estado.sinGuardar)
        let guardado = try await leer(estado)
        #expect(guardado.estado == .completo)
        #expect(guardado.contenido.items.first?.precioUnitario == "60000")
    }

    @Test func mientrasSeMarcaComoCompletoNoSeEscribe() async throws {
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        let estado = nuevo()
        estado.escribir(0, .descripcion, "Asesoría")
        estado.escribir(0, .precio, "50.000")
        estado.elegir(cliente)
        #expect(await estado.guardar())
        // El motor ya lo hizo, y la respuesta espera en la puerta: siempre se mira a la mitad.
        let puerta = Puerta()
        await base.puente.retenerRespuesta { await puerta.pasar() }
        let marcando = Task { await estado.completar() }
        try await puerta.alguienEspera()
        #expect(estado.cambiando)
        let (lineas, fecha) = (estado.lineas.count, estado.fecha)
        estado.escribir(0, .precio, "60.000")
        estado.poner(fecha: "2020-01-01")
        #expect(estado.agregarLinea() == nil)
        estado.quitarLinea(estado.lineas[0].id)
        #expect(estado.lineas.count == lineas && estado.fecha == fecha)
        #expect(estado.lineas[0].precio == "50.000", "no se acepta algo que se iba a perder")
        puerta.abrir()
        await marcando.value
        #expect(estado.estado == .completo && !estado.cambiando)

        // Si falla, se sigue escribiendo.
        await estado.cambiarEstado(a: .borrador)
        await base.puente.fallarAlResponder(ErrorPuente(code: "error_interno", message: "Falló."))
        await estado.completar()
        #expect(!estado.cambiando)
        estado.escribir(0, .precio, "70.000")
        #expect(estado.lineas[0].precio == "70.000" && estado.sinGuardar)
    }

    @Test func unCambioPorOtroLadoNoSePisaCallado() async throws {
        let una = nuevo()
        una.escribir(0, .descripcion, "Primero")
        una.escribir(0, .precio, "1.000")
        #expect(await una.guardar())
        let otra = EstadoEditor(puente: base.puente, empresa: empresa, visto: una.visto)
        otra.escribir(0, .precio, "2.000")
        #expect(await otra.guardar())
        una.escribir(0, .precio, "3.000")
        #expect(await !una.guardar())
        guard case .otroCambio = una.aviso else {
            Issue.record("\(una.aviso)")
            return
        }
        // Volver a lo de antes no lo deja por guardado.
        una.escribir(0, .precio, "1.000")
        #expect(una.sinGuardar)
        await una.guardarLoMio()
        #expect(una.aviso == .guardado)
        #expect(try await leer(una).contenido.items.first?.precioUnitario == "1000")
        otra.escribir(0, .precio, "4.000")
        #expect(await !otra.guardar())
        otra.usarLoGuardado()
        #expect(otra.lineas.map(\.precio) == ["1.000"])
        #expect(!otra.sinGuardar)
    }

    /// Lo mío queda con el descuento de la otra ventana. Aunque no se guarde, el total ya lo cuenta.
    @Test func guardarLoMioRecalculaConElDescuentoDeLaOtra() async throws {
        let una = nuevo()
        una.escribir(0, .descripcion, "Primero")
        una.escribir(0, .precio, "1.000")
        #expect(await una.guardar())
        let visto = try #require(una.visto)
        var conDescuento = visto.contenido
        conDescuento.descuentoGlobal = "50"
        _ = try await base.puente.editar(
            empresa: empresa, id: visto.id, borrador: conDescuento, version: visto.version)
        una.escribir(0, .precio, "2.000")
        #expect(await !una.guardar())
        await una.calculando?.value
        #expect(una.totales?.total == "2380")

        await base.puente.fallarAlResponder(.interno)
        await una.guardarLoMio()
        await una.calculando?.value
        #expect(una.aviso != .guardado)
        #expect(una.totales?.total == "1190")
    }

    /// Otra ventana lo completó: lo mío queda, y el borrador vuelve a editarse.
    @Test func guardarLoMioSobreUnoCompletoNoPierdeNada() async throws {
        let empresa = self.empresa
        let cliente = try await base.puente.mandar(
            PedidoConClave<Cliente>(empresa: empresa, cliente: .almacen))
        let una = nuevo()
        una.escribir(0, .descripcion, "Primero")
        una.escribir(0, .precio, "1.000")
        una.elegir(cliente)
        #expect(await una.guardar())
        let otra = EstadoEditor(puente: base.puente, empresa: empresa, visto: una.visto)
        await otra.cambiarEstado(a: .completo)
        #expect(otra.estado == .completo)

        una.escribir(0, .precio, "3.000")
        #expect(await !una.guardar())
        await una.guardarLoMio()
        #expect(una.aviso == .guardado)
        #expect(una.estado == .borrador && una.visto?.id == otra.visto?.id)
        #expect(try await leer(una).contenido.items.first?.precioUnitario == "3000")
    }

    /// Otra ventana lo descartó: eso es final, y lo mío queda en uno nuevo.
    @Test func guardarLoMioSobreUnoDescartadoHaceUnoNuevo() async throws {
        let una = nuevo()
        una.escribir(0, .descripcion, "Primero")
        una.escribir(0, .precio, "1.000")
        #expect(await una.guardar())
        let otra = EstadoEditor(puente: base.puente, empresa: empresa, visto: una.visto)
        await otra.cambiarEstado(a: .descartado)

        una.escribir(0, .precio, "3.000")
        #expect(await !una.guardar())
        await una.guardarLoMio()
        #expect(una.aviso == .guardado && !una.sinGuardar)
        #expect(una.visto?.id != otra.visto?.id)
        #expect(try await leer(una).contenido.items.first?.precioUnitario == "3000")
        #expect(try await leer(otra).estado == .descartado)
    }

    @Test func seVeDeDondeSaleElTotal() async throws {
        let harina = Item(
            descripcion: "Harina 25 kg", cantidad: "3", precioUnitario: "15990",
            descuento: Descuento(tipo: "porcentaje", valor: "10"), impuesto: "iva")
        let exento = Item(
            descripcion: "Servicio exento", cantidad: "1", precioUnitario: "20000",
            impuesto: "exento")
        let visto = try await base.puente.mandar(
            PedidoConClave<BorradorVisto>(
                empresa: empresa,
                borrador: Contenido(descuentoGlobal: "5", items: [harina, exento])))
        let estado = EstadoEditor(puente: base.puente, empresa: empresa, visto: visto)
        // Los del ejemplo del contrato, sección 8.
        #expect(
            estado.totales?.detalle == [
                "Subtotal: $63.173", "Descuento global: −$3.159", "Neto: $41.014",
                "Exento: $19.000", "IVA 19 %: $7.793",
            ])
        #expect(
            estado.lineas.map { estado.rebaja(de: $0.id) }
                == ["Descuento: −$4.797. Queda en $43.173.", nil])
    }

    @Test func repetirElMismoPedidoNoCreaDos() async throws {
        let pedido = try PedidoConClave<BorradorVisto>(
            empresa: empresa, borrador: Contenido(fecha: "2026-12-24"))
        let uno = try await base.puente.mandar(pedido)
        #expect(try await base.puente.mandar(pedido).id == uno.id)
        let lista = try await base.puente.borradores(
            empresa: empresa, estado: nil, buscar: "", pagina: 1)
        #expect(lista.datos.count == 1)
    }

    @Test func enUnaFichaNuevaEnterPasaPorTodoAntesDeGuardar() {
        let ficha = EstadoFicha(titulo: "Mis datos") { _, _ in }
        var paso: [EstadoFicha.Campo] = [ficha.primerCampo]
        while let siguiente = ficha.siguiente(a: paso[paso.count - 1]), paso.count < 9 {
            paso.append(siguiente)
        }
        #expect(paso == [.identificador, .nombre, .actividad, .direccion, .localidad])
        // Los opcionales no se piden, pero desde ahí también se guarda.
        #expect(ficha.siguiente(a: .correo) == nil && ficha.siguiente(a: .telefono) == nil)
    }

    @Test func laFichaMarcaTodoJuntoYUsaLosErroresDelMotor() async throws {
        let puente = base.puente
        let empresa = self.empresa
        let ficha = EstadoFicha(titulo: "Crear cliente") { ficha, _ in
            _ = try await puente.mandar(
                PedidoConClave<Cliente>(empresa: empresa, cliente: ficha))
        }
        #expect(await !ficha.guardar())
        #expect(ficha.errores.count == 2)
        #expect(ficha.primerError == .identificador)
        // Quien factura como persona tiene que saber qué va ahí.
        #expect(EstadoFicha.Campo.nombre.etiqueta == "Nombre o razón social")
        #expect(EstadoFicha.Campo.nombre.ayuda.contains("Una persona pone su nombre completo"))
        #expect(ficha.errores[.nombre] == "Falta el nombre o la razón social.")
        ficha.escribir(.identificador, "22222222-3")
        ficha.escribir(.nombre, "Almacén Inventado Ltda.")
        #expect(await !ficha.guardar())
        #expect(ficha.errores[.identificador] != nil)
        ficha.escribir(.identificador, "222222222")
        #expect(await ficha.guardar())
        #expect(ficha.texto(.identificador) == "22.222.222-2")
        // Repetido: queda junto al RUT.
        #expect(await !ficha.guardar())
        #expect(ficha.errores.keys.map(\.etiqueta) == ["RUT"])
    }
}
