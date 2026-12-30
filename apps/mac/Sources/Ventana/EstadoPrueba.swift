import Comun
import Foundation
import Observation

/// La ventana de «Probar documentos»: sus borradores son de otra base, y ahí se hacen documentos
/// inventados. Contrato fiscal, sección 9 bis.
@MainActor
@Observable
final class EstadoPrueba {
    enum Paso: Equatable {
        case abriendo
        case noAbrio(String)
        /// Falta la empresa inventada, su actividad, sus folios o el ejemplo. Se hace solo.
        case preparar
        case listo
    }

    /// Lo que está encima de la ventana.
    enum Hoja: Identifiable {
        case hacer(EstadoHacer)
        case lista(EstadoBusqueda<DocumentoHecho>)
        case documento(EstadoDocumento)
        case nota(EstadoNota)
        case pausa(EstadoPausa)
        case revisar(EstadoRevisar)

        var id: ObjectIdentifier {
            switch self {
            case .hacer(let estado): ObjectIdentifier(estado)
            case .lista(let estado): ObjectIdentifier(estado)
            case .documento(let estado): ObjectIdentifier(estado)
            case .nota(let estado): ObjectIdentifier(estado)
            case .pausa(let estado): ObjectIdentifier(estado)
            case .revisar(let estado): ObjectIdentifier(estado)
            }
        }
        var emision: Emision? {
            switch self {
            case .hacer(let estado): estado.emision
            case .nota(let estado): estado.emision
            case .revisar(let estado): estado.emision
            case .lista, .documento, .pausa: nil
            }
        }
    }

    /// Todo inventado, y se nota en el nombre.
    static let empresa = Ficha(
        identificador: "11111111-1", nombre: "Empresa Inventada SpA", actividad: "Servicios inventados",
        direccion: "Calle Inventada 123", localidad: "Santiago")
    static let cliente = Ficha(
        identificador: "22222222-2", nombre: "Cliente Inventado Ltda.", actividad: "Comercio inventado",
        direccion: "Pasaje Falso 45", localidad: "Maipú")
    static let actividad = "107100"
    /// Los de las notas se piden cuando se hace la primera.
    private static let tiposAlPreparar = [TipoDeDocumento.factura, .boleta]
    private static let foliosPorVez = 1000

    private(set) var paso = Paso.abriendo
    private(set) var preparando = false
    /// Por qué no se pudo preparar.
    private(set) var falla: String?
    /// Mientras hay una, se ve todo y no se hace ningún documento.
    private(set) var pausa: Pausa?
    var hoja: Hoja? { pila.last }
    /// Se ve la última; al cerrarla se vuelve a la de abajo.
    private var pila: [Hoja] = []
    /// El pedido, en el disco, mientras no se sepa si quedó.
    let anotado: PedidoAnotado
    /// Quedó un documento sin saber si se hizo: antes de hacer otro, se revisa ese.
    private var sinSaber: Hoja?
    @ObservationIgnored private var abriendoHoja = false
    /// Las pruebas cortan aquí: el pedido ya está listo y el motor todavía no lo recibe.
    @ObservationIgnored var antesDeMandar: @MainActor () async -> Void = {}
    /// Y estos los cambian para que fallen.
    @ObservationIgnored var leerFolios: @MainActor (String) async throws -> Folios
    @ObservationIgnored var leerUltimos: @MainActor (String) async throws -> [DocumentoHecho]
    /// El último que se hizo aquí.
    private(set) var hecho: DocumentoHecho?
    /// Los borradores, clientes y datos de la empresa inventada, con las mismas vistas de siempre.
    let app: EstadoApp
    var puente: Puente { app.puente }
    /// macOS puede tardar minutos si pide permiso para usar el Llavero.
    let espera: EsperaDelLlavero
    /// Para saber dónde quedó si un recorrido falla.
    var resumen: String {
        let arriba =
            switch hoja {
            case .hacer(let estado): "hacer, elegida \(estado.elegida ?? -1), \(estado.problema ?? "sin problema")"
            case .nota(let estado): "nota, elegida \(estado.elegida ?? -1), \(estado.problema ?? "sin problema")"
            case .pausa(let estado): "pausa, \(estado.paso), \(estado.falla ?? "sin falla")"
            case .revisar(let estado): "revisar, \(estado.emision == nil ? "dañado" : "anotado")"
            case .documento(let estado): "ficha, \(estado.fallaDelPdf ?? estado.falla ?? "sin falla")"
            case .lista(let lista): "lista de \(lista.datos.count)"
            case nil: "sin hoja"
            }
        let emision = hoja?.emision.map { "\($0.paso)" } ?? "sin pedido"
        return "\(paso), \(falla ?? "sin falla"), \(arriba), \(emision)"
    }

    init(ruta: String, llavero: any Llavero) {
        anotado = PedidoAnotado(base: ruta)
        let espera = EsperaDelLlavero()
        self.espera = espera
        let puente = Puente(llavero: espera.mirar(llavero))
        app = EstadoApp(puente: puente, ruta: ruta, esPrueba: true)
        leerFolios = { try await puente.folios(empresa: $0) }
        leerUltimos = { try await puente.documentos(empresa: $0, pagina: 1).datos }
    }

    func iniciar() async {
        paso = .abriendo
        await app.iniciar()
        if case .noAbrio(let motivo) = app.primero.aviso {
            paso = .noAbrio(motivo)
        } else {
            await mirar()
            await preparar()
            resolverPausa()
            ofrecerRevisar()
        }
    }

    /// Qué falta para hacer documentos. `false` si no se pudo leer.
    @discardableResult
    func mirar() async -> Bool {
        guard let empresa = app.empresa else {
            paso = .preparar
            return true
        }
        do {
            let folios = try await leerFolios(empresa.id)
            let actividades = try await puente.actividades(empresa: empresa.id)
            pausa = folios.pausa
            // En pausa no se puede preparar nada, pero sí ver lo que hay.
            var falta = actividades.isEmpty
            for tipo in Self.tiposAlPreparar where !folios.rangos.contains(where: { $0.tipo == tipo }) {
                falta = true
            }
            if !falta { falta = try await nuncaHuboBorrador(empresa: empresa.id) }
            paso = falta && pausa == nil ? .preparar : .listo
            return true
        } catch {
            // Con la ventana ya en uso no se tapa lo que hay: la falla la dice lo que se pida después.
            if paso != .listo { paso = .noAbrio((error as? ErrorPuente ?? .interno).message) }
            return false
        }
    }

    // MARK: la pausa

    /// Se muestra al abrir, desde la franja, y cuando se quiere hacer un documento.
    func resolverPausa() {
        guard let pausa, let empresa = app.empresa, hoja == nil else { return }
        pila = [.pausa(EstadoPausa(pausa: pausa, prueba: self, empresa: empresa.id))]
    }

    /// `false` si no se pudo leer cómo quedó.
    @discardableResult
    func trasReanudar() async -> Bool {
        guard await mirar() else { return false }
        if pausa == nil { pila = [] }
        await preparar()
        ofrecerRevisar()
        return true
    }

    // MARK: lo que quedó sin saber

    /// Lo anotado antes de cerrarse la app. En pausa, primero se resuelve la pausa.
    private func ofrecerRevisar() {
        guard paso == .listo, let empresa = app.empresa else { return }
        if sinSaber == nil {
            switch anotado.leer() {
            case .nada: return
            case .pedido(let pedido, let total):
                sinSaber = .revisar(
                    EstadoRevisar(pedido: pedido, total: total, prueba: self, empresa: empresa.id))
            case .danado:
                sinSaber = .revisar(EstadoRevisar(pedido: nil, prueba: self, empresa: empresa.id))
            }
        }
        if pausa == nil, hoja == nil, let sinSaber { pila = [sinSaber] }
    }

    /// `false` si no se pudo: entonces sigue sin poder hacerse otro.
    func apartarLoDanado() -> Bool {
        guard anotado.apartar() else { return false }
        sinSaber = nil
        _ = pila.popLast()
        return true
    }

    // MARK: hacer un documento

    var sePuedeHacer: Bool {
        guard paso == .listo, hoja == nil, app.sePuedeVerPrevia, let editor = app.editor else {
            return false
        }
        return editor.estado != .descartado && editor.aviso != .guardando
    }

    /// Desde el borrador abierto. Si tiene cambios, primero se guardan, como en la vista previa.
    func pedirDocumento() async {
        guard sePuedeHacer, !abriendoHoja, let editor = app.editor, let empresa = app.empresa else { return }
        if pausa != nil { return resolverPausa() }
        if let sinSaber {
            pila = [sinSaber]
            return
        }
        abriendoHoja = true
        defer { abriendoHoja = false }
        let guardado = await app.documentoGuardado("el borrador para hacer el documento", de: editor) {
            [weak self] in await self?.pedirDocumento()
        }
        guard let documento = guardado else { return }
        // El motor no dice qué salió de un borrador: se mira entre los últimos.
        var anterior: DocumentoHecho?
        var noSeReviso: String?
        do {
            anterior = try await leerUltimos(empresa.id)
                .first { $0.borradorId == documento.id && $0.sigueEnPie }
        } catch {
            noSeReviso = (error as? ErrorPuente ?? .interno).message
        }
        guard app.editor === editor, sePuedeHacer else { return }
        pila = [
            .hacer(
                EstadoHacer(
                    documento: documento, anterior: anterior, noSeReviso: noSeReviso, prueba: self,
                    empresa: empresa.id))
        ]
    }

    /// Si no se sabe si quedó, se guarda para seguir ahí la próxima vez.
    func cerrarHoja() {
        guard hoja?.emision?.haciendo != true else { return }
        if let hoja, let emision = hoja.emision {
            if emision.sinSaber {
                sinSaber = hoja
            } else if sinSaber?.id == hoja.id {
                // Ya se supo que no quedó.
                sinSaber = nil
            }
        }
        _ = pila.popLast()
    }

    func alHacer(_ nuevo: DocumentoHecho) {
        sinSaber = nil
        hecho = nuevo
        // Debajo queda solo la lista, si se venía de ahí, con el nuevo.
        if case .lista(let lista) = pila.first {
            lista.cargar()
            pila = [.lista(lista)]
        } else {
            pila = []
        }
        ver(nuevo)
    }

    // MARK: los ya hechos

    var sePuedenVerDocumentos: Bool { paso == .listo && hoja == nil && app.empresa != nil && app.previa == nil }

    func verDocumentos() {
        guard sePuedenVerDocumentos, let empresa = app.empresa else { return }
        // El motor los entrega sin buscar ni filtrar.
        let lista = EstadoBusqueda<DocumentoHecho> { [puente] _, _, pagina in
            try await puente.documentos(empresa: empresa.id, pagina: pagina)
        }
        lista.cargar()
        pila = [.lista(lista)]
    }

    func ver(_ documento: DocumentoHecho) {
        guard let empresa = app.empresa else { return }
        pila.append(.documento(EstadoDocumento(documento: documento, puente: puente, empresa: empresa.id)))
    }

    /// El que se está viendo.
    var documento: EstadoDocumento? {
        if case .documento(let estado) = hoja { estado } else { nil }
    }

    func hacerNota() {
        guard pausa == nil, let documento, documento.sePuedeCorregir, let empresa = app.empresa else { return }
        pila.append(
            sinSaber ?? .nota(EstadoNota(documento: documento.documento, prueba: self, empresa: empresa.id)))
    }

    /// Baja el panel para elegir dónde.
    @ObservationIgnored var alElegirDonde: @MainActor (EstadoDocumento, ArchivoDelDocumento) -> Void = { _, _ in }

    func guardarPdf() {
        guard let documento, let pdf = documento.pdf else { return }
        alElegirDonde(documento, pdf)
    }

    func guardarXml() async {
        guard let documento, let xml = await documento.leerXml() else { return }
        alElegirDonde(documento, xml)
    }

    // MARK: preparar

    /// Sin que nadie lo pida. Cada paso mira antes si ya está: repetirlo sigue donde quedó, también
    /// si la app se cerró a la mitad.
    func preparar() async {
        guard paso == .preparar, !preparando else { return }
        preparando = true
        falla = nil
        defer { preparando = false }
        do {
            let empresa = try await asegurarEmpresa()
            try await puente.crearCertificado(empresa: empresa.id)
            if try await puente.actividades(empresa: empresa.id).isEmpty {
                try await puente.guardar(actividades: [Self.actividad], empresa: empresa.id)
            }
            for tipo in Self.tiposAlPreparar { try await asegurarFolios(de: tipo, empresa: empresa.id) }
            let ejemplo = try await ejemploNuevo(empresa: empresa.id)
            if app.empresa == nil { app.entrar(a: empresa) }
            // Queda abierto: lo que sigue es hacer el documento. Nunca encima de lo que se escribe.
            if let ejemplo, app.editor == nil {
                app.hacer(.borrador(ejemplo))
                app.noticia =
                    "Todo es inventado: la empresa, el cliente y los folios. Ya puedes hacer un documento."
            }
            paso = .listo
            ofrecerRevisar()
        } catch {
            let error = error as? ErrorPuente ?? .interno
            guard error.code == "en_pausa", let empresa = try? await asegurarEmpresa() else {
                falla = error.message
                return
            }
            // Quedó la llave de otra base: primero se dice hasta qué folio se usó.
            if app.empresa == nil { app.entrar(a: empresa) }
            await mirar()
            // Lo que falte se prepara al salir de la pausa.
            if pausa == nil { falla = error.message }
            resolverPausa()
        }
    }

    private func asegurarEmpresa() async throws -> EmpresaResumida {
        if let hay = try await puente.inicio().empresas.first { return hay }
        return try await puente.mandar(PedidoEmpezar(empresa: EmpresaNueva(Self.empresa))).empresa
    }

    /// Los inventados no se acaban: si no quedan de un tipo, se piden más sin molestar.
    func asegurarFolios(de tipo: TipoDeDocumento, empresa: String) async throws {
        guard try await !puente.folios(empresa: empresa).quedan(de: tipo) else { return }
        try await puente.pedirFolios(empresa: empresa, tipo: tipo, cuantos: Self.foliosPorVez)
    }

    /// Los descartados también cuentan: quien descartó el ejemplo no lo quiere de vuelta.
    private func nuncaHuboBorrador(empresa: String) async throws -> Bool {
        for estado in [nil, EstadoDeBorrador.descartado] {
            let hay = try await puente.borradores(empresa: empresa, estado: estado, buscar: "", pagina: 1)
            if !hay.datos.isEmpty { return false }
        }
        return true
    }

    /// Un borrador para probar al tiro. `nil` si ya hubo alguno.
    private func ejemploNuevo(empresa: String) async throws -> String? {
        guard try await nuncaHuboBorrador(empresa: empresa) else { return nil }
        let clientes = try await puente.clientes(empresa: empresa, buscar: "", pagina: 1)
        let cliente: Cliente
        if let primero = clientes.datos.first {
            cliente = primero
        } else {
            cliente = try await puente.mandar(
                PedidoConClave<Cliente>(empresa: empresa, cliente: Self.cliente))
        }
        let item = Item(
            descripcion: "Asesoría de ejemplo", cantidad: "1", precioUnitario: "150000", impuesto: "iva")
        let contenido = Contenido(clienteId: cliente.id, fecha: Fecha.hoy(), items: [item])
        return try await puente.mandar(
            PedidoConClave<BorradorVisto>(empresa: empresa, borrador: contenido)).id
    }
}
