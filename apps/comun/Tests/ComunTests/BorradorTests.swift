import Apoyo
import Foundation
import Testing

@testable import Comun

/// La ventana sin dibujarla, con el motor de verdad y una base nueva en una carpeta temporal.
@MainActor
@Suite(.conTope) final class BorradorTests {
    private let carpeta: URL
    private let puente = Puente()
    private var ruta: String { carpeta.appending(path: "getfactura.db").path(percentEncoded: false) }

    init() throws {
        // `armar.sh` pone TMPDIR dentro de `target/`.
        let temporal = ProcessInfo.processInfo.environment["TMPDIR"].map { URL(filePath: $0) }
        carpeta = (temporal ?? FileManager.default.temporaryDirectory)
            .appending(path: "getfactura-\(UUID())")
        try FileManager.default.createDirectory(
            at: carpeta, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    }

    deinit { try? FileManager.default.removeItem(at: carpeta) }

    /// Otra ventana sobre la misma base, o la misma después de cerrar y abrir.
    private func abrir() async -> EstadoBorrador {
        let estado = EstadoBorrador(puente: puente, ruta: ruta)
        await estado.iniciar()
        return estado
    }

    private let empresa = EmpresaNueva(identificador: "11111111-1", nombre: "Ejemplo SpA")

    @Test func guardarCerrarYAbrir() async {
        let estado = await abrir()
        #expect(estado.aviso == .nuevo)
        #expect(!estado.sinGuardar)
        estado.escribir(descripcion: "Asesoría «ñandú»")
        estado.escribir(precio: "50.000")
        #expect(estado.aviso == .sinGuardar)
        #expect(estado.sinGuardar)
        await estado.calculando?.value
        #expect(estado.totales?.total == "59500")
        #expect(await estado.guardar())
        #expect(estado.aviso == .guardado)
        #expect(!estado.sinGuardar)

        let otraVez = await abrir()
        #expect(otraVez.aviso == .guardado)
        #expect(otraVez.descripcion == "Asesoría «ñandú»")
        #expect(otraVez.precio == "50.000")
        #expect(otraVez.totales?.neto == "50000")
        #expect(otraVez.totales?.total == "59500")
    }

    @Test func siFallaNoDiceGuardadoNiPierdeLoEscrito() async {
        let estado = await abrir()
        #expect(await !estado.guardar())
        #expect(estado.campoMalo == .descripcion)
        estado.escribir(descripcion: "Asesoría")
        #expect(await !estado.guardar())
        #expect(estado.campoMalo == .precio)
        estado.escribir(precio: "1.5")
        #expect(await !estado.guardar())
        // Este lo rechaza el motor.
        estado.escribir(precio: "10.000.000.000")
        #expect(await !estado.guardar())
        #expect(estado.aviso == .noGuardado("El precio debe ser menor que 10 mil millones."))
        #expect(estado.descripcion == "Asesoría")
        #expect(estado.precio == "10.000.000.000")
        #expect(estado.sinGuardar)
        #expect(await abrir().aviso == .nuevo)
    }

    @Test func elPrecioPuedeLlevarSignoPeso() async {
        let estado = await abrir()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "$ 150.000.-")
        await estado.calculando?.value
        #expect(estado.totales?.total == "178500")
        #expect(await estado.guardar())
        #expect(estado.precio == "150.000" && !estado.sinGuardar)
    }

    @Test func unPrecioDudosoSeDiceAlSalirDelCampo() async {
        let estado = await abrir()
        estado.salirDelPrecio()
        #expect(estado.precioDudoso == nil, "vacío no es un error")
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "150,000")
        #expect(estado.precioDudoso == nil)
        estado.salirDelPrecio()
        #expect(estado.precioDudoso?.contains("150.000") == true)
        // Al guardar lo dice el aviso, y no dos veces.
        #expect(await !estado.guardar())
        #expect(estado.precioDudoso == nil && estado.campoMalo == .precio)
        estado.salirDelPrecio()
        #expect(estado.precioDudoso == nil)
        estado.escribir(precio: "150.000")
        estado.salirDelPrecio()
        #expect(estado.precioDudoso == nil && estado.campoMalo == nil)
    }

    @Test func dosVentanasNoSePisanCalladas() async {
        let una = await abrir()
        una.escribir(descripcion: "Primero")
        una.escribir(precio: "1.000")
        await una.guardar()
        let otra = await abrir()
        otra.escribir(precio: "2.000")
        #expect(await otra.guardar())

        una.escribir(precio: "3.000")
        #expect(await !una.guardar())
        guard case .otraVentana(let actual?) = una.aviso else {
            Issue.record("\(una.aviso)")
            return
        }
        #expect(actual.contenido.items.first?.precioUnitario == "2000")
        #expect(una.precio == "3.000")
        // Insistir con Enter no pisa nada.
        #expect(await !una.guardar())
        await una.guardarLoMio()
        #expect(una.aviso == .guardado)
        #expect(await abrir().precio == "3.000")

        otra.escribir(precio: "4.000")
        #expect(await !otra.guardar())
        otra.usarLoDeLaOtra()
        #expect(otra.precio == "3.000")
        #expect(!otra.sinGuardar)
    }

    @Test(arguments: [false, true])
    func despuesDeUnChoqueNuncaDiceGuardadoSinElegir(fallaLaBusqueda: Bool) async {
        let una = await abrir()
        una.escribir(descripcion: "Asesoría")
        una.escribir(precio: "1.000")
        #expect(await una.guardar())
        let otra = await abrir()
        otra.escribir(precio: "2.000")
        #expect(await otra.guardar())

        if fallaLaBusqueda { una.leerInicial = { throw ErrorPuente.interno } }
        una.escribir(precio: "3.000")
        #expect(await !una.guardar())
        // Vuelve a lo último que guardó esta ventana, pero en la base hay 2.000.
        una.escribir(precio: "1.000")
        #expect(una.aviso != .guardado)
        #expect(una.sinGuardar)
        #expect(await !una.guardar())
        #expect(una.aviso != .guardado)
        #expect(una.sinGuardar)
        #expect(await abrir().precio == "2.000")
    }

    @Test func guardarMientrasSeGuardaEsperaYNoDejaNadaAfuera() async throws {
        let estado = await abrir()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "1.000")
        // El guardado se detiene en la puerta: siempre hay uno en curso cuando se pide el otro.
        let puerta = Puerta()
        estado.antesDeGuardar = { await puerta.pasar() }
        let primero = Task { await estado.guardar() }
        try await puerta.alguienEspera()
        #expect(estado.aviso == .guardando)
        // Corre recién cuando el de abajo ya está esperando al primero.
        Task { puerta.abrir() }
        #expect(await estado.guardar())
        #expect(await primero.value)

        estado.escribir(precio: "2.000")
        let segundo = Task { await estado.guardar() }
        try await puerta.alguienEspera()
        estado.escribir(precio: "3.000")
        estado.antesDeGuardar = {}
        Task { puerta.abrir() }
        #expect(await estado.guardar())
        _ = await segundo.value
        #expect(estado.aviso == .guardado)
        #expect(await abrir().precio == "3.000")
    }

    @Test func elPrimeroSePuedeMarcarExento() async throws {
        let estado = await abrir()
        #expect(!estado.exento)
        estado.escribir(descripcion: "Clase")
        estado.escribir(precio: "100.000")
        estado.marcar(exento: true)
        #expect(!estado.sePuedeQuitarIva)
        await estado.calculando?.value
        #expect(estado.totales?.total == "100000")
        #expect(await estado.guardar())
        let otra = await abrir()
        #expect(otra.exento && !otra.sinGuardar)
        otra.marcar(exento: false)
        #expect(otra.sinGuardar)
        #expect(await otra.guardar())
        #expect(try await puente.inicio().inicial?.contenido.items[0].impuesto == "iva")
    }

    @Test func guardarDevuelveLoQueLaVentanaNoMuestra() async throws {
        try await puente.abrir(ruta)
        let item = Item(
            descripcion: "Harina 25 kg", cantidad: "3", precioUnitario: "15990",
            descuento: Descuento(tipo: "porcentaje", valor: "10"), impuesto: "iva")
        let exento = Item(
            descripcion: "Servicio exento", cantidad: "1", precioUnitario: "20000",
            impuesto: "exento")
        var contenido = Contenido(
            fecha: "2026-12-24", notas: "Entregar temprano", descuentoGlobal: "5",
            items: [item, exento])
        let guardado = try await puente.guardar(pais: "CL", borrador: contenido, version: nil)
        #expect(guardado.contenido == contenido)
        #expect(guardado.totales.total == "67807")

        let estado = await abrir()
        estado.escribir(descripcion: "Harina 50 kg")
        #expect(await estado.guardar())
        contenido.items[0].descripcion = "Harina 50 kg"
        #expect(try await puente.inicio().inicial?.contenido == contenido)
    }

    /// Lo mío queda con el descuento de la otra ventana. Aunque no se guarde, el total ya lo cuenta.
    @Test func guardarLoMioRecalculaConElDescuentoDeLaOtra() async throws {
        let una = await abrir()
        una.escribir(descripcion: "Primero")
        una.escribir(precio: "1.000")
        #expect(await una.guardar())
        let visto = try #require(try await puente.inicio().inicial)
        var conDescuento = visto.contenido
        conDescuento.descuentoGlobal = "50"
        _ = try await puente.guardar(pais: "CL", borrador: conDescuento, version: visto.version)
        una.escribir(precio: "2.000")
        #expect(await !una.guardar())
        await una.calculando?.value
        #expect(una.totales?.total == "2380")

        await puente.fallarAlResponder(.interno)
        await una.guardarLoMio()
        await una.calculando?.value
        #expect(una.aviso != .guardado)
        #expect(una.totales?.total == "1190")
    }

    @Test func reintentarEmpezarNoCreaDos() async throws {
        let estado = await abrir()
        estado.escribir(descripcion: "Asesoría")
        estado.escribir(precio: "50.000")
        await estado.guardar()
        let pedido = try PedidoEmpezar(empresa: empresa)
        let primero = try await puente.mandar(pedido)
        #expect(primero.borrador != nil)
        #expect(try await puente.mandar(pedido) == primero)
        #expect(try await puente.inicio().inicial == nil)

        // La ventana que quedó con el borrador anterior no lo pierde: lo guarda como nuevo.
        estado.escribir(precio: "60.000")
        #expect(await !estado.guardar())
        #expect(estado.aviso == .otraVentana(nil))
        await estado.guardarLoMio()
        #expect(estado.aviso == .guardado)
        #expect(try await puente.inicio().inicial?.contenido.items.first?.precioUnitario == "60000")
    }

    @Test func siNoAbreDicePorQueYSePuedeReintentar() async throws {
        try Data("mis notas".utf8).write(to: URL(filePath: ruta))
        let estado = await abrir()
        guard case .noAbrio(let motivo) = estado.aviso else {
            Issue.record("\(estado.aviso)")
            return
        }
        #expect(motivo.contains("no es de getfactura"))
        #expect(!estado.seEscribe)
        #expect(await !estado.guardar())
        try FileManager.default.removeItem(atPath: ruta)
        await estado.iniciar()
        #expect(estado.aviso == .nuevo)
    }
}
