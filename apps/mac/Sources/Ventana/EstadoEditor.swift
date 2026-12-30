import Comun
import Foundation
import Observation

/// Un borrador de la empresa: cliente, fecha e ítems. Lo que no se muestra se devuelve tal cual.
@MainActor
@Observable
final class EstadoEditor {
    enum Campo: Hashable { case descripcion, precio, cantidad }

    struct Lugar: Hashable {
        var linea: UUID
        var campo: Campo
    }

    struct Linea: Identifiable {
        let id = UUID()
        var descripcion = ""
        var precio = ""
        var cantidad = "1"
        /// Se vende sin IVA.
        fileprivate(set) var exento = false
        /// El ítem guardado: aquí sigue su descuento.
        fileprivate(set) var base: Item?
        fileprivate(set) var iva = PrecioConIva()

        var eligiendoIva: Bool { iva.eligiendo(con: precio) }
        /// A un ítem exento no se le quita nada.
        var llevaIva: Bool { !exento }
        var ivaQuitado: Bool {
            if case .puesto = iva.paso(para: precio) { return true }
            return false
        }

        /// Está como se puso: no se guarda, no se calcula y no es un error.
        var enBlanco: Bool {
            base == nil && descripcion.sinOrillas.isEmpty && precio.sinOrillas.isEmpty
                && cantidad.sinOrillas == "1" && !exento
        }

        fileprivate mutating func poner(_ item: Item) {
            descripcion = item.descripcion
            precio = Numero.mostrarMonto(item.precioUnitario)
            cantidad = Numero.mostrar(item.cantidad)
            exento = item.esExento
            base = item
        }
    }

    /// Uno a la vez.
    enum Aviso: Equatable {
        case nuevo
        case sinGuardar
        case guardando
        case guardado
        case noGuardado(String)
        /// Falló y no se sabe si quedó: va solo lo que dice el puente.
        case noSeSabe(String)
        /// Lo guardado cambió por otro lado: hay que elegir.
        case otroCambio(BorradorVisto)

        /// Lo que se lee cuando falló al guardar.
        var falla: String? {
            switch self {
            case .noGuardado(let motivo): "No quedó guardado. \(motivo)"
            case .noSeSabe(let motivo): motivo
            default: nil
            }
        }
    }

    private struct Escrito: Equatable {
        var cliente: String?
        var fecha: String?
        var lineas: [[String]]
    }

    static let maximoDeItems = 100

    private(set) var lineas: [Linea] = [Linea()]
    private(set) var cliente: Cliente?
    private(set) var fecha: String?
    /// Si se está buscando un cliente.
    private(set) var eligiendoCliente = true
    /// Cuál se abrió al último, si el total por elegir o el cambio de cliente.
    private var ivaAlUltimo = false
    private(set) var errores: [Lugar: String] = [:]
    let total = EstadoTotal()
    /// `nil` mientras no se puede calcular.
    var totales: Totales? { total.totales }
    private(set) var aviso = Aviso.nuevo {
        didSet { if aviso == .guardando, oldValue != .guardando { guardados += 1 } }
    }
    /// Cuántas veces se guardó. Cada una es otra espera: dos seguidas no se suman.
    private(set) var guardados = 0
    /// Mientras se marca como completo o se descarta no se escribe: al terminar se perdería.
    private(set) var cambiando = false
    /// Lo último que respondió el motor. `nil` si todavía no se guarda.
    private(set) var visto: BorradorVisto?
    let clientes: EstadoBusqueda<Cliente>

    private let puente: Puente
    private let empresa: String
    private var contenido = Contenido()
    private var guardado = Escrito(cliente: nil, fecha: nil, lineas: [])
    private var vencido = false
    /// Un borrador nuevo que se mandó y no se sabe si quedó: se repite igual, y así no quedan dos.
    private var pendiente: PedidoConClave<BorradorVisto>?
    /// Lo que se mandó y no se sabe si quedó.
    private var sinRespuesta: [Contenido] = []
    private var enCurso: Task<Bool, Never>?
    /// Las pruebas esperan aquí el total.
    var calculando: Task<Void, Never>? { total.pidiendo }
    @ObservationIgnored private(set) var quitandoIva: Task<Void, Never>?
    /// La última línea donde se escribió: a esa se refiere el menú.
    var lineaActiva: UUID?

    /// Sin `visto`, es uno nuevo con la fecha de hoy.
    init(puente: Puente, empresa: String, visto: BorradorVisto? = nil) {
        self.puente = puente
        self.empresa = empresa
        clientes = EstadoBusqueda { buscar, _, pagina in
            try await puente.clientes(empresa: empresa, buscar: buscar, pagina: pagina)
        }
        if let visto {
            mostrar(visto)
        } else {
            fecha = Fecha.hoy()
            guardado = escrito
        }
    }

    // MARK: lo que se mira

    var estado: EstadoDeBorrador { visto?.estado ?? .borrador }
    var seEscribe: Bool { estado == .borrador }
    /// Si al salir se perdería algo.
    var sinGuardar: Bool { seEscribe && (vencido || escrito != guardado) }
    /// Los del último guardado. Lo del cliente no vale si después se eligió otro.
    var faltantes: [Faltante] {
        guard let visto, estado != .descartado else { return [] }
        if cliente?.id == visto.cliente?.id { return visto.faltantes }
        return visto.faltantes.filter { !$0.campo.hasPrefix("cliente") }
    }
    /// También con cambios sin guardar: `completar` los guarda primero. No si ya se sabe que falta
    /// algo de la empresa o del cliente.
    var sePuedeCompletar: Bool {
        guard seEscribe, aviso != .guardando else { return false }
        if case .otroCambio = aviso { return false }
        if sinGuardar {
            return !faltantes.contains {
                $0.campo.hasPrefix("empresa") || $0.campo.hasPrefix("cliente")
            }
        }
        return visto?.faltantes.isEmpty == true
    }
    /// Va junto a «Marcar como completo», y se va con él.
    var paraQueCompletar: String? {
        sePuedeCompletar ? "Marcarlo como completo sirve para saber cuáles están listos. Sigue siendo un borrador." : nil
    }
    /// Con lo escrito ya guardado: así no se pierde nada sin decirlo.
    var sePuedeDescartar: Bool {
        guard visto != nil, estado != .descartado, !sinGuardar else { return false }
        if case .otroCambio = aviso { return false }
        return aviso != .guardando
    }
    var primerError: Lugar? {
        for linea in lineas {
            for campo in [Campo.descripcion, .precio, .cantidad] {
                let lugar = Lugar(linea: linea.id, campo: campo)
                if errores[lugar] != nil { return lugar }
            }
        }
        return nil
    }

    /// Lo que este borrador tiene y la ventana no muestra.
    var loQueNoSeVe: String? {
        var cosas: [String] = []
        if contenido.descuentoGlobal != nil || lineas.contains(where: { $0.base?.descuento != nil }) {
            cosas.append("descuentos")
        }
        if !contenido.notas.isEmpty { cosas.append("notas") }
        guard !cosas.isEmpty else { return nil }
        return "Este borrador también tiene: \(cosas.joined(separator: ", ")). "
            + "Aquí no se cambian, pero se guardan igual."
    }

    private var escrito: Escrito {
        Escrito(
            cliente: cliente?.id, fecha: fecha,
            lineas: lineas.filter { !$0.enBlanco }.map {
                [$0.descripcion, $0.precio, $0.cantidad, $0.exento ? Item.exento : Item.conIva]
            })
    }

    /// El descuento de un ítem, calculado por el motor. Con solo el precio, el total no se entiende.
    func rebaja(de linea: UUID) -> String? {
        let llenas = lineas.filter { !$0.enBlanco }
        guard let totales, totales.lineas.count == llenas.count,
            let lugar = llenas.firstIndex(where: { $0.id == linea })
        else { return nil }
        let suya = totales.lineas[lugar]
        guard !Numero.esCero(suya.descuento) else { return nil }
        let menos = Numero.dinero(suya.descuento, moneda: totales.moneda)
        return "Descuento: −\(menos). Queda en \(Numero.dinero(suya.importe, moneda: totales.moneda))."
    }

    // MARK: escribir

    func texto(_ lugar: Lugar) -> String {
        guard let linea = lineas.first(where: { $0.id == lugar.linea }) else { return "" }
        return switch lugar.campo {
        case .descripcion: linea.descripcion
        case .precio: linea.precio
        case .cantidad: linea.cantidad
        }
    }

    func escribir(_ lugar: Lugar, _ nuevo: String) {
        guard !cambiando, let i = lineas.firstIndex(where: { $0.id == lugar.linea }) else { return }
        switch lugar.campo {
        case .descripcion where lineas[i].descripcion != nuevo: lineas[i].descripcion = nuevo
        case .precio where lineas[i].precio != nuevo: lineas[i].precio = nuevo
        case .cantidad where lineas[i].cantidad != nuevo: lineas[i].cantidad = nuevo
        default: return
        }
        if lugar.campo == .precio { lineas[i].iva.escribir() }
        errores[lugar] = nil
        alCambiar()
    }

    /// Un exento no lleva IVA que quitar: si ya se le había quitado, vuelve el precio escrito.
    func marcar(exento nuevo: Bool, en id: UUID) {
        guard seEscribe, !cambiando, let i = lineas.firstIndex(where: { $0.id == id }),
            lineas[i].exento != nuevo
        else { return }
        if nuevo {
            deshacerIva(de: id)
            lineas[i].iva.olvidar()
        }
        lineas[i].exento = nuevo
        alCambiar()
    }

    // MARK: el precio ya incluye IVA

    func sePuedeQuitarIva(_ linea: Linea) -> Bool {
        seEscribe && !cambiando && linea.llevaIva && linea.iva.sePuede(con: linea.precio)
    }

    func cadaUno(_ linea: Linea) -> Bool {
        guard case .valor(let cantidad) = Numero.leer(linea.cantidad) else { return false }
        return PrecioConIva.masDeUno(cantidad)
    }

    /// La del menú. Con varias, hasta que no se entra a una no se sabe cuál.
    var lineaDelMenu: Linea? {
        lineas.first { $0.id == lineaActiva } ?? (lineas.count == 1 ? lineas[0] : nil)
    }

    var eligiendoIva: Bool { lineas.contains { $0.eligiendoIva } }

    /// Con un total por elegir, Enter no guarda: hay que elegir o cancelar.
    func enter() async { if !eligiendoIva { await guardar() } }

    /// El primer borrador pasó a la empresa: la frase con «Deshacer» viene con él.
    func seguir(con iva: PrecioConIva) {
        if case .puesto = iva.paso(para: lineas[0].precio) { lineas[0].iva = iva }
    }

    func quitarIva(de id: UUID) {
        guard let i = lineas.firstIndex(where: { $0.id == id }), sePuedeQuitarIva(lineas[i]),
            case .valor(let valor) = Numero.leerMonto(lineas[i].precio)
        else { return }
        let precio = lineas[i].precio
        let turno = lineas[i].iva.pedir(precio, valor: valor)
        quitandoIva = Task {
            let respuesta = await puente.sinIva(valor)
            guard seEscribe, !cambiando, let i = lineas.firstIndex(where: { $0.id == id }),
                lineas[i].iva.espera(turno, con: lineas[i].precio)
            else { return }
            if let exacto = lineas[i].iva.recibir(respuesta) {
                elegir(neto: exacto, en: id)
            } else if lineas[i].eligiendoIva {
                ivaAlUltimo = true
                // Se elige de a uno: ⌘1 y ⌘2 no pueden ser de dos ítems.
                for otra in lineas.indices where otra != i && lineas[otra].eligiendoIva {
                    lineas[otra].iva.olvidar()
                }
            }
        }
    }

    func elegir(neto opcion: Opcion, en id: UUID) {
        guard seEscribe, !cambiando, let i = lineas.firstIndex(where: { $0.id == id }) else { return }
        let antes = lineas[i].iva.escrito
        let neto = Numero.mostrarMonto(opcion.precio)
        escribir(Lugar(linea: id, campo: .precio), neto)
        lineas[i].iva.poner(opcion, campo: neto, escrito: antes)
    }

    /// Vuelve lo que escribió la persona.
    func deshacerIva(de id: UUID) {
        guard seEscribe, !cambiando, let i = lineas.firstIndex(where: { $0.id == id }),
            lineas[i].ivaQuitado
        else { return }
        escribir(Lugar(linea: id, campo: .precio), lineas[i].iva.escrito)
        lineas[i].iva.olvidar()
    }

    func noQuitarIva(de id: UUID) {
        if let i = lineas.firstIndex(where: { $0.id == id }) { lineas[i].iva.olvidar() }
    }

    /// Al dejar un número que no se entiende se dice ahí mismo: si no, el total queda en «—» sin
    /// explicación. Vacío todavía no es un error.
    func salir(de lugar: Lugar) {
        guard seEscribe, lugar.campo != .descripcion, !texto(lugar).sinOrillas.isEmpty,
            let linea = lineas.first(where: { $0.id == lugar.linea })
        else { return }
        errores[lugar] = leer(linea).errores[lugar.campo]
    }

    /// La línea nueva, para llevar el foco.
    func agregarLinea() -> UUID? {
        guard seEscribe, !cambiando, lineas.count < Self.maximoDeItems else { return nil }
        let nueva = Linea()
        lineas.append(nueva)
        return nueva.id
    }

    func quitarLinea(_ id: UUID) {
        guard !cambiando else { return }
        lineas.removeAll { $0.id == id }
        if lineas.isEmpty { lineas = [Linea()] }
        errores = errores.filter { $0.key.linea != id }
        alCambiar()
    }

    func elegir(_ nuevo: Cliente) {
        guard !cambiando else { return }
        cliente = nuevo
        eligiendoCliente = false
        alCambiar()
    }

    func cambiarCliente() {
        eligiendoCliente = true
        ivaAlUltimo = false
    }

    private var cambiandoCliente: Bool { eligiendoCliente && cliente != nil }
    /// Hay dos «Cancelar» posibles, y Esc es de uno solo: el último que se abrió.
    var escEsDelIva: Bool { eligiendoIva && (ivaAlUltimo || !cambiandoCliente) }
    var escEsDelCliente: Bool { cambiandoCliente && !escEsDelIva }

    /// Se queda el que estaba. Sin ninguno no hay a qué volver.
    func noCambiarCliente() { if cliente != nil { eligiendoCliente = false } }

    /// Se corrigieron sus datos. El borrador apunta al mismo cliente: no hay nada nuevo que guardar.
    func actualizar(_ corregido: Cliente) {
        if cliente?.id == corregido.id { cliente = corregido }
    }

    func poner(fecha nueva: String) {
        guard !cambiando, nueva != fecha else { return }
        fecha = nueva
        alCambiar()
    }

    private func alCambiar() {
        switch aviso {
        case .guardando, .otroCambio: break
        default: aviso = sinGuardar ? .sinGuardar : (visto == nil ? .nuevo : .guardado)
        }
        calcular()
    }

    /// Lo que no se entiende se dice en su campo, al salir de él.
    private func calcular() {
        var items: [Item] = []
        for linea in lineas where !linea.enBlanco {
            guard var item = leer(linea).item else {
                let vacio = linea.precio.sinOrillas.isEmpty || linea.cantidad.sinOrillas.isEmpty
                return total.quitar(vacio ? "Falta un precio o una cantidad." : nil)
            }
            // El motor pide una descripción. Aquí no se guarda nada: es solo para ver el total.
            if item.descripcion.sinOrillas.isEmpty { item.descripcion = "Ítem" }
            items.append(item)
        }
        guard !items.isEmpty else { return total.quitar() }
        let pedido = Calculo(items: items, descuentoGlobal: contenido.descuentoGlobal)
        total.pedir { [puente, empresa] in
            try await puente.calcular(empresa: empresa, borrador: pedido)
        } motivo: { [weak self] error in
            self?.partir(error).texto ?? ""
        }
    }

    /// `item` es `nil` solo si un número no se entiende.
    private func leer(_ linea: Linea) -> (item: Item?, errores: [Campo: String]) {
        var errores: [Campo: String] = [:]
        if linea.descripcion.sinOrillas.isEmpty {
            errores[.descripcion] = "Escribe qué vendes, o quita este ítem."
        }
        func numero(_ campo: Campo, _ texto: String) -> String? {
            switch campo == .precio ? Numero.leerMonto(texto) : Numero.leer(texto) {
            case .valor(let valor): return valor
            case .error(let problema):
                errores[campo] = problema
                return nil
            }
        }
        let precio = numero(.precio, linea.precio)
        let cantidad = numero(.cantidad, linea.cantidad)
        guard let precio, let cantidad else { return (nil, errores) }
        var item =
            linea.base
            ?? Item(descripcion: "", cantidad: cantidad, precioUnitario: precio, impuesto: Item.conIva)
        item.impuesto = linea.exento ? Item.exento : Item.conIva
        item.descripcion = linea.descripcion
        item.cantidad = cantidad
        item.precioUnitario = precio
        return (item, errores)
    }

    // MARK: guardar

    /// Si quedó guardado todo lo escrito. Si ya se estaba guardando, espera cómo termina.
    @discardableResult
    func guardar() async -> Bool {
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
        if visto != nil, !sinGuardar {
            aviso = .guardado
            return true
        }
        guard let nuevo = armar() else { return false }
        aviso = .guardando
        let enviado = escrito
        do {
            let respuesta = try await guardarEnElMotor(nuevo)
            if escrito == enviado {
                mostrar(respuesta)
                return true
            }
            // Siguió escribiendo mientras se guardaba: lo nuevo queda en la ventana.
            anotar(respuesta, enviado)
            aviso = .sinGuardar
        } catch let error as ErrorPuente where error.code == "version_desactualizada" {
            vencido = true
            await buscarLoGuardado()
        } catch {
            aviso = noSePudo(error)
        }
        return false
    }

    /// Todos los errores que se ven sin preguntar al motor se marcan juntos.
    private func armar() -> Contenido? {
        errores = [:]
        let llenas = lineas.filter { !$0.enBlanco }
        if llenas.isEmpty, visto == nil, cliente == nil, let primera = lineas.first {
            let falta = "Falta escribir qué vendiste."
            errores[Lugar(linea: primera.id, campo: .descripcion)] = falta
            aviso = .noGuardado(falta)
            return nil
        }
        var nuevo = contenido
        nuevo.clienteId = cliente?.id
        nuevo.fecha = fecha
        nuevo.items = []
        for linea in llenas {
            let (item, malos) = leer(linea)
            for (campo, problema) in malos {
                errores[Lugar(linea: linea.id, campo: campo)] = problema
            }
            if let item { nuevo.items.append(item) }
        }
        guard errores.isEmpty else {
            aviso = .noGuardado("Corrige lo marcado.")
            return nil
        }
        return nuevo
    }

    private func guardarEnElMotor(_ nuevo: Contenido) async throws -> BorradorVisto {
        if visto == nil, let anterior = pendiente {
            // Primero se aclara qué pasó con el que quedó sin respuesta.
            var quedo = try await crear(anterior)
            // Repetir trae lo que hay ahora: otra ventana pudo cambiarlo.
            let sigueIgual = quedo.estado == .borrador && esMio(quedo.contenido)
            // Sin versión válida, insistir tampoco lo pisa: hay que elegir.
            if !sigueIgual { quedo.version = 0 }
            visto = quedo
            guard sigueIgual else {
                throw ErrorPuente(
                    code: "version_desactualizada", message: "Este borrador cambió en otra ventana.")
            }
        }
        guard let visto else {
            do {
                return try await crear(PedidoConClave(empresa: empresa, borrador: nuevo))
            } catch {
                if (error as? ErrorPuente)?.esIncierto != false { sinRespuesta.append(nuevo) }
                throw error
            }
        }
        do {
            let quedo = try await puente.editar(
                empresa: empresa, id: visto.id, borrador: nuevo, version: visto.version)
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
            guard falla.code == "version_desactualizada",
                let actual = try? await puente.borrador(empresa: empresa, id: visto.id),
                actual.estado == visto.estado
            else { throw error }
            let listo = nuevo.esLoMismo(que: actual.contenido)
            guard listo || esMio(actual.contenido) else { throw error }
            sinRespuesta = []
            self.visto = actual
            return listo ? actual : try await guardarEnElMotor(nuevo)
        }
    }

    private func esMio(_ guardado: Contenido) -> Bool {
        sinRespuesta.contains { $0.esLoMismo(que: guardado) }
    }

    private func crear(_ pedido: PedidoConClave<BorradorVisto>) async throws -> BorradorVisto {
        pendiente = pedido
        do {
            let creado = try await puente.mandar(pedido)
            pendiente = nil
            return creado
        } catch {
            if (error as? ErrorPuente)?.esIncierto == false { pendiente = nil }
            throw error
        }
    }

    /// Después de `.otroCambio`: queda lo escrito aquí.
    func guardarLoMio() async {
        guard case .otroCambio(var actual) = aviso else { return }
        if actual.estado == .completo {
            // Un completo no se edita: primero vuelve a borrador.
            aviso = .guardando
            do {
                actual = try await puente.cambiarEstado(
                    empresa: empresa, id: actual.id, a: .borrador, version: actual.version)
            } catch let error as ErrorPuente where error.code == "version_desactualizada" {
                return await buscarLoGuardado()
            } catch {
                aviso = noSePudo(error)
                return
            }
        }
        // Un descartado es final: lo escrito queda en uno nuevo.
        visto = actual.estado == .descartado ? nil : actual
        contenido = actual.contenido
        vencido = false
        // Aunque sea igual a lo que esta ventana guardó antes, en la base hay otra cosa.
        guardado = Escrito(cliente: nil, fecha: nil, lineas: [])
        aviso = .sinGuardar
        // Los descuentos ahora son los de la otra: si no se guarda, el total ya los cuenta.
        calcular()
        await guardar()
    }

    /// Después de `.otroCambio`: se sigue con lo que hay guardado.
    func usarLoGuardado() {
        guard case .otroCambio(let actual) = aviso else { return }
        lineas = [Linea()]
        mostrar(actual)
    }

    /// Cambiaron los datos de la empresa o del cliente: se mira de nuevo qué falta. Lo escrito no se
    /// toca, y si el borrador cambió por otro lado, eso se avisa al guardar.
    func revisarLoQueFalta() async {
        guard let visto else { return }
        let actual = try? await puente.borrador(empresa: empresa, id: visto.id)
        if let actual, actual.version == self.visto?.version { self.visto = actual }
    }

    /// Primero guarda, como la vista previa. Si falta algo no se marca, y ya se ve qué falta.
    func completar() async {
        guard sePuedeCompletar else { return }
        if sinGuardar {
            guard await guardar(), !sinGuardar else { return }
        }
        guard visto?.faltantes.isEmpty == true else { return }
        await cambiarEstado(a: .completo)
    }

    func cambiarEstado(a nuevo: EstadoDeBorrador) async {
        guard let visto, !sinGuardar, enCurso == nil, aviso != .guardando else { return }
        aviso = .guardando
        cambiando = true
        defer { cambiando = false }
        do {
            mostrar(
                try await puente.cambiarEstado(
                    empresa: empresa, id: visto.id, a: nuevo, version: visto.version))
        } catch let error as ErrorPuente where error.code == "version_desactualizada" {
            await mostrarLoUltimo(buscando: nuevo)
        } catch {
            aviso = noSePudo(error)
        }
    }

    /// Aquí no hay nada sin guardar: se muestra lo que hay, y se decide de nuevo mirándolo.
    private func mostrarLoUltimo(buscando nuevo: EstadoDeBorrador) async {
        guard let visto else { return }
        do {
            let actual = try await puente.borrador(empresa: empresa, id: visto.id)
            lineas = [Linea()]
            mostrar(actual)
            if actual.estado != nuevo {
                aviso = .noGuardado(
                    "Este borrador cambió en otra ventana. Aquí está lo último: revísalo y elige de nuevo.")
            }
        } catch {
            aviso = .noGuardado(ubicar(error))
        }
    }

    private func buscarLoGuardado() async {
        guard let visto else { return }
        do {
            let actual = try await puente.borrador(empresa: empresa, id: visto.id)
            aviso = .otroCambio(actual)
        } catch {
            aviso = .noGuardado(ubicar(error))
        }
    }

    /// Los datos nuevos del motor, sin tocar lo que hay escrito.
    private func anotar(_ respuesta: BorradorVisto, _ enviado: Escrito) {
        visto = respuesta
        contenido = respuesta.contenido
        vencido = false
        guardado = enviado
    }

    /// Las líneas que ya estaban siguen siendo las mismas: el foco no se pierde al guardar.
    private func mostrar(_ respuesta: BorradorVisto) {
        var items = respuesta.contenido.items[...]
        let hayLlenas = lineas.contains { !$0.enBlanco }
        lineas = lineas.compactMap { linea -> Linea? in
            if linea.enBlanco, hayLlenas { return linea }
            guard let item = items.popFirst() else { return linea.enBlanco ? linea : nil }
            var linea = linea
            linea.poner(item)
            return linea
        }
        for item in items {
            var linea = Linea()
            linea.poner(item)
            lineas.append(linea)
        }
        if lineas.isEmpty { lineas = [Linea()] }
        cliente = respuesta.cliente
        eligiendoCliente = cliente == nil
        fecha = respuesta.contenido.fecha
        anotar(respuesta, escrito)
        errores = [:]
        total.poner(respuesta.contenido.items.isEmpty ? nil : respuesta.totales)
        aviso = .guardado
    }

    private func noSePudo(_ error: any Error) -> Aviso {
        let incierto = (error as? ErrorPuente ?? .interno).esIncierto
        return incierto ? .noSeSabe(ubicar(error)) : .noGuardado(ubicar(error))
    }

    /// Además lo marca en su campo.
    private func ubicar(_ error: any Error) -> String {
        let (texto, lugar, resto) = partir(error)
        if let lugar { errores[lugar] = resto }
        return texto
    }

    /// El motor numera los ítems que recibió; en la ventana puede haber uno en blanco antes.
    private func partir(_ error: any Error) -> (texto: String, lugar: Lugar?, resto: String) {
        let error = error as? ErrorPuente ?? .interno
        guard let partes = error.message.wholeMatch(of: /Ítem ([0-9]+): (.*)/),
            let numero = Int(partes.1)
        else { return (error.message, nil, "") }
        let llenas = lineas.enumerated().filter { !$0.element.enBlanco }
        guard llenas.indices.contains(numero - 1) else { return (error.message, nil, "") }
        let (lugar, linea) = llenas[numero - 1]
        let resto = partes.2.prefix(1).uppercased() + partes.2.dropFirst()
        let campo: Campo? =
            switch error.code {
            case "descripcion_invalida": .descripcion
            case "precio_invalido": .precio
            case "cantidad_invalida": .cantidad
            default: nil
            }
        return (
            lineas.count == 1 ? resto : "Ítem \(lugar + 1): \(partes.2)",
            campo.map { Lugar(linea: linea.id, campo: $0) }, resto
        )
    }
}
