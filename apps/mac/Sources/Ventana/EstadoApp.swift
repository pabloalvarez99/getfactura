import Comun
import Foundation
import Observation

/// Dónde está la persona: su primer borrador, la lista de su empresa o un borrador.
@MainActor
@Observable
final class EstadoApp {
    enum Pantalla {
        case primero
        case lista
        case editor(EstadoEditor)
    }

    enum Destino: Equatable {
        case lista
        case nuevo
        case borrador(String)
        case recuperar
        case cerrar
    }

    private(set) var primero: EstadoBorrador
    private(set) var pantalla = Pantalla.primero
    private(set) var empresa: EmpresaResumida?
    private(set) var hayMasEmpresas = false
    private(set) var lista: EstadoBusqueda<BorradorResumido>?
    /// La lista salió vacía, pero hay descartados: no es que no tenga ninguno.
    private(set) var hayDescartados = false
    /// La hoja abierta, si hay.
    var ficha: EstadoFicha?
    /// Algo que no se abrió.
    struct Falla {
        /// «el borrador», «Mis datos»…
        let que: String
        let motivo: String
        let reintentar: @MainActor () async -> Void
    }
    var falla: Falla?

    /// Hay cambios sin guardar y se quiere ir a otra parte.
    @ObservationIgnored var alPreguntar: @MainActor (Destino) -> Void = { _ in }
    /// Con el pedido ya anotado en el disco. Los ensayos cortan aquí la app.
    @ObservationIgnored var antesDeEmpezar: @MainActor () -> Void = {}
    /// Las pruebas esperan aquí el borrador que se está abriendo.
    @ObservationIgnored private(set) var abriendo: Task<Void, Never>?
    /// Qué se está abriendo, para decirlo si demora.
    private(set) var esperando: String?
    /// Sube con cada cosa que se pide: lo que venía de antes ya no se abre.
    @ObservationIgnored private var turno = 0

    let puente: Puente
    /// La de «Probar documentos»: otra base, y ahí no se respalda ni se recupera.
    let esPrueba: Bool
    private let ruta: String
    /// Aquí queda el pedido de `empezar` mientras no se sabe cómo terminó.
    private let anotado: String
    /// Y aquí mientras se recupera un respaldo, con el número de su base: solo vuelve a esa.
    private var apartado: String { anotado + ".apartado-\(cualBase() ?? 0)" }

    init(puente: Puente, ruta: String, esPrueba: Bool = false) {
        self.puente = puente
        self.esPrueba = esPrueba
        self.ruta = ruta
        anotado = ruta + ".empezar"
        hacerRespaldo = { try await puente.respaldar(en: $0) }
        primero = EstadoBorrador(puente: puente, ruta: ruta)
        conectarPrimero()
    }

    private func conectarPrimero() {
        primero.alAbrir = { [weak self] in try await self?.retomar() ?? true }
    }

    func iniciar() async { await primero.iniciar() }

    var editor: EstadoEditor? {
        if case .editor(let editor) = pantalla { return editor }
        return nil
    }

    var enPrimero: Bool {
        if case .primero = pantalla { return true }
        return false
    }

    /// Lo del menú: quita el IVA del precio, y apretado otra vez lo deshace.
    var ivaQuitado: Bool {
        switch pantalla {
        case .primero: primero.ivaQuitado
        case .lista: false
        case .editor(let editor): editor.seEscribe && editor.lineaDelMenu?.ivaQuitado == true
        }
    }
    var sePuedeQuitarIva: Bool {
        switch pantalla {
        case .primero: primero.sePuedeQuitarIva
        case .lista: false
        case .editor(let editor): editor.lineaDelMenu.map { editor.sePuedeQuitarIva($0) } ?? false
        }
    }
    /// Si lo que se está escribiendo va sin IVA. `nil` si no se escribe nada.
    var exento: Bool? {
        switch pantalla {
        case .primero: primero.seEscribe ? primero.exento : nil
        case .lista: nil
        case .editor(let editor):
            editor.seEscribe && !editor.cambiando ? editor.lineaDelMenu?.exento : nil
        }
    }
    func cambiarExento() {
        guard let exento else { return }
        switch pantalla {
        case .primero: primero.marcar(exento: !exento)
        case .lista: break
        case .editor(let editor):
            if let linea = editor.lineaDelMenu { editor.marcar(exento: !exento, en: linea.id) }
        }
    }
    func cambiarIva() {
        let quitado = ivaQuitado
        switch pantalla {
        case .primero: quitado ? primero.deshacerIva() : primero.quitarIva()
        case .lista: break
        case .editor(let editor):
            guard let linea = editor.lineaDelMenu else { return }
            quitado ? editor.deshacerIva(de: linea.id) : editor.quitarIva(de: linea.id)
        }
    }

    /// Si al cerrar se perdería algo.
    var sinGuardar: Bool {
        if ficha?.sinGuardar == true { return true }
        return switch pantalla {
        case .primero: primero.sinGuardar
        case .lista: false
        case .editor(let editor): editor.sinGuardar
        }
    }

    @discardableResult
    func guardar() async -> Bool {
        switch pantalla {
        case .primero: await primero.guardar()
        case .lista: true
        case .editor(let editor): await editor.guardar()
        }
    }

    /// El borrador que se quiere descartar: la ventana pregunta antes.
    var porDescartar: EstadoEditor?

    // MARK: vista previa

    /// La vista previa abierta, si hay.
    var previa: Documento?
    var sePuedeVerPrevia: Bool { editor != nil && ficha == nil && previa == nil }

    /// Muestra lo guardado: si hay cambios, primero se guardan.
    func verPrevia() async {
        if let editor { await verPrevia(de: editor) }
    }

    private func verPrevia(de editor: EstadoEditor) async {
        let documento = await documentoGuardado("la vista previa", de: editor) { [weak self] in
            await self?.verPrevia(de: editor)
        }
        if let documento { previa = documento }
    }

    /// Abre el panel de imprimir del sistema.
    @ObservationIgnored var alImprimir: @MainActor (Documento) -> Void = { _ in }
    var sePuedeImprimir: Bool { previa != nil || sePuedeVerPrevia }

    /// Lo que se está viendo, o lo guardado: nunca algo distinto.
    func imprimir() async {
        if let previa {
            alImprimir(previa)
        } else if let editor {
            await imprimir(editor)
        }
    }

    private func imprimir(_ editor: EstadoEditor) async {
        let documento = await documentoGuardado("el borrador para imprimir", de: editor) {
            [weak self] in await self?.imprimir(editor)
        }
        if let documento { alImprimir(documento) }
    }

    /// `nil` si no se pudo guardar o leer, y el porqué ya está en la ventana; o si la persona ya está
    /// en otra cosa, y entonces no se dice nada. `otraVez` pide el mismo, no el que esté abierto.
    func documentoGuardado(
        _ que: String, de editor: EstadoEditor, otraVez: @escaping @MainActor () async -> Void
    ) async -> Documento? {
        guard sePuedeVerPrevia, self.editor === editor, let empresa else { return nil }
        dejarDeAbrir()
        let mio = turno
        if editor.visto == nil || editor.sinGuardar {
            guard await editor.guardar(), sigue(mio, en: editor) else { return nil }
        }
        guard let id = editor.visto?.id else { return nil }
        esperando = que
        defer { if turno == mio { esperando = nil } }
        do {
            let documento = try await puente.documento(empresa: empresa.id, id: id)
            return sigue(mio, en: editor) ? documento : nil
        } catch {
            if sigue(mio, en: editor) { noSeAbrio(que, error, reintentar: otraVez) }
            return nil
        }
    }

    /// Nadie pidió otra cosa ni abrió nada encima.
    private func sigue(_ mio: Int, en editor: EstadoEditor) -> Bool {
        turno == mio && self.editor === editor && ficha == nil && previa == nil && recuperacion == nil
    }

    // MARK: lo que demora

    /// Cuánto es más de lo normal. Las pruebas lo cambian, para no esperar de verdad.
    @ObservationIgnored var pasaLoNormal: @MainActor () async -> Void = {
        try? await Task.sleep(for: .seconds(10))
    }
    private var larga: Vuelta?
    /// Lo que se espera hace más de lo normal.
    var demora: Espera? { larga == vuelta ? larga?.espera : nil }
    /// La persona vio qué arriesga y dijo «Cerrar igual»: en este cierre no se le pregunta otra vez.
    private(set) var cerrarYa = false

    private var quisoCerrar = false
    /// Quiso cerrar mientras algo demora: baja un cartel para elegir. Si contesta antes, se va solo.
    var eligeSiCerrar: Bool {
        get { quisoCerrar && !cerrarYa && demora?.frenaElCierre == true }
        set { quisoCerrar = newValue }
    }

    /// `true` si hay que elegir antes de cerrar.
    func cerrarPideElegir() -> Bool {
        guard !cerrarYa, demora?.frenaElCierre == true else { return false }
        quisoCerrar = true
        return true
    }

    /// La ventana lo llama cada vez que cambia `vuelta`, y corta el anterior.
    func vigilar() async {
        larga = nil
        quisoCerrar = false
        guard let esta = vuelta else { return }
        await pasaLoNormal()
        if !Task.isCancelled { larga = esta }
    }

    func cerrarSinEsperar() {
        guard demora?.frenaElCierre == true else { return }
        quisoCerrar = false
        cerrarYa = true
        alCerrar()
        // Solo vale para este cierre: si macOS no la dejó salir, la próxima vez se pregunta.
        cerrarYa = false
    }

    // MARK: respaldar

    enum Respaldo: Equatable {
        case hecho(URL)
        case noSePudo(String)
    }

    /// Cómo terminó el último: se muestra hasta que la persona lo cierra.
    var respaldo: Respaldo?
    private(set) var respaldando = false
    private(set) var guardadosAlRespaldar: [Int?] = []
    /// Se quiso cerrar mientras respaldaba: se cierra al terminar, y así no queda uno a medias.
    private(set) var cerrarAlTerminar = false
    /// Quiso cerrar de nuevo: se le ofrece «Cerrar igual», por si el disco no responde.
    private(set) var insistio = false
    private var cerrarIgual = false
    @ObservationIgnored var alCerrar: @MainActor () -> Void = {}
    /// Las pruebas lo cambian para mirar mientras respalda.
    @ObservationIgnored var hacerRespaldo: @MainActor (String) async throws -> Void
    var sePuedeRespaldar: Bool {
        !esPrueba && !respaldando && recuperacion == nil && ficha == nil && previa == nil
            && (empresa != nil || primero.seEscribe)
    }

    /// `true` si hay que esperar para cerrar. Cortado a la mitad dejaría un archivo con datos que
    /// nadie borra.
    func cerrarEspera() -> Bool {
        if respaldando, !cerrarIgual {
            insistio = cerrarAlTerminar
            cerrarAlTerminar = true
            return true
        }
        // La revisión usa una copia, que se borra al terminar.
        return recuperacion == .revisando || recuperacion == .recuperando
    }

    /// «Cerrar igual»: el respaldo queda sin hacer.
    func cerrarSinRespaldar() {
        guard respaldando else { return }
        cerrarIgual = true
        cerrarAlTerminar = false
        alCerrar()
    }

    func respaldar(en archivo: URL) async {
        guard sePuedeRespaldar else { return }
        guardadosAlRespaldar = guardados
        respaldando = true
        let ruta = archivo.path(percentEncoded: false)
        do {
            try await hacerRespaldo(ruta)
            respaldo = .hecho(archivo)
        } catch {
            var motivo = (error as? ErrorPuente ?? .interno).message
            // Si el archivo ya estaba, basta su nombre. Si falla la carpeta, la ruta ayuda.
            if FileManager.default.fileExists(atPath: ruta) {
                motivo = motivo.replacingOccurrences(of: ruta, with: archivo.lastPathComponent)
            }
            respaldo = .noSePudo(motivo)
        }
        respaldando = false
        insistio = false
        cerrarIgual = false
        guard cerrarAlTerminar else { return }
        cerrarAlTerminar = false
        // Si no se pudo, se queda abierta para que se lea por qué.
        if case .hecho = respaldo {
            respaldo = nil
            // Al cerrar se pregunta, y puede que siga escribiendo.
            if sinGuardar { noticia = "El respaldo quedó hecho en «\(archivo.lastPathComponent)»." }
            alCerrar()
        }
    }

    /// La más nueva de las que quedaron aparte al recuperar. Nunca la base: copiarla sola da una
    /// copia vacía, porque lo último está en el archivo `-wal`, y moverla pierde datos.
    var copiaAnterior: URL? {
        let real = baseReal
        let carpeta = real.deletingLastPathComponent()
        let comienzo = real.lastPathComponent + ".antes-de-restaurar-"
        let nombres = (try? FileManager.default.contentsOfDirectory(
            atPath: carpeta.path(percentEncoded: false))) ?? []
        // Termina en el día, y desde la segunda de ese día, en su número. El número no dice cuál es
        // más nueva: si se movió una, la siguiente ocupa su nombre. En un mismo día lo dice cuándo
        // se creó; entre días no, porque al duplicar una o traerla de otro disco eso cambia.
        let copias = nombres.filter {
            $0.hasPrefix(comienzo)
                && $0.dropFirst(comienzo.count).wholeMatch(of: /\d{4}-\d{2}-\d{2}(-\d+)?/) != nil
        }
        .map { nombre -> (archivo: URL, dia: Substring, creada: Date) in
            let archivo = carpeta.appending(path: nombre)
            let datos = try? FileManager.default.attributesOfItem(
                atPath: archivo.path(percentEncoded: false))
            let creada = datos?[.creationDate] as? Date ?? .distantPast
            return (archivo, nombre.dropFirst(comienzo.count).prefix(10), creada)
        }
        return copias.max { ($0.dia, $0.creada) < ($1.dia, $1.creada) }?.archivo
    }

    // MARK: recuperar un respaldo

    struct Propuesta: Equatable {
        let archivo: URL
        let visto: RespaldoVisto
        /// `nil` si no se pudo leer lo que hay hoy.
        let hoy: LoQueHay?
    }

    /// Todo pasa en una sola hoja: mientras está, en la ventana no se escribe.
    enum Recuperacion: Equatable {
        case revisando
        case porConfirmar(Propuesta)
        case recuperando
        case termino(FinDeRecuperar)
    }

    private(set) var recuperacion: Recuperacion?
    /// Las pruebas miran o rompen algo aquí: la base ya cambió y todavía no se abre.
    @ObservationIgnored var antesDeReabrir: @MainActor () -> Void = {}
    /// Abre el panel del sistema para elegir el archivo.
    @ObservationIgnored var alElegirRespaldo: @MainActor () -> Void = {}

    var sePuedeRecuperar: Bool {
        guard !esPrueba, !respaldando, recuperacion == nil, ficha == nil, previa == nil else {
            return false
        }
        if empresa != nil { return editor?.aviso != .guardando }
        return primero.aviso != .abriendo && primero.aviso != .guardando
    }

    /// Lo que no está guardado se decide antes de elegir el archivo.
    func pedirRecuperar() {
        guard sePuedeRecuperar else { return }
        if sinGuardar { alPreguntar(.recuperar) } else { hacer(.recuperar) }
    }

    /// Mira qué trae. No cambia nada.
    func revisarRespaldo(_ archivo: URL) async {
        guard sePuedeRecuperar else { return }
        dejarDeAbrir()
        recuperacion = .revisando
        do {
            let visto = try await puente.revisar(
                respaldo: archivo.path(percentEncoded: false), para: ruta)
            let hoy = try? await puente.resumen()
            recuperacion = .porConfirmar(Propuesta(archivo: archivo, visto: visto, hoy: hoy))
        } catch {
            // Mirar un respaldo no toca la base.
            var fin = FinDeRecuperar.noSePudo(motivo(error, archivo))
            fin.decirQueNoCambiaron()
            recuperacion = .termino(fin)
        }
    }

    /// La persona ya vio qué trae y dijo que sí.
    func recuperar() async {
        guard case .porConfirmar(let propuesta) = recuperacion else { return }
        let archivo = propuesta.archivo
        recuperacion = .recuperando
        dejarDeAbrir()
        // Antes de tocar la base: si la app muere a la mitad, no se aplica sobre la recuperada.
        guard apartar() else {
            recuperacion = .termino(
                .noSePudo("No se pudo escribir en la carpeta de getfactura. Tus datos no cambiaron."))
            return
        }
        let vieja = cualBase()
        await puente.cerrar()
        var recuperado: Recuperado?
        var falla: ErrorPuente?
        do {
            recuperado = try await puente.recuperar(
                respaldo: archivo.path(percentEncoded: false), en: ruta)
        } catch {
            falla = error as? ErrorPuente ?? .interno
        }
        antesDeReabrir()
        // `nil`: el disco no deja ver cuál quedó.
        let nueva = cualBase()
        let cambio = nueva != nil && nueva != vieja
        let sigueLaMisma = nueva != nil && nueva == vieja
        await reabrir()
        var noAbrio: String?
        if case .noAbrio(let motivo) = primero.aviso { noAbrio = motivo }

        if let recuperado {
            let anterior = recuperado.anterior.map { URL(filePath: $0) }
            recuperacion = .termino(.recuperado(propuesta, anterior: anterior, noAbrio: noAbrio))
        } else {
            var fin = FinDeRecuperar.noSePudo(motivo(falla ?? .interno, archivo))
            if cambio { fin.titulo = "El respaldo quedó puesto, pero algo falló" }
            if falla?.esIncierto != false, !sigueLaMisma {
                fin.textos.append("No se sabe si el respaldo alcanzó a quedar: mira si tus datos están bien.")
            }
            // Se mira, no se supone: la misma base, y con lo mismo que antes de pedirlo.
            if sigueLaMisma, noAbrio == nil, let hoy = propuesta.hoy, (try? await puente.resumen()) == hoy {
                fin.decirQueNoCambiaron()
            }
            if let noAbrio {
                fin.textos.append("Además, tus datos no se pudieron abrir. \(noAbrio)")
                if FileManager.default.fileExists(atPath: ruta) {
                    // La carpeta y no la base: sola, puede estar incompleta.
                    let carpeta = baseReal.deletingLastPathComponent()
                    fin.textos.append(
                        "Están en la carpeta \(carpeta.path(percentEncoded: false)) "
                            + "Si la copias, cópiala entera.")
                    fin.archivo = carpeta
                }
            }
            recuperacion = .termino(fin)
        }
    }

    private func apartar() -> Bool {
        let archivos = FileManager.default
        guard archivos.fileExists(atPath: anotado) else { return true }
        try? archivos.removeItem(atPath: apartado)
        return (try? archivos.moveItem(atPath: anotado, toPath: apartado)) != nil
    }

    /// Con la base ya abierta. Si la app murió antes de cambiarla, o no se pudo, el pedido sigue
    /// siendo suyo. Lo demás es de una base que ya no está.
    private func devolverApartado() {
        let archivos = FileManager.default
        let carpeta = URL(filePath: anotado).deletingLastPathComponent()
        let comienzo = URL(filePath: anotado).lastPathComponent + ".apartado-"
        let suyo = apartado
        let nombres = (try? archivos.contentsOfDirectory(
            atPath: carpeta.path(percentEncoded: false))) ?? []
        for nombre in nombres where nombre.hasPrefix(comienzo) {
            let este = carpeta.appending(path: nombre).path(percentEncoded: false)
            if este == suyo { try? archivos.moveItem(atPath: este, toPath: anotado) }
            try? archivos.removeItem(atPath: este)
        }
    }

    private var baseReal: URL { URL(filePath: ruta).resolvingSymlinksInPath() }

    /// Distingue la base de otra que ocupe su lugar: recuperar pone un archivo nuevo.
    private func cualBase() -> Int? {
        let real = baseReal.path(percentEncoded: false)
        return try? FileManager.default.attributesOfItem(atPath: real)[.systemFileNumber] as? Int
    }

    /// Parte de nuevo con lo que haya en la base: nada de lo que estaba en la ventana vale.
    private func reabrir() async {
        noticia = nil
        falla = nil
        porDescartar = nil
        empresa = nil
        hayMasEmpresas = false
        primero = EstadoBorrador(puente: puente, ruta: ruta)
        conectarPrimero()
        await primero.iniciar()
        // Si hay empresa, ya se entró a su lista.
        if empresa == nil {
            lista = nil
            pantalla = .primero
        }
    }

    /// Cierra la hoja, si no está a la mitad de algo.
    func cerrarRecuperacion() {
        switch recuperacion {
        case .porConfirmar, .termino: recuperacion = nil
        case .revisando, .recuperando, nil: break
        }
    }

    /// La persona acaba de elegir el archivo: basta su nombre.
    private func motivo(_ error: any Error, _ archivo: URL) -> String {
        (error as? ErrorPuente ?? .interno).message.replacingOccurrences(
            of: archivo.path(percentEncoded: false), with: archivo.lastPathComponent)
    }

    // MARK: ir de un lado a otro

    /// Pregunta antes si hay algo sin guardar.
    func ir(a destino: Destino) {
        guard empresa != nil, ficha == nil else { return }
        guard sinGuardar else { return hacer(destino) }
        dejarDeAbrir()
        alPreguntar(destino)
    }

    /// Ya se decidió qué pasa con lo que había sin guardar.
    func hacer(_ destino: Destino) {
        if destino == .recuperar {
            if empresa != nil { dejarDeAbrir() }
            alElegirRespaldo()
            return
        }
        guard let empresa else { return }
        dejarDeAbrir()
        switch destino {
        case .lista:
            pantalla = .lista
            lista?.cargar()
        case .nuevo:
            pantalla = .editor(EstadoEditor(puente: puente, empresa: empresa.id))
        case .borrador(let id):
            abrir("el borrador") { [weak self, puente] in
                let visto = try await puente.borrador(empresa: empresa.id, id: id)
                // Mientras tanto pudo irse a otra parte.
                if !Task.isCancelled { self?.abrir(visto) }
            } otraVez: { [weak self] in
                // Mientras bajaba el cartel se pudo escribir: se pregunta de nuevo.
                self?.ir(a: .borrador(id))
            }
        case .recuperar, .cerrar: break
        }
    }

    /// Lee algo y lo abre. Lo último que se pide es lo que vale.
    private func abrir(
        _ que: String, _ leer: @escaping @MainActor () async throws -> Void,
        otraVez: (@MainActor () -> Void)? = nil
    ) {
        dejarDeAbrir()
        esperando = que
        abriendo = Task { [weak self] in
            do {
                try await leer()
            } catch {
                if !Task.isCancelled {
                    self?.noSeAbrio(que, error) { [weak self] in
                        if let otraVez { otraVez() } else { self?.abrir(que, leer) }
                        await self?.abriendo?.value
                    }
                }
            }
            // Si se canceló, lo que se espera es otra cosa.
            if !Task.isCancelled { self?.esperando = nil }
        }
    }

    private func noSeAbrio(
        _ que: String, _ error: any Error, reintentar: @escaping @MainActor () async -> Void
    ) {
        falla = Falla(
            que: que, motivo: (error as? ErrorPuente ?? .interno).message, reintentar: reintentar)
    }

    /// Espera a que el cartel termine de irse: si vuelve a fallar, baja otro. Si mientras tanto se
    /// pide otra cosa, vale esa.
    func reintentar(_ falla: Falla, tras espera: Duration = .milliseconds(300)) {
        dejarDeAbrir()
        let mio = turno
        abriendo = Task {
            try? await Task.sleep(for: espera)
            guard turno == mio else { return }
            // Lo que sigue corta lo que se esté abriendo: que no se corte a sí mismo.
            abriendo = nil
            await falla.reintentar()
        }
    }

    private func dejarDeAbrir() {
        turno += 1
        abriendo?.cancel()
        esperando = nil
    }

    private func abrir(_ visto: BorradorVisto, con iva: PrecioConIva = PrecioConIva()) {
        guard let empresa else { return }
        let editor = EstadoEditor(puente: puente, empresa: empresa.id, visto: visto)
        editor.seguir(con: iva)
        pantalla = .editor(editor)
    }

    func entrar(a nueva: EmpresaResumida) {
        empresa = nueva
        let puente = self.puente
        lista = EstadoBusqueda { [weak self] buscar, estado, pagina in
            let hallados = try await puente.borradores(
                empresa: nueva.id, estado: estado, buscar: buscar, pagina: pagina)
            if hallados.datos.isEmpty, estado == nil, buscar.isEmpty, pagina == 1 {
                let descartados = try await puente.borradores(
                    empresa: nueva.id, estado: .descartado, buscar: "", pagina: 1)
                self?.hayDescartados = !descartados.datos.isEmpty
            }
            return hallados
        }
        hacer(.lista)
    }

    // MARK: mis datos

    var sePuedeEmpezar: Bool {
        enPrimero && ficha == nil && primero.aviso == .guardado && !primero.sinGuardar
    }

    var sePuedeHacerOtro: Bool {
        if empresa != nil { return true }
        return enPrimero && ficha == nil && primero.seEscribe && primero.aviso != .guardando
    }

    /// ⌘N y el menú. Sin empresa hacen lo mismo que «Agregar mis datos», o dicen qué falta.
    func hacerOtro() {
        guard sePuedeHacerOtro else { return }
        if empresa != nil {
            ir(a: .nuevo)
        } else if sePuedeEmpezar {
            agregarDatos()
        } else {
            primero.pedirOtro()
        }
    }

    func agregarDatos() {
        guard sePuedeEmpezar else { return }
        ficha = EstadoFicha(titulo: "Mis datos") { [weak self] datos, _ in
            try await self?.empezar(datos)
        }
    }

    var sePuedenVerMisDatos: Bool { ficha == nil && (empresa != nil || sePuedeEmpezar) }

    /// Los de la empresa, si ya hay; si no, para agregarlos.
    func misDatos() {
        guard let empresa else {
            agregarDatos()
            return
        }
        let puente = self.puente
        abrirFicha(titulo: "Mis datos", que: "«Mis datos»") {
            try await puente.empresa(empresa.id)
        } guardar: { [weak self] datos, version in
            let quedo = try await puente.editar(empresa: empresa.id, ficha: datos, version: version)
            self?.empresa = EmpresaResumida(
                id: quedo.id, nombre: quedo.ficha.nombre, identificador: quedo.ficha.identificador)
        }
    }

    /// Para corregir algo guardado. El borrador abierto sigue debajo, con lo escrito.
    private func abrirFicha(
        titulo: String, que: String,
        leer: @escaping @MainActor () async throws -> FichaGuardada,
        guardar: @escaping @MainActor (Ficha, Int64) async throws -> Void
    ) {
        guard ficha == nil else { return }
        abrir(que) { [weak self] in
            let guardada = try await leer()
            guard !Task.isCancelled, let self, self.ficha == nil else { return }
            ficha = EstadoFicha(titulo: titulo, guardada: guardada, leer: leer) {
                [weak self] datos, version in
                try await guardar(datos, version ?? guardada.version)
                await self?.editor?.revisarLoQueFalta()
                self?.ficha = nil
            }
        }
    }

    private func empezar(_ datos: Ficha) async throws {
        // Un intento anterior pudo terminar sin que se supiera.
        if let hecha = try await puente.inicio().empresas.first {
            olvidar()
            ficha = nil
            contar(hecha)
            entrar(a: hecha)
            return
        }
        let pedido = try PedidoEmpezar(empresa: EmpresaNueva(datos))
        try anotar(pedido)
        antesDeEmpezar()
        try await terminar(pedido)
    }

    /// Lo que se hizo sin que la persona lo viera. Queda arriba hasta que lo cierra.
    var noticia: String?

    private func contar(_ hecha: EmpresaResumida) {
        noticia =
            "Quedó guardado un intento anterior de «Mis datos»: «\(hecha.nombre)», "
            + "RUT \(Rut.mostrar(hecha.identificador)). Si después cambiaste algo, eso no quedó: "
            + "corrígelo en «Mis datos»."
    }

    /// La persona salió de una ficha. Si «Mis datos» quedó sin respuesta, se averigua ahora: no se
    /// crea después algo que ya decidió no guardar.
    func cerrarFicha() {
        ficha = nil
        guard empresa == nil, FileManager.default.fileExists(atPath: anotado) else { return }
        abriendo = Task {
            // Si tampoco responde, queda anotado, y al abrir se cuenta cómo terminó.
            guard let inicio = try? await puente.inicio(), !Task.isCancelled else { return }
            // Mientras tanto pudo volver a la ficha o seguir escribiendo.
            guard ficha == nil, empresa == nil else { return }
            guard let hecha = inicio.empresas.first else { return olvidar() }
            guard !primero.sinGuardar else { return }
            olvidar()
            contar(hecha)
            entrar(a: hecha)
        }
    }

    private func terminar(_ pedido: PedidoEmpezar) async throws {
        do {
            let empezado = try await puente.mandar(pedido)
            olvidar()
            ficha = nil
            entrar(a: empezado.empresa)
            if let borrador = empezado.borrador { abrir(borrador, con: primero.iva) }
        } catch {
            // Rechazado: no cambió nada. Si no se sabe, el pedido sigue anotado.
            if (error as? ErrorPuente)?.esIncierto == false { olvidar() }
            throw error
        }
    }

    /// Al abrir la app. `true` si todavía no hay empresa y se sigue con el primer borrador.
    private func retomar() async throws -> Bool {
        let inicio = try await puente.inicio()
        devolverApartado()
        if let primera = inicio.empresas.first {
            // Si había algo anotado, alcanzó a terminar.
            if FileManager.default.fileExists(atPath: anotado) { contar(primera) }
            olvidar()
            hayMasEmpresas = inicio.empresas.count > 1
            entrar(a: primera)
            return false
        }
        guard let texto = try? String(contentsOfFile: anotado, encoding: .utf8) else { return true }
        guard let pedido = PedidoEmpezar(anotado: texto) else {
            olvidar()
            return true
        }
        do {
            try await terminar(pedido)
            if let empresa { contar(empresa) }
            return false
        } catch let error as ErrorPuente where !error.esIncierto {
            return true
        }
    }

    /// Solo lo lee esta cuenta: lleva los datos de la persona.
    private func anotar(_ pedido: PedidoEmpezar) throws {
        olvidar()
        let quedo = FileManager.default.createFile(
            atPath: anotado, contents: Data(pedido.texto.utf8),
            attributes: [.posixPermissions: 0o600])
        guard quedo else {
            throw ErrorPuente(
                code: "no_se_anoto",
                message: "No se pudo escribir en la carpeta de getfactura. Revisa si queda espacio.")
        }
    }

    private func olvidar() { try? FileManager.default.removeItem(atPath: anotado) }

    // MARK: cliente nuevo

    var sePuedeCrearCliente: Bool {
        guard let editor, ficha == nil else { return false }
        return editor.seEscribe && editor.aviso != .guardando
    }

    var sePuedeVerElCliente: Bool { ficha == nil && editor?.cliente != nil }

    func verCliente() {
        guard sePuedeVerElCliente, let editor, let empresa, let cliente = editor.cliente else {
            return
        }
        let puente = self.puente
        abrirFicha(titulo: "Cliente", que: "la ficha del cliente") {
            try await puente.cliente(empresa: empresa.id, id: cliente.id)
        } guardar: { datos, version in
            let quedo = try await puente.editar(
                empresa: empresa.id, cliente: cliente.id, ficha: datos, version: version)
            editor.actualizar(
                Cliente(
                    id: quedo.id, nombre: quedo.ficha.nombre,
                    identificador: quedo.ficha.identificador))
        }
    }

    /// Sin salir del borrador.
    func crearCliente() {
        guard sePuedeCrearCliente, let editor, let empresa else { return }
        let nuevo = ClienteNuevo(puente: puente, empresa: empresa.id)
        ficha = EstadoFicha(titulo: "Crear cliente", leer: { try await nuevo.leer() }) {
            [weak self] datos, version in
            editor.elegir(try await nuevo.guardar(datos, version: version))
            self?.ficha = nil
        }
    }
}
