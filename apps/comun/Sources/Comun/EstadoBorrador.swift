import Foundation
import Observation

/// Lo que la ventana muestra y lo que hace con el motor.
@MainActor
@Observable
public final class EstadoBorrador {
    public enum Campo: Equatable, Sendable { case descripcion, precio }

    /// Uno a la vez.
    public enum Aviso: Equatable, Sendable {
        case abriendo
        case noAbrio(String)
        case nuevo
        case sinGuardar
        case guardando
        case guardado
        case noGuardado(String)
        /// Falló y no se sabe si quedó: va solo lo que dice el puente.
        case noSeSabe(String)
        /// Lo que hay guardado ahora, o `nil` si ese borrador ya pasó a una empresa.
        case otraVentana(BorradorInicial?)

        /// Lo que se lee cuando falló al guardar.
        public var falla: String? {
            switch self {
            case .noGuardado(let motivo): "No quedó guardado. \(motivo)"
            case .noSeSabe(let motivo): motivo
            default: nil
            }
        }
    }

    private struct Escrito: Equatable {
        var descripcion = ""
        var precio = ""
        var exento = false
    }

    public private(set) var descripcion = ""
    public private(set) var precio = ""
    /// Se vende sin IVA. Va guardado en el ítem.
    public private(set) var exento = false
    public let total = EstadoTotal()
    /// `nil` mientras no se puede calcular.
    public var totales: Totales? { total.totales }
    /// Solo las capturas lo cambian desde afuera.
    public var aviso = Aviso.abriendo {
        didSet { if aviso == .guardando, oldValue != .guardando { guardados += 1 } }
    }
    /// Cuántas veces se guardó. Cada una es otra espera: dos seguidas no se suman.
    public private(set) var guardados = 0
    /// Dónde hay que corregir.
    public private(set) var campoMalo: Campo?
    /// El precio que se dejó y no se entiende. Se dice junto al campo, sin esperar a guardar.
    public private(set) var precioDudoso: String?
    public private(set) var iva = PrecioConIva()

    private let puente: Puente
    private let ruta: String
    private let pais = "CL"
    private var version: Int64?
    /// Lo último guardado. Aquí siguen los datos que la ventana no muestra: fecha, notas,
    /// descuentos y otros ítems. Al guardar se devuelven tal cual.
    private var contenido = Contenido(fecha: Fecha.hoy())
    private var guardado = Escrito()
    /// Otra ventana cambió el borrador y aún no se elige: `guardado` ya no es lo que hay en la base.
    private var vencido = false
    /// Lo que se mandó y no se sabe si quedó.
    private var sinRespuesta: [Contenido] = []
    /// Pidió otro borrador antes de guardar este.
    public private(set) var quiereOtro = false
    private var enCurso: Task<Bool, Never>?
    /// Las pruebas y las capturas esperan aquí el total.
    public var calculando: Task<Void, Never>? { total.pidiendo }
    @ObservationIgnored public private(set) var quitandoIva: Task<Void, Never>?

    /// Las pruebas los cambian: uno para que espere y el otro para que falle.
    @ObservationIgnored public var antesDeGuardar: @MainActor () async -> Void = {}
    @ObservationIgnored public var leerInicial: @MainActor () async throws -> BorradorInicial?

    /// Con la base ya abierta. Dice si hay que seguir aquí, o si ya hay una empresa.
    @ObservationIgnored public var alAbrir: @MainActor () async throws -> Bool = { true }

    public init(puente: Puente, ruta: String) {
        self.puente = puente
        self.ruta = ruta
        leerInicial = { try await puente.inicio().inicial }
    }

    private var escrito: Escrito { Escrito(descripcion: descripcion, precio: precio, exento: exento) }

    /// Si al cerrar se perdería algo.
    public var sinGuardar: Bool { vencido || escrito != guardado }

    public var seEscribe: Bool {
        switch aviso {
        case .abriendo, .noAbrio: false
        default: true
        }
    }

    public var noAbrio: Bool {
        if case .noAbrio = aviso { return true }
        return false
    }

    /// Cómo se hace otro borrador: hasta que hay una empresa, solo existe este.
    public var loQueSigue: String? {
        if aviso == .guardado {
            return "¿A quién se lo cobras? Para agregar el cliente y hacer más borradores, "
                + "faltan tu RUT y tu nombre."
        }
        return quiereOtro ? "Para hacer otro, primero guarda este." : nil
    }

    public func pedirOtro() { quiereOtro = true }

    public func iniciar() async {
        aviso = .abriendo
        iva = PrecioConIva()
        do {
            try await puente.abrir(ruta)
            guard try await alAbrir() else { return }
            if let inicial = try await leerInicial() {
                mostrar(inicial)
            } else {
                aviso = .nuevo
            }
        } catch {
            aviso = .noAbrio(mensaje(error))
        }
    }

    public func escribir(descripcion nueva: String) {
        guard nueva != descripcion else { return }
        descripcion = nueva
        alEscribir()
    }

    public func escribir(precio nuevo: String) {
        guard nuevo != precio else { return }
        precio = nuevo
        iva.escribir()
        alEscribir()
    }

    /// Un exento no lleva IVA que quitar: si ya se le había quitado, vuelve el precio escrito.
    public func marcar(exento nuevo: Bool) {
        guard seEscribe, nuevo != exento else { return }
        if nuevo {
            deshacerIva()
            iva.olvidar()
        }
        exento = nuevo
        alEscribir()
    }

    /// Lo que había quedado sin guardar. A un neto que salió de quitar el IVA no se le ofrece quitarlo
    /// otra vez. `exento` es `nil` si se anotó con una app que no lo sabía: queda como está guardado.
    public func retomar(descripcion: String, precio: String, sinIva: Bool, exento: Bool? = nil) {
        if let exento { marcar(exento: exento) }
        escribir(descripcion: descripcion)
        escribir(precio: precio)
        if sinIva { iva = PrecioConIva() }
    }

    // MARK: segundo plano

    /// La base está cerrada mientras la app no se ve. Lo que se le pida espera a que vuelva.
    private var pausada = false
    /// Por qué no se pudo abrir al volver. Lo escrito sigue aquí.
    public private(set) var noVolvio: String?
    @ObservationIgnored private var pidiendo = 0
    /// Las pruebas miran estos dos: cuántos pedidos esperan a que vuelva, y si el cierre espera a que
    /// termine algo.
    @ObservationIgnored private(set) var esperan: [CheckedContinuation<Void, Never>] = []
    @ObservationIgnored private(set) var cierreEspera = false

    /// Termina lo que esté en curso y cierra la base.
    public func pausar() async {
        // Pudo abrir y no leerse: el candado está tomado igual. «Reintentar» abre desde el principio.
        if noAbrio { return await puente.cerrar() }
        guard seEscribe, !pausada else { return }
        while enCurso != nil || pidiendo > 0 {
            cierreEspera = true
            try? await Task.sleep(for: .milliseconds(5))
        }
        cierreEspera = false
        // Desde aquí ningún pedido parte, y no queda ninguno: el cierre nunca se cruza con uno.
        pausada = true
        await puente.cerrar()
    }

    /// Abre de nuevo. No toca lo escrito. Si no abre, queda dicho en `noVolvio` y se puede repetir.
    public func reanudar() async {
        guard pausada else { return }
        noVolvio = nil
        do {
            try await puente.abrir(ruta)
            pausada = false
        } catch {
            noVolvio = mensaje(error)
        }
        let listos = esperan
        esperan = []
        for uno in listos { uno.resume() }
        // El precio pudo cambiar mientras no abría.
        if !pausada { calcular() }
    }

    /// Todo lo que se le pide a la base después de abrirla pasa por aquí.
    private func conBase<R>(_ pedir: @MainActor () async throws -> R) async throws -> R {
        while pausada, noVolvio == nil { await withCheckedContinuation { esperan.append($0) } }
        if pausada { throw ErrorPuente(code: "no_abrio", message: noVolvio ?? "") }
        pidiendo += 1
        defer { pidiendo -= 1 }
        return try await pedir()
    }

    // MARK: el precio ya incluye IVA

    public var sePuedeQuitarIva: Bool {
        seEscribe && !exento && iva.sePuede(con: precio)
    }
    public var ivaQuitado: Bool {
        if case .puesto = iva.paso(para: precio) { return true }
        return false
    }
    public var eligiendoIva: Bool { iva.eligiendo(con: precio) }

    /// Con un total por elegir, Enter no guarda: hay que elegir o cancelar.
    public func enter() async { if !eligiendoIva { await guardar() } }

    public var cadaUno: Bool { contenido.items.first.map { PrecioConIva.masDeUno($0.cantidad) } ?? false }

    public func quitarIva() {
        guard sePuedeQuitarIva, case .valor(let valor) = Numero.leerMonto(precio) else { return }
        let turno = iva.pedir(precio, valor: valor)
        quitandoIva = Task {
            let respuesta: Result<SinIva, ErrorPuente>
            do {
                respuesta = try await conBase { await puente.sinIva(valor) }
            } catch {
                respuesta = .failure(error as? ErrorPuente ?? .interno)
            }
            guard seEscribe, iva.espera(turno, con: precio) else { return }
            if let exacto = iva.recibir(respuesta) { elegir(neto: exacto) }
        }
    }

    public func elegir(neto opcion: Opcion) {
        let antes = iva.escrito
        escribir(precio: Numero.mostrarMonto(opcion.precio))
        iva.poner(opcion, campo: precio, escrito: antes)
    }

    /// Vuelve lo que escribió la persona.
    public func deshacerIva() {
        guard ivaQuitado else { return }
        escribir(precio: iva.escrito)
        iva.olvidar()
    }

    public func noQuitarIva() { iva.olvidar() }

    /// Vacío todavía no es un error. Si ya se dijo al guardar, no se repite.
    public func salirDelPrecio() {
        guard campoMalo != .precio, !precio.sinOrillas.isEmpty,
            case .error(let problema) = Numero.leerMonto(precio)
        else { return }
        precioDudoso = problema
    }

    /// Si quedó guardado todo lo escrito. Si ya se estaba guardando, espera cómo termina.
    @discardableResult
    public func guardar() async -> Bool {
        guard seEscribe else { return false }
        if let enCurso {
            let quedo = await enCurso.value
            // Lo que se escribió mientras tanto todavía falta.
            return aviso == .sinGuardar ? await guardar() : quedo
        }
        let tarea = Task {
            let quedo = await mandar()
            enCurso = nil
            return quedo
        }
        enCurso = tarea
        return await tarea.value
    }

    private func mandar() async -> Bool {
        if version != nil, !sinGuardar {
            aviso = .guardado
            return true
        }
        if descripcion.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return corregir(.descripcion, "Falta escribir qué vendiste.")
        }
        if precio.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return corregir(.precio, "Falta el precio sin IVA.")
        }
        let valor: String
        switch Numero.leerMonto(precio) {
        case .valor(let leido): valor = leido
        case .error(let problema): return corregir(.precio, problema)
        }

        campoMalo = nil
        precioDudoso = nil
        aviso = .guardando
        let enviado = escrito
        let nuevo = armar(descripcion: descripcion, precio: valor)
        await antesDeGuardar()
        do {
            let respuesta = try await guardarEnElMotor(nuevo)
            if escrito == enviado {
                mostrar(respuesta)
                return true
            }
            // Siguió escribiendo mientras se guardaba: lo nuevo queda en la ventana.
            anotar(respuesta)
            aviso = .sinGuardar
        } catch let error as ErrorPuente where error.code == "version_desactualizada" {
            vencido = true
            await buscarLoDeLaOtra()
        } catch {
            let incierto = (error as? ErrorPuente ?? .interno).esIncierto
            aviso = incierto ? .noSeSabe(mensaje(error)) : .noGuardado(mensaje(error))
        }
        return false
    }

    private func guardarEnElMotor(_ nuevo: Contenido) async throws -> BorradorInicial {
        do {
            let quedo = try await conBase {
                try await puente.guardar(pais: pais, borrador: nuevo, version: version)
            }
            sinRespuesta = []
            return quedo
        } catch {
            let falla = error as? ErrorPuente ?? .interno
            if falla.esIncierto {
                sinRespuesta.append(nuevo)
                // Aunque se vuelva a lo de antes, en la base puede haber otra cosa.
                vencido = true
            }
            // Si lo guardado es lo que se mandó desde aquí, no lo cambió otra ventana.
            guard falla.code == "version_desactualizada", let actual = try? await conBase(leerInicial)
            else { throw error }
            let listo = nuevo.esLoMismo(que: actual.contenido)
            guard listo || sinRespuesta.contains(where: { $0.esLoMismo(que: actual.contenido) })
            else { throw error }
            sinRespuesta = []
            version = actual.version
            return listo ? actual : try await guardarEnElMotor(nuevo)
        }
    }

    /// Después de `.otraVentana`: queda lo escrito aquí, encima de lo que guardó la otra.
    public func guardarLoMio() async {
        guard case .otraVentana(let actual) = aviso else { return }
        if let actual {
            anotar(actual)
        } else {
            version = nil
            contenido = Contenido(fecha: Fecha.hoy())
            guardado = Escrito()
            vencido = false
        }
        aviso = .sinGuardar
        // Los descuentos ahora son los de la otra: si no se guarda, el total ya los cuenta.
        calcular()
        await guardar()
    }

    /// Después de `.otraVentana`: se deja lo escrito aquí y se sigue con lo que guardó la otra.
    public func usarLoDeLaOtra() {
        guard case .otraVentana(let actual?) = aviso else { return }
        iva = PrecioConIva()
        mostrar(actual)
    }

    private func buscarLoDeLaOtra() async {
        do {
            let actual = try await conBase(leerInicial)
            aviso = .otraVentana(actual)
        } catch {
            aviso = .noGuardado(mensaje(error))
        }
    }

    private func corregir(_ campo: Campo, _ problema: String) -> Bool {
        campoMalo = campo
        precioDudoso = nil
        aviso = .noGuardado(problema)
        return false
    }

    private func alEscribir() {
        campoMalo = nil
        precioDudoso = nil
        switch aviso {
        case .guardando, .otraVentana: break
        default: aviso = sinGuardar ? .sinGuardar : (version == nil ? .nuevo : .guardado)
        }
        calcular()
    }

    /// Un precio que no se entiende se dice en su campo, al salir de él.
    private func calcular() {
        guard case .valor(let valor) = Numero.leerMonto(precio) else {
            let falta = precio.sinOrillas.isEmpty && !descripcion.sinOrillas.isEmpty
            return total.quitar(falta ? "Falta el precio." : nil)
        }
        // El motor pide una descripción. Aquí no se guarda nada: es solo para ver el total.
        let borrador = armar(descripcion: "Ítem", precio: valor)
        let pedido = Calculo(items: borrador.items, descuentoGlobal: borrador.descuentoGlobal)
        total.pedir { [weak self, puente, pais] in
            guard let self else { throw ErrorPuente.interno }
            return try await self.conBase { try await puente.calcular(pais: pais, borrador: pedido) }
        } motivo: { [weak self] error in
            self?.mensaje(error) ?? ""
        }
    }

    private func armar(descripcion: String, precio: String) -> Contenido {
        let impuesto = exento ? Item.exento : Item.conIva
        var nuevo = contenido
        if nuevo.items.isEmpty {
            nuevo.items = [
                Item(descripcion: descripcion, cantidad: "1", precioUnitario: precio, impuesto: impuesto)
            ]
        } else {
            nuevo.items[0].descripcion = descripcion
            nuevo.items[0].precioUnitario = precio
            nuevo.items[0].impuesto = impuesto
        }
        return nuevo
    }

    private func anotar(_ inicial: BorradorInicial) {
        version = inicial.version
        vencido = false
        quiereOtro = false
        contenido = inicial.contenido
        let item = inicial.contenido.items.first
        guardado = Escrito(
            descripcion: item?.descripcion ?? "",
            precio: item.map { Numero.mostrarMonto($0.precioUnitario) } ?? "",
            exento: item?.esExento ?? false
        )
    }

    private func mostrar(_ inicial: BorradorInicial) {
        anotar(inicial)
        descripcion = guardado.descripcion
        precio = guardado.precio
        exento = guardado.exento
        total.poner(inicial.totales)
        campoMalo = nil
        precioDudoso = nil
        aviso = .guardado
    }

    /// En esta ventana hay un solo ítem: decir «Ítem 1» no ayuda.
    private func mensaje(_ error: any Error) -> String {
        let texto = (error as? ErrorPuente ?? .interno).message
        let sobra = "Ítem 1: "
        guard contenido.items.count < 2, texto.hasPrefix(sobra) else { return texto }
        let resto = texto.dropFirst(sobra.count)
        return resto.prefix(1).uppercased() + resto.dropFirst()
    }
}
