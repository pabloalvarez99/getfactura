import AppKit
import Comun
import PDFKit

/// Usa la ventana como la persona: con teclas, mandadas a la propia ventana. No pide permisos.
/// Va en varias aperturas de la app, en este orden, y cada una comprueba lo que dejó la anterior.
@MainActor
struct Recorrido {
    enum Parte: String, Sendable {
        /// Base nueva. Escribir, Enter, escribir, Enter: guardado. ⌘W cierra sin preguntar.
        case dosToques = "--dos-toques"
        /// Cambia el precio a 60.000; ⌘W pregunta; Esc vuelve; ⌘S guarda. También ⌘+ y ⌘0.
        case cambios = "--cambios"
        /// ⌘W y «Guardar y cerrar» con un precio malo: no cierra y el foco vuelve ahí. Después,
        /// ⌘Q y «Guardar y cerrar» con 70.000: guarda y sale.
        case guardarYCerrar = "--guardar-y-cerrar"
        /// Quita el IVA de un precio final y elige un total cercano. Después, ⌘W y «Cerrar sin
        /// guardar» con 80.000: sale y no guarda.
        case cerrarSinGuardar = "--cerrar-sin-guardar"
        /// Está 70.000.
        case reabrir = "--reabrir"
        /// Agrega sus datos, y la app muere con el pedido anotado y sin hacer.
        case misDatos = "--mis-datos"
        /// Al abrir termina sola lo pendiente. Cliente nuevo, segundo borrador y buscar el primero.
        case retomar = "--retomar"
        /// Al borrador de la empresa le faltan datos: se completan desde el aviso, y queda completo.
        case completar = "--completar"
        /// Descarta el del almacén: pregunta, sale de la lista y se ve al filtrar por «Descartado».
        case descartar = "--descartar"
        /// Vista previa de un borrador de 1 ítem y de uno de 60, y el PDF de cada uno.
        case previa = "--previa"
        /// Un respaldo hecho, y uno que no se puede porque el archivo ya existe.
        case respaldar = "--respaldar"
        /// Respalda, cambia el precio, recupera, y vuelve el de antes.
        case recuperar = "--recuperar"
        /// En `Muerte.swift`: la app muere al decir «Guardado», y después está todo.
        case morirPrimero = "--morir-primero"
        case siguePrimero = "--sigue-primero"
        case morirEmpresa = "--morir-empresa"
        case sigueEmpresa = "--sigue-empresa"
        /// En `CerrarDemorado.swift`: el motor no contesta, se aprieta «Cerrar igual», y al abrir está
        /// lo que de verdad quedó. Primero al guardar, y después con la hoja de recuperar.
        case cerrarGuardando = "--cerrar-guardando"
        case trasGuardando = "--tras-guardando"
        case cerrarRecuperando = "--cerrar-recuperando"
        case trasRecuperando = "--tras-recuperando"
        /// En `Lleno.swift`, solo con `armar.sh lleno`: el disco lleno de verdad, y abrir después.
        case lleno = "--lleno"
        case despuesDeLleno = "--despues-de-lleno"
        /// En `RecorridoDePrueba.swift`: «Probar documentos» de punta a punta, solo con teclas. Después,
        /// lo mismo con la letra más grande, y en oscuro.
        case documentos = "--documentos"
        case documentosGrande = "--documentos-grande"
        case documentosOscuro = "--documentos-oscuro"

        var esDeDocumentos: Bool { [.documentos, .documentosGrande, .documentosOscuro].contains(self) }

        /// El precio que tiene que estar guardado al partir.
        private var precioAlAbrir: String? {
            switch self {
            case .dosToques, .morirPrimero, .siguePrimero, .morirEmpresa, .sigueEmpresa, .lleno, .despuesDeLleno,
                .cerrarGuardando, .trasGuardando, .cerrarRecuperando, .trasRecuperando, .documentos,
                .documentosGrande, .documentosOscuro:
                nil
            case .cambios: "50000"
            case .guardarYCerrar: "60000"
            case .cerrarSinGuardar, .reabrir, .misDatos, .retomar, .completar, .descartar, .previa, .respaldar,
                .recuperar:
                "70000"
            }
        }

        /// Si la parte anterior falló, `armar.sh` da una base nueva: aquí queda como la habría
        /// dejado. Así una falla no tapa las demás.
        func sembrar(en ruta: String) async {
            if [.morirEmpresa, .lleno, .cerrarGuardando].contains(self),
                !FileManager.default.fileExists(atPath: ruta) {
                return await sembrarSoloEmpresa(en: ruta)
            }
            guard let precio = precioAlAbrir, !FileManager.default.fileExists(atPath: ruta) else {
                return
            }
            let item = Item(
                descripcion: "Asesoría", cantidad: "1", precioUnitario: precio, impuesto: "iva")
            let contenido = Contenido(fecha: Fecha.hoy(), items: [item])
            do {
                let puente = Puente()
                try await puente.abrir(ruta)
                _ = try await puente.guardar(pais: "CL", borrador: contenido, version: nil)
                let pedido = try PedidoEmpezar(
                    empresa: EmpresaNueva(identificador: "11111111-1", nombre: "Ejemplo SpA"))
                if self == .retomar {
                    try Data(pedido.texto.utf8).write(to: URL(filePath: ruta + ".empezar"))
                }
                if self == .completar || self == .descartar {
                    let empresa = try await puente.mandar(pedido).empresa.id
                    let almacen = Ficha(
                        identificador: "22222222-2", nombre: "Almacén Inventado Ltda.")
                    let cliente = try await puente.mandar(
                        PedidoConClave<Cliente>(empresa: empresa, cliente: almacen))
                    var suyo = contenido
                    suyo.clienteId = cliente.id
                    _ = try await puente.mandar(
                        PedidoConClave<BorradorVisto>(empresa: empresa, borrador: suyo))
                }
                if self == .previa { try await sembrarParaVer(puente, pedido) }
                await puente.cerrar()
            } catch {
                fallar("No se pudo preparar la base de \(rawValue): \(error)")
            }
            print("Nota: \(rawValue) parte con una base preparada, no con la de la parte anterior.")
        }

        private func sembrarSoloEmpresa(en ruta: String) async {
            do {
                let puente = Puente()
                try await puente.abrir(ruta)
                _ = try await puente.mandar(
                    PedidoEmpezar(
                        empresa: EmpresaNueva(identificador: "11111111-1", nombre: "Ejemplo SpA")))
                await puente.cerrar()
            } catch {
                fallar("No se pudo preparar la base de \(rawValue): \(error)")
            }
        }

        /// «Almacén» tiene 1 ítem. «Taller» tiene 60, con descuentos, exentos y notas.
        private func sembrarParaVer(_ puente: Puente, _ pedido: PedidoEmpezar) async throws {
            let empresa = try await puente.mandar(pedido).empresa.id
            let ficha = Ficha(
                identificador: "22222222-2", nombre: "Almacén Inventado Ltda.",
                actividad: "Almacén", direccion: "Pasaje Falso 45", localidad: "Maipú")
            let otra = Ficha(identificador: "33333333-3", nombre: "Taller Inventado SpA")
            let almacen = try await puente.mandar(
                PedidoConClave<Cliente>(empresa: empresa, cliente: ficha))
            let taller = try await puente.mandar(
                PedidoConClave<Cliente>(empresa: empresa, cliente: otra))
            let uno = Item(
                descripcion: "Asesoría", cantidad: "1", precioUnitario: "70000", impuesto: "iva")
            let muchos = (1...60).map { numero in
                Item(
                    descripcion: "Repuesto número \(numero).",
                    cantidad: "\(numero)", precioUnitario: "1990",
                    descuento: numero % 7 == 0 ? Descuento(tipo: "porcentaje", valor: "10") : nil,
                    impuesto: numero % 10 == 0 ? "exento" : "iva")
            }
            for contenido in [
                Contenido(clienteId: almacen.id, fecha: "2026-12-24", items: [uno]),
                Contenido(
                    clienteId: taller.id, fecha: "2026-12-24",
                    notas: "Entrega en dos partes.\nEl resto, en enero.", descuentoGlobal: "5",
                    items: muchos),
            ] {
                _ = try await puente.mandar(
                    PedidoConClave<BorradorVisto>(empresa: empresa, borrador: contenido))
            }
        }
    }

    /// Un botón de una hoja, sea de AppKit o de SwiftUI.
    struct Boton {
        let nombre: String
        /// «⌘d», «⏎», «⎋»… o vacío si no se sabe.
        let atajo: String
        let apretar: () -> Void
    }

    let app: EstadoApp
    let letra: Letra
    let ventana: NSWindow
    let carpeta: URL
    let parte: Parte
    /// Solo en la ventana de «Probar documentos».
    let prueba: EstadoPrueba?
    var estado: EstadoBorrador { app.primero }

    init(
        _ parte: Parte, _ app: EstadoApp, _ letra: Letra, _ ventana: NSWindow, _ carpeta: URL,
        prueba: EstadoPrueba? = nil
    ) {
        self.parte = parte
        self.app = app
        self.letra = letra
        self.ventana = ventana
        self.carpeta = carpeta
        self.prueba = prueba
    }

    func hacer() async {
        // Si otra app no suelta el primer plano, se sigue igual: las teclas van directo a la ventana.
        for _ in 0..<100 where !ventana.isKeyWindow {
            try? await Task.sleep(for: .milliseconds(20))
        }
        if !ventana.isKeyWindow {
            print("Nota: la ventana no está en primer plano; las teclas van directo a ella.")
        }
        switch parte {
        case .dosToques: await dosToques()
        case .cambios: await cambios()
        case .guardarYCerrar: await guardarYCerrar()
        case .cerrarSinGuardar: await cerrarSinGuardar()
        case .reabrir: await reabrir()
        case .misDatos: await misDatos()
        case .retomar: await retomar()
        case .completar: await completar()
        case .descartar: await descartar()
        case .previa: await previa()
        case .respaldar: await respaldar()
        case .recuperar: await recuperar()
        case .morirPrimero: await morirPrimero()
        case .siguePrimero: await siguePrimero()
        case .morirEmpresa: await morirEmpresa()
        case .sigueEmpresa: await sigueEmpresa()
        case .cerrarGuardando: await cerrarGuardando()
        case .trasGuardando: await trasGuardando()
        case .cerrarRecuperando: await cerrarRecuperando()
        case .trasRecuperando: await trasRecuperando()
        case .lleno: await lleno()
        case .despuesDeLleno: await despuesDeLleno()
        case .documentos, .documentosGrande, .documentosOscuro: await documentos()
        }
    }

    private func dosToques() async {
        await esperar("abre vacía") { estado.aviso == .nuevo }
        await esperar("el foco parte en «Qué vendiste»") { campoConFoco == 0 }
        await foto("r1-abierta")
        await escribir("Asesoría")
        await esperar("se lee lo que se vendió") { estado.descripcion == "Asesoría" }
        await foto("r2-que-vendiste")
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        // Pasar al precio no intentó guardar.
        comprobar("sigue sin guardar", estado.aviso == .sinGuardar)
        // Como se escribe en Chile.
        await escribir("$ 50.000.-")
        await esperar("se ve el total") {
            estado.precio == "$ 50.000.-" && estado.totales?.total == "59500"
        }
        await foto("r3-precio")
        await tecla("\r", codigo: 36)
        await esperar("Enter guarda") { estado.aviso == .guardado && !estado.sinGuardar }
        comprobar("el precio queda como se entendió: \(estado.precio)", estado.precio == "50.000")
        await foto("r4-guardado")
        print("Dos toques: Enter y Enter. Guardado.")
        await cerrarSinPregunta()
    }

    private func cambios() async {
        await esperar("al reabrir está lo guardado") { hay("Asesoría", "50.000") }
        await esperar("el foco parte en «Qué vendiste»") { campoConFoco == 0 }
        await foto("r5-reabierta")

        await agrandarYVolver()

        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        await cambiarPrecio("60.000")
        await esperar("se cambió el precio") {
            estado.precio == "60.000" && estado.aviso == .sinGuardar && estado.totales?.total == "71400"
        }

        await tecla("n", codigo: 45, .command)
        await esperar("⌘N dice que primero hay que guardar") {
            estado.loQueSigue?.contains("primero guarda") == true && ventana.attachedSheet == nil
        }
        await foto("r6-otro-sin-guardar")

        await tecla("w", codigo: 13, .command)
        await tecla("\u{1b}", codigo: 53, en: await pregunta("⌘W pregunta"))
        await esperar("Esc sigue escribiendo") { ventana.attachedSheet == nil }
        comprobar("no se perdió nada", ventana.isVisible && estado.precio == "60.000" && estado.sinGuardar)

        await tecla("s", codigo: 1, .command)
        await esperar("⌘S guarda") { estado.aviso == .guardado && !estado.sinGuardar }
        await foto("r7-guardado-con-comando")
        print("⌘W preguntó, Esc volvió y ⌘S guardó.")
        await cerrarSinPregunta()
    }

    private func guardarYCerrar() async {
        await esperar("al reabrir está el cambio") { hay("Asesoría", "60.000") }
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        // Coma y tres cifras: antes se guardaba como $70.
        await cambiarPrecio("70,000")
        await esperar("se cambió el precio") { estado.precio == "70,000" }
        // Con el foco en otra parte: tiene que volver al precio, que es lo malo.
        ventana.makeFirstResponder(camposDeTexto[0])
        await esperar("el foco está en «Qué vendiste»") { campoConFoco == 0 }

        await tecla("w", codigo: 13, .command)
        let primera = await pregunta("⌘W pregunta")
        await apretar("Guardar y cerrar", "⏎", en: primera, "con un precio malo no se cierra") {
            guard case .noGuardado = estado.aviso else { return false }
            return ventana.attachedSheet == nil && ventana.isVisible
        }
        await esperar("el foco vuelve al precio") { campoConFoco == 1 }
        await foto("r8-el-foco-vuelve-al-error")

        await cambiarPrecio("70.000")
        await esperar("se corrigió el precio") { estado.precio == "70.000" && estado.sinGuardar }
        await tecla("q", codigo: 12, .command)
        let ultima = await pregunta("⌘Q pregunta")
        print("«Guardar y cerrar» no cerró con un error, y ⌘Q preguntó.")
        fflush(nil)
        await apretar("Guardar y cerrar", "⏎", en: ultima, "«Guardar y cerrar» guarda y sale") {
            false
        }
    }

    /// «$100.000 final» tiene neto justo; «$34.000», no. Nada se guarda.
    private func precioFinal() async {
        await cambiarPrecio("100.000")
        await esperar("se cambió el precio") { estado.precio == "100.000" && estado.sePuedeQuitarIva }
        await quitarIva("el campo pasa al neto") { estado.precio == "84.034" && estado.ivaQuitado }
        await esperar("y se ve en el campo") { camposDeTexto.last?.stringValue == "84.034" }
        await esperar("el total es el acordado") { estado.totales?.total == "100000" }
        await foto("r9-con-iva")
        await tecla("e", codigo: 14, .command)
        await esperar("⌘E otra vez lo deshace") {
            estado.precio == "100.000" && camposDeTexto.last?.stringValue == "100.000"
        }

        await cambiarPrecio("34.000")
        await esperar("se cambió el precio") { estado.precio == "34.000" && estado.sePuedeQuitarIva }
        await quitarIva("sin neto justo, se elige") { estado.eligiendoIva }
        comprobar("nada cambió todavía", estado.precio == "34.000")
        await foto("r9-elegir-total")
        await tecla("\r", codigo: 36)
        if await paso(en: .milliseconds(500), { !estado.eligiendoIva || !estado.sinGuardar }) {
            noPaso("con un total por elegir, Enter no guarda")
        }
        guard case .elegir(let opciones) = estado.iva.paso(para: estado.precio), opciones.count == 2
        else { noPaso("hay dos totales para elegir") }
        if ventana.isKeyWindow {
            await tecla("2", codigo: 19, .command)
        } else {
            print("Nota: ⌘2 no llega con la ventana atrás; el total se eligió directo.")
            estado.elegir(neto: opciones[1])
        }
        await esperar("queda el total elegido") {
            estado.precio == "28.572" && estado.totales?.total == "34001"
        }
        await esperar("el foco sigue en el precio") { campoConFoco == 1 }
        print("Precio con IVA: uno justo, deshacer, y uno que se eligió.")
    }

    private func quitarIva(_ que: String, hasta listo: () -> Bool) async {
        clic(en: IvaDelPrecio.pregunta)
        if await paso(en: .seconds(2), listo) { return }
        if ventana.isKeyWindow { noPaso("\(que), con un clic") }
        print("Nota: el clic en «\(IvaDelPrecio.pregunta)» no llegó con la ventana atrás; se usó ⌘E.")
        await tecla("e", codigo: 14, .command)
        await esperar(que, hasta: listo)
    }

    private func cerrarSinGuardar() async {
        await esperar("«Guardar y cerrar» guardó") { hay("Asesoría", "70.000") }
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        await precioFinal()
        await cambiarPrecio("80.000")
        await esperar("se cambió el precio") { estado.precio == "80.000" && estado.sinGuardar }
        await tecla("w", codigo: 13, .command)
        let ultima = await pregunta("⌘W pregunta")
        fflush(nil)
        await apretar("Cerrar sin guardar", "⌘d", en: ultima, "«Cerrar sin guardar» sale") { false }
    }

    private func reabrir() async {
        await esperar("«Cerrar sin guardar» no guardó") { hay("Asesoría", "70.000") }
        await foto("r9-reabierta")
        await tecla("n", codigo: 45, .command)
        let hoja = await pregunta("⌘N lleva a «Mis datos»")
        comprobar("es «Mis datos»", app.ficha?.titulo == "Mis datos")
        await tecla("\u{1b}", codigo: 53, en: hoja)
        if !(await paso(en: .seconds(hoja.isKeyWindow ? 5 : 1), { app.ficha == nil })) {
            if hoja.isKeyWindow { noPaso("Esc cierra «Mis datos»") }
            print("Nota: Esc no llegó con la ventana atrás; «Mis datos» se cerró sin él.")
            app.cerrarFicha()
        }
        await esperar("vuelve al borrador") { ventana.attachedSheet == nil }
        print("Al reabrir está lo guardado, y no lo que se descartó.")
        await cerrarSinPregunta()
    }

    private func misDatos() async {
        await esperar("está el primer borrador") { hay("Asesoría", "70.000") }
        await tecla("d", codigo: 2, .command)
        let hoja = await pregunta("⌘D abre «Mis datos»")
        await esperar("el foco parte en el RUT") { campoConFoco(en: hoja) == 0 }
        await escribir("111111111", en: hoja)
        await tecla("\r", codigo: 36, en: hoja)
        await esperar("Enter pasa al nombre") { campoConFoco(en: hoja) == 1 }
        await escribir("Ejemplo SpA", en: hoja)
        await esperar("el RUT se ordenó solo") {
            app.ficha?.texto(.identificador) == "11.111.111-1"
                && app.ficha?.texto(.nombre) == "Ejemplo SpA"
        }
        await foto("s1-mis-datos", de: hoja)
        await pasarHastaLaComuna(hoja)
        app.antesDeEmpezar = {
            print("La app muere con el pedido anotado y sin hacer.")
            fflush(nil)
            _exit(0)
        }
        await apretar("Guardar", "⏎", en: hoja, "Enter guarda mis datos") { false }
    }

    private func retomar() async {
        // Nadie apretó nada: lo pendiente se terminó al abrir.
        await esperar("al abrir, el borrador ya es de la empresa") {
            app.empresa?.nombre == "Ejemplo SpA" && app.editor?.lineas.first?.precio == "70.000"
        }
        guard let primero = app.editor else { fallar("No hay un borrador abierto.") }
        comprobar("dice lo que falta", primero.faltantes.contains { $0.campo == "cliente" })
        comprobar("cuenta que se hizo", app.noticia?.contains("Ejemplo SpA") == true)
        // Qué vendiste, precio y cantidad.
        await esperar("sin clientes no hay buscador") {
            primero.clientes.noHayNada && camposDeTexto.count == 3
        }
        await foto("s2-el-borrador-en-la-empresa")
        clic(en: VistaApp.cerrarNoticia)
        if !(await paso(en: .seconds(2), { app.noticia == nil })) {
            if ventana.isKeyWindow { noPaso("«Listo» cierra lo que se contó") }
            print("Nota: el clic en «Listo» no llegó con la ventana atrás; se cerró sin él.")
            app.noticia = nil
        }

        await tecla("k", codigo: 40, .command)
        let hoja = await pregunta("⌘K abre «Crear cliente»")
        await esperar("el foco parte en el RUT") { campoConFoco(en: hoja) == 0 }
        await escribir("22222222-2", en: hoja)
        await tecla("\r", codigo: 36, en: hoja)
        await esperar("Enter pasa al nombre") { campoConFoco(en: hoja) == 1 }
        await escribir("Almacén Inventado Ltda.", en: hoja)
        await esperar("se lee el nombre") {
            app.ficha?.texto(.nombre) == "Almacén Inventado Ltda."
        }
        await foto("s3-cliente-nuevo", de: hoja)
        await pasarHastaLaComuna(hoja)
        await apretar("Guardar", "⏎", en: hoja, "el cliente queda en el borrador") {
            ventana.attachedSheet == nil && primero.cliente?.nombre == "Almacén Inventado Ltda."
        }
        await esperar("al cerrar la ficha, el foco queda en un campo") { campoConFoco != nil }
        comprobar("falta guardar el borrador", primero.sinGuardar)
        await tecla("s", codigo: 1, .command)
        await esperar("⌘S guarda") { primero.aviso == .guardado && !primero.sinGuardar }
        await foto("s4-con-cliente")

        await tecla("n", codigo: 45, .command)
        await esperar("⌘N abre uno nuevo") { app.editor != nil && app.editor !== primero }
        guard let segundo = app.editor else { fallar("No hay un borrador nuevo.") }
        await esperar("el foco parte en «Qué vendiste»") { campoConFoco == 0 }
        await esperar("con un cliente sí hay buscador") {
            segundo.clientes.datos.count == 1 && camposDeTexto.count == 4
        }
        await escribir("Taller")
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        await escribir("80.000")
        await esperar("se ve el total") { segundo.totales?.total == "95200" }
        await tecla("\r", codigo: 36)
        await esperar("Enter guarda") { segundo.aviso == .guardado && !segundo.sinGuardar }
        await foto("s5-segundo-borrador")
        print("El segundo borrador también se guarda en dos toques.")

        await tecla("l", codigo: 37, .command)
        await esperar("⌘L vuelve a la lista, con los dos") { filas?.count == 2 }
        await esperar("el foco parte en buscar") { campoConFoco == 0 }
        await foto("s6-lista")
        // `clic` falla si el botón no está. Con la ventana atrás puede no llegar, y se dice.
        clic(en: VistaLista.misDatos)
        if await paso(en: .seconds(2), { ventana.attachedSheet != nil }) {
            guard let hoja = ventana.attachedSheet else { return }
            await tecla("\u{1b}", codigo: 53, en: hoja)
            if !(await paso(en: .seconds(1), { app.ficha == nil })) {
                if hoja.isKeyWindow { noPaso("Esc cierra «Mis datos»") }
                print("Nota: Esc no llegó con la ventana atrás; «Mis datos» se cerró sin él.")
                app.cerrarFicha()
            }
            await esperar("se cierra, y el foco vuelve a buscar") {
                ventana.attachedSheet == nil && campoConFoco == 0
            }
        } else {
            if ventana.isKeyWindow { noPaso("un clic en «Mis datos» abre la ficha") }
            print("Nota: el clic en «Mis datos» no llegó con la ventana atrás.")
        }
        await esperar("el foco sigue en buscar") { campoConFoco == 0 }
        // Las flechas entran a las filas, y Enter abre la marcada.
        let flecha: NSEvent.ModifierFlags = [.function, .numericPad]
        for lugar in [0, 1] {
            await tecla("\u{F701}", codigo: 125, flecha)
            if await paso(en: .seconds(2), { estaMarcada(lugar) }) { continue }
            if ventana.isKeyWindow { noPaso("flecha abajo marca la fila \(lugar + 1)") }
            print("Nota: la flecha no llegó con la ventana atrás; la fila \(lugar + 1) se marcó sin ella.")
            app.lista?.mover(1)
            await esperar("queda marcada la fila \(lugar + 1)") { estaMarcada(lugar) }
        }
        await foto("s6-fila-marcada")
        let marcada = app.lista?.marcado
        await tecla("\r", codigo: 36)
        await esperar("Enter abre la marcada") { app.editor?.visto?.id == marcada }
        await tecla("l", codigo: 37, .command)
        await esperar("⌘L vuelve a la lista") { filas?.count == 2 && campoConFoco == 0 }
        // El segundo no tiene cliente: solo se encuentra por lo que se vendió.
        await escribir("taller")
        await esperar("buscar lo vendido deja uno") {
            filas?.count == 1 && filas?.first?.id == segundo.visto?.id
                && filas?.first?.vendido == "Taller"
        }
        await foto("s7-buscar-lo-vendido")
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        await escribir("almacen")
        await esperar("buscar deja uno") {
            filas?.count == 1 && filas?.first?.cliente?.nombre == "Almacén Inventado Ltda."
        }
        await foto("s7-buscar")
        await tecla("\r", codigo: 36)
        await esperar("Enter abre el que quedó") {
            app.editor?.visto?.id == primero.visto?.id && app.editor?.lineas.first?.precio == "70.000"
        }
        await foto("s8-encontrado")
        print("Mis datos, cliente nuevo, segundo borrador y buscarlo: todo con teclas.")
        await cerrarSinPregunta()
    }

    private func completar() async {
        await esperar("parte en la lista") { filas?.isEmpty == false && campoConFoco == 0 }
        await escribir("almacen")
        await esperar("buscar deja uno") { filas?.count == 1 && app.lista?.buscar == "almacen" }
        await tecla("\r", codigo: 36)
        await esperar("Enter lo abre") { app.editor?.lineas.first?.precio == "70.000" }
        guard let editor = app.editor else { fallar("No hay un borrador abierto.") }
        comprobar("faltan tres datos de la empresa", faltan("empresa", editor) == 3)
        comprobar("faltan tres datos del cliente", faltan("cliente", editor) == 3)
        comprobar("todavía no se puede completar", !editor.sePuedeCompletar)
        await foto("t1-lo-que-falta")

        // Algo escrito y sin guardar: tiene que seguir ahí al volver.
        await esperar("el foco parte en «Qué vendiste»") { campoConFoco == 0 }
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        _ = await altoQuieto(ventana)
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        await escribir("75.000")
        await esperar("se cambió el precio") { editor.lineas.first?.precio == "75.000" }

        let empresaConClic = await llenar(VistaEditor.irAMisDatos, "d", 2, foto: "t2-mis-datos")
        comprobar("ya no falta nada de la empresa", faltan("empresa", editor) == 0)
        comprobar("lo escrito sigue ahí", editor.sinGuardar && editor.lineas.first?.precio == "75.000")
        let clienteConClic = await llenar(VistaEditor.irAlCliente, "i", 34, foto: "t3-cliente")
        comprobar("ya no falta nada del cliente", faltan("cliente", editor) == 0)
        comprobar("lo escrito sigue ahí", editor.sinGuardar && editor.lineas.first?.precio == "75.000")

        // Con el precio nuevo sin guardar: completar lo guarda primero.
        comprobar("ya se puede completar, sin guardar antes", editor.sePuedeCompletar)
        await foto("t4-listo-para-completar")
        await tecla("t", codigo: 17, .command)
        await esperar("⌘T lo marca como completo") {
            editor.estado == .completo && editor.aviso == .guardado
        }
        comprobar(
            "y quedó con el precio nuevo",
            editor.visto?.contenido.items.first?.precioUnitario == "75000")
        await foto("t5-completo")
        let como = empresaConClic && clienteConClic ? "desde el aviso" : "con el teclado, no desde el aviso"
        print("Faltaban datos: se completaron \(como), y quedó como borrador completo.")
        await cerrarSinPregunta()
    }

    private func descartar() async {
        await esperar("parte en la lista") { filas?.isEmpty == false && campoConFoco == 0 }
        await escribir("almacen")
        await esperar("buscar deja uno") { filas?.count == 1 && app.lista?.buscar == "almacen" }
        guard let id = filas?.first?.id else { fallar("La lista está vacía.") }
        await tecla("\r", codigo: 36)
        await esperar("Enter lo abre") { app.editor?.visto?.id == id }
        guard let editor = app.editor else { fallar("No hay un borrador abierto.") }
        let antes = editor.estado

        await elegirEnElMenu("Descartar…")
        let hoja = await pregunta("«Descartar…» pregunta")
        comprobar("todavía no se descarta", editor.estado == antes)
        await foto("u1-pregunta-descartar", de: hoja)
        guard let boton = botones(de: hoja).first(where: { $0.nombre == "Sí, descartar" }) else {
            noPaso("la pregunta tiene «Sí, descartar»")
        }
        // No tiene vuelta: Enter no puede hacerlo.
        comprobar("«Sí, descartar» no es el botón de Enter", boton.atajo != "⏎")
        print("Nota: «Sí, descartar» no tiene atajo; botón apretado directo.")
        boton.apretar()
        await esperar("queda descartado") {
            editor.estado == .descartado && editor.aviso == .guardado && ventana.attachedSheet == nil
        }
        await foto("u2-descartado")

        await tecla("l", codigo: 37, .command)
        await esperar("desaparece de la lista") {
            app.lista?.falla == nil && filas.map { !$0.contains { $0.id == id } } == true
        }
        await foto("u3-ya-no-esta")
        await filtrar(.descartado)
        await esperar("sale al filtrar por «Descartado»") {
            filas?.contains { $0.id == id } == true
                && filas?.allSatisfy { $0.estado == .descartado } == true
        }
        await foto("u4-descartados")
        print("Descartar: preguntó, salió de la lista y se ve al filtrar por «Descartado».")

        // Uno que no existe: dice qué era, y «Reintentar» que vuelve a fallar también se ve.
        app.hacer(.borrador("no-existe"))
        let cartel = await pregunta("baja «No se pudo abrir»")
        comprobar("dice que era el borrador", app.falla?.que == "el borrador")
        await foto("u5-no-se-abrio", de: cartel)
        apretarEnElCartel("Reintentar", cartel)
        await esperar("al fallar otra vez, baja otro cartel") {
            app.falla != nil && ventana.attachedSheet.map { $0 !== cartel } == true
        }
        let otro = await pregunta("está el segundo cartel")
        apretarEnElCartel("Cerrar", otro)
        await esperar("«Cerrar» lo cierra") { app.falla == nil && ventana.attachedSheet == nil }
        print("No se pudo abrir: dijo qué era, y reintentar volvió a decirlo.")
        await cerrarSinPregunta()
    }

    private func previa() async {
        await abrir("almacen")
        guard let editor = app.editor else { fallar("No hay un borrador abierto.") }
        // Con un cambio sin guardar: primero se guarda, y se ve eso.
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        _ = await altoQuieto(ventana)
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        await escribir("75.000")
        await esperar("se cambió el precio") { editor.lineas.first?.precio == "75.000" }
        await mirarPrevia("v1-1-item", items: ["Asesoría"], total: "$89.250", unaHoja: true)
        comprobar("quedó guardado", !editor.sinGuardar)

        await tecla("l", codigo: 37, .command)
        await abrir("taller")
        await mirarPrevia(
            "v2-60-items", items: (1...60).map { "Repuesto número \($0)." }, total: nil,
            unaHoja: false)
        print("Vista previa y PDF: 1 ítem en una hoja y 60 en varias, todas con su marca.")
        await cerrarSinPregunta()
    }

    private func respaldar() async {
        await esperar("parte con lo guardado") { hay("Asesoría", "70.000") }
        await elegirEnElMenu("Respaldar…")
        await esperar("baja el panel para elegir dónde") { ventana.attachedSheet is NSSavePanel }
        guard let panel = ventana.attachedSheet as? NSSavePanel else { return }
        comprobar(
            "propone un nombre con la fecha: \(panel.nameFieldStringValue)",
            panel.nameFieldStringValue.contains(Fecha.hoy()))
        comprobar("dice que no lleva clave", panel.message.contains("no lleva clave"))
        panel.cancel(nil)
        await esperar("Cancelar cierra el panel") { ventana.attachedSheet == nil }
        comprobar("cancelar no respalda", app.respaldo == nil)

        // Al lado de la base de prueba, no en las fotos: es un archivo con datos.
        let archivo = URL(filePath: rutaDeLaBase()).deletingLastPathComponent()
            .appending(path: nombreDeRespaldo(.now))
        print("Nota: el lugar no se eligió en el panel; se le pasó directo a la app.")
        await app.respaldar(en: archivo)
        await verAviso("w1-respaldado") { app.respaldo == .hecho(archivo) }
        guard let bytes = try? Data(contentsOf: archivo) else { noPaso("el respaldo existe") }
        comprobar("el respaldo es una base", bytes.starts(with: Data("SQLite format 3".utf8)))

        await app.respaldar(en: archivo)
        await verAviso("w2-no-se-pudo") {
            if case .noSePudo(let motivo) = app.respaldo { return motivo.contains("otro nombre") && !motivo.contains("/") }
            return false
        }
        comprobar("el que ya estaba no se tocó", (try? Data(contentsOf: archivo)) == bytes)
        await foto("w3-termino")
        print("Respaldo hecho, y uno que no se pudo porque el archivo ya existía.")
        await cerrarSinPregunta()
    }

    private func recuperar() async {
        await esperar("parte con lo guardado") { hay("Asesoría", "70.000") }
        let carpetaDeLaBase = URL(filePath: rutaDeLaBase()).deletingLastPathComponent()
        let archivo = carpetaDeLaBase.appending(path: nombreDeRespaldo(.now))
        await app.respaldar(en: archivo)
        await verAviso("x1-respaldado") { app.respaldo == .hecho(archivo) }

        // El motor anota el cambio en segundos: que no sea el mismo.
        try? await Task.sleep(for: .seconds(1.1))
        await tecla("\r", codigo: 36)
        await esperar("Enter pasa al precio") { campoConFoco == 1 }
        await cambiarPrecio("90.000")
        await esperar("se cambió el precio") { estado.precio == "90.000" }
        await tecla("s", codigo: 1, .command)
        await esperar("⌘S guarda") { hay("Asesoría", "90.000") && !estado.sinGuardar }

        comprobar("sin copias, el menú no ofrece lo anterior", !ofreceLoAnterior)
        await elegirEnElMenu("Recuperar un respaldo…")
        await esperar("baja el panel para elegir el archivo") { ventana.attachedSheet is NSOpenPanel }
        guard let panel = ventana.attachedSheet as? NSOpenPanel else { return }
        comprobar("dice que todavía no cambia nada", panel.message.contains("no cambia nada"))
        panel.cancel(nil)
        await esperar("Cancelar cierra el panel") { ventana.attachedSheet == nil }
        comprobar("cancelar no revisa", app.recuperacion == nil)

        print("Nota: el archivo no se eligió en el panel; se le pasó directo a la app.")
        await app.revisarRespaldo(archivo)
        guard case .porConfirmar(let propuesta) = app.recuperacion else {
            noPaso("se ve qué trae: \(String(describing: app.recuperacion))")
        }
        comprobar(
            "trae el primer borrador, y hoy también hay uno",
            propuesta.visto.trae.primerBorrador && propuesta.visto.conHuella
                && propuesta.hoy?.primerBorrador == true)
        comprobar(
            "se nota que el respaldo es más viejo",
            propuesta.hoy.map { propuesta.visto.trae.esMasViejo(que: $0) } == true)
        let hoja = await pregunta("baja la comparación")
        await foto("x2-que-trae", de: hoja)
        await tecla("\r", codigo: 36, en: hoja)
        try? await Task.sleep(for: .milliseconds(500))
        comprobar("Enter no recupera", app.recuperacion == .porConfirmar(propuesta))

        await apretar(VistaRecuperar.recuperar, en: hoja, siNo: { await app.recuperar() }) {
            app.recuperacion != .porConfirmar(propuesta)
        }
        await esperar("termina de recuperar") {
            if case .termino = app.recuperacion { return true }
            return false
        }
        guard case .termino(let fin) = app.recuperacion else { return }
        comprobar("recuperó: \(fin.titulo) \(fin.textos)", fin.bien)
        await foto("x3-recuperado", de: hoja)
        guard let anterior = fin.archivo else { noPaso("dice dónde quedó lo de antes") }
        // No se elige: abriría el Finder.
        comprobar("después se encuentra desde el menú", ofreceLoAnterior)
        comprobar(
            "y es la misma copia", app.copiaAnterior?.lastPathComponent == anterior.lastPathComponent)
        comprobar("lo de antes está ahí", FileManager.default.fileExists(atPath: anterior.path))

        await apretar(VistaRecuperar.listo, en: hoja, siNo: { app.cerrarRecuperacion() }) {
            app.recuperacion == nil
        }
        await esperar("la hoja se cierra") { ventana.attachedSheet == nil }
        await esperar("volvió el precio de antes") { hay("Asesoría", "70.000") }
        await foto("x4-volvio")
        print("Se recuperó el respaldo: volvió 70.000, y lo de 90.000 quedó aparte.")
        await cerrarSinPregunta()
    }

    private var ofreceLoAnterior: Bool {
        for menu in (NSApp.mainMenu?.items ?? []).compactMap(\.submenu) {
            let lugar = menu.indexOfItem(withTitle: "Mostrar lo que tenía antes de recuperar")
            guard lugar >= 0 else { continue }
            menu.update()
            return menu.item(at: lugar)?.isEnabled == true
        }
        noPaso("el menú tiene «Mostrar lo que tenía antes de recuperar»")
    }

    /// Un clic en un botón de una hoja de SwiftUI. Con la ventana adelante tiene que llegar.
    func apretar(
        _ marca: String, en hoja: NSWindow, siNo: () async -> Void, hasta listo: () -> Bool
    ) async {
        clic(en: marca, de: hoja)
        if await paso(en: .seconds(2), listo) { return }
        if hoja.isKeyWindow { noPaso("un clic en «\(marca)»") }
        print("Nota: el clic en «\(marca)» no llegó con la ventana atrás; se hizo sin él.")
        await siNo()
    }

    func apretarEnElCartel(_ nombre: String, _ hoja: NSWindow) {
        guard let boton = botones(de: hoja).first(where: { $0.nombre == nombre }) else {
            noPaso("el cartel tiene «\(nombre)»")
        }
        boton.apretar()
    }

    private func verAviso(_ nombre: String, _ listo: () -> Bool) async {
        await esperar("\(nombre): la app lo sabe", hasta: listo)
        let hoja = await pregunta("\(nombre): baja el aviso")
        await foto(nombre, de: hoja)
        guard let boton = botones(de: hoja).first(where: { $0.nombre == "Listo" }) else {
            noPaso("\(nombre): el aviso tiene «Listo»")
        }
        boton.apretar()
        await esperar("«Listo» cierra el aviso") {
            app.respaldo == nil && ventana.attachedSheet == nil
        }
    }

    private func abrir(_ cliente: String) async {
        await esperar("está la lista") { filas != nil && campoConFoco == 0 }
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        await escribir(cliente)
        await esperar("buscar deja uno") { filas?.count == 1 && app.lista?.buscar == cliente }
        guard let id = filas?.first?.id else { fallar("La lista está vacía.") }
        await tecla("\r", codigo: 36)
        await esperar("Enter lo abre") { app.editor?.visto?.id == id && campoConFoco == 0 }
    }

    private func mirarPrevia(
        _ nombre: String, items: [String], total: String?, unaHoja: Bool
    ) async {
        await tecla("y", codigo: 16, .command)
        let hoja = await pregunta("⌘Y abre la vista previa")
        guard let documento = app.previa else { fallar("No hay vista previa.") }
        await foto(nombre, de: hoja)
        comprobar(
            "el botón dice que también guarda PDF",
            buscarMarca("Imprimir o guardar PDF…", en: hoja) != nil)
        comprobar(
            "el menú también",
            NSApp.mainMenu?.items.contains {
                ($0.submenu?.indexOfItem(withTitle: "Imprimir o guardar PDF…") ?? -1) >= 0
            } == true)

        // El mismo, también como completo y descartado: ninguno puede salir sin su marca.
        var hojas: [String] = []
        for estado in EstadoDeBorrador.allCases.reversed() {
            var suyo = documento
            suyo.borrador.estado = estado
            let resto = estado == .borrador ? "" : "-\(estado.rawValue)"
            let archivo = carpeta.appending(path: "\(nombre)\(resto).pdf")
            comprobar("se hace el PDF", guardarPDF(suyo, en: archivo))
            guard let pdf = PDFDocument(url: archivo) else { noPaso("el PDF se puede leer") }
            hojas = (0..<pdf.pageCount).map { pdf.page(at: $0)?.string ?? "" }
            comprobar("las hojas son \(hojas.count)", unaHoja ? hojas.count == 1 : hojas.count > 1)
            comprobar("dice su estado", hojas.first?.contains("Estado: \(estado.nombre)") == true)
            for (lugar, texto) in hojas.enumerated() {
                comprobar(
                    "«\(estado.nombre)»: la hoja \(lugar + 1) dice que es un borrador y su número",
                    texto.contains(Documento.aviso) && texto.contains(Documento.marca)
                        && texto.contains("Hoja \(lugar + 1) de \(hojas.count)"))
            }
        }
        for item in items {
            let veces = hojas.reduce(0) { $0 + $1.components(separatedBy: item).count - 1 }
            comprobar("«\(item)» sale una vez, y sale \(veces)", veces == 1)
        }
        let motor = documento.borrador.totales
        let suyo = Numero.dinero(motor.total, moneda: motor.moneda)
        comprobar("el total es el del motor", hojas.last?.contains(suyo) == true)
        if let total { comprobar("el total es \(total), y es \(suyo)", suyo == total) }
        print("\(nombre).pdf: \(hojas.count) hojas.")

        await tecla("\u{1b}", codigo: 53, en: hoja)
        if !(await paso(en: .seconds(hoja.isKeyWindow ? 5 : 1), { app.previa == nil })) {
            if hoja.isKeyWindow { noPaso("Esc cierra la vista previa") }
            print("Nota: Esc no llegó con la ventana atrás; la vista previa se cerró sin él.")
            app.previa = nil
        }
        await esperar("vuelve al borrador, con el foco en un campo") {
            ventana.attachedSheet == nil && campoConFoco != nil
        }
    }

    /// El mismo camino de imprimir, pero a un archivo y sin panel.
    private func guardarPDF(_ documento: Documento, en archivo: URL) -> Bool {
        let operacion = operacionDeImprimir(documento)
        operacion.printInfo.jobDisposition = .save
        let datos = operacion.printInfo.dictionary()
        datos[NSPrintInfo.AttributeKey.jobSavingURL.rawValue] = archivo
        operacion.showsPrintPanel = false
        operacion.showsProgressPanel = false
        return operacion.run()
    }

    /// Lo que no tiene atajo se elige como con el mouse, si el menú lo ofrece.
    func elegirEnElMenu(_ titulo: String) async {
        for menu in (NSApp.mainMenu?.items ?? []).compactMap(\.submenu) {
            let lugar = menu.indexOfItem(withTitle: titulo)
            guard lugar >= 0 else { continue }
            menu.update()
            comprobar("el menú ofrece «\(titulo)»", menu.item(at: lugar)?.isEnabled == true)
            menu.performActionForItem(at: lugar)
            return
        }
        noPaso("el menú tiene «\(titulo)»")
    }

    private func filtrar(_ estado: EstadoDeBorrador) async {
        func selectores(_ vista: NSView) -> [NSPopUpButton] {
            if let selector = vista as? NSPopUpButton { return [selector] }
            return vista.subviews.flatMap { selectores($0) }
        }
        for selector in ventana.contentView.map({ selectores($0) }) ?? [] {
            guard let menu = selector.menu else { continue }
            menu.update()
            let lugar = menu.indexOfItem(withTitle: estado.nombre)
            guard lugar >= 0 else { continue }
            selector.selectItem(at: lugar)
            selector.sendAction(selector.action, to: selector.target)
            if await paso(en: .seconds(1), { app.lista?.estado == estado }) { return }
        }
        // No se da por probado: queda dicho en la salida.
        print("Nota: no se pudo usar el selector «Mostrar»; se filtró sin él.")
        app.lista?.mostrar(estado: estado)
    }

    private func faltan(_ quien: String, _ editor: EstadoEditor) -> Int {
        editor.faltantes.filter { $0.campo.hasPrefix("\(quien).") }.count
    }

    /// Desde el nombre, en una ficha nueva: Enter pasa por los que faltarán, aunque queden vacíos.
    private func pasarHastaLaComuna(_ hoja: NSWindow) async {
        for (lugar, cual) in [(2, "el giro"), (3, "la dirección"), (4, "la comuna")] {
            await tecla("\r", codigo: 36, en: hoja)
            await esperar("Enter pasa a \(cual), sin guardar") {
                campoConFoco(en: hoja) == lugar && app.ficha?.guardando == false
            }
        }
    }

    /// Abre la ficha con el botón del aviso y escribe giro, dirección y comuna, con Enter entre cada uno.
    /// `true` si la abrió el botón, y no el teclado.
    private func llenar(
        _ nombre: String, _ letra: String, _ codigo: UInt16, foto: String
    ) async -> Bool {
        clic(en: nombre)
        let conClic = await paso(en: .seconds(2)) { ventana.attachedSheet != nil }
        if !conClic {
            // Con la ventana adelante, el botón tiene que responder.
            if ventana.isKeyWindow { noPaso("un clic en «\(nombre)» abre la ficha") }
            print("Nota: el clic en «\(nombre)» no llegó con la ventana atrás; se abrió con ⌘\(letra).")
            await tecla(letra, codigo: codigo, .command)
        }
        let hoja = await pregunta("«\(nombre)» abre la ficha")
        guard let ficha = app.ficha else { fallar("No hay una ficha abierta.") }
        // El 0 es el RUT y el 1 el nombre, que ya están.
        await esperar("el foco parte en el giro") { campoConFoco(en: hoja) == 2 }
        await escribir("Comercio", en: hoja)
        await tecla("\r", codigo: 36, en: hoja)
        await esperar("Enter pasa a la dirección") { campoConFoco(en: hoja) == 3 }
        await escribir("Calle Inventada 123", en: hoja)
        await tecla("\r", codigo: 36, en: hoja)
        await esperar("Enter pasa a la comuna") { campoConFoco(en: hoja) == 4 }
        await escribir("Maipú", en: hoja)
        await esperar("se leen los tres") {
            ficha.texto(.actividad) == "Comercio" && ficha.texto(.direccion) == "Calle Inventada 123"
                && ficha.texto(.localidad) == "Maipú"
        }
        await self.foto(foto, de: hoja)
        await apretar("Guardar", "⏎", en: hoja, "Enter guarda y vuelve al borrador") {
            app.ficha == nil && ventana.attachedSheet == nil
        }
        await esperar("al cerrar la ficha, el foco queda en un campo") { campoConFoco != nil }
        return conClic
    }

    /// Dónde está un botón de SwiftUI. `botones(de:)` no los ve sin un lector de pantalla.
    func buscarMarca(_ nombre: String, en ventana: NSWindow) -> NSView? {
        func buscar(_ vista: NSView) -> NSView? {
            if vista.identifier?.rawValue == nombre { return vista }
            for hija in vista.subviews {
                if let hallada = buscar(hija) { return hallada }
            }
            return nil
        }
        return ventana.contentView.flatMap { buscar($0) }
    }

    /// Un clic de verdad en el centro del botón, mandado a la propia ventana.
    private func clic(en nombre: String, de otra: NSWindow? = nil) {
        let ventana = otra ?? self.ventana
        guard let marca = buscarMarca(nombre, en: ventana) else {
            noPaso("se ve el botón «\(nombre)»")
        }
        let centro = marca.convert(NSPoint(x: marca.bounds.midX, y: marca.bounds.midY), to: nil)
        func evento(_ tipo: NSEvent.EventType) -> NSEvent {
            guard
                let evento = NSEvent.mouseEvent(
                    with: tipo, location: centro, modifierFlags: [],
                    timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: ventana.windowNumber, context: nil, eventNumber: 0, clickCount: 1,
                    pressure: tipo == .leftMouseDown ? 1 : 0)
            else { fallar("No se pudo armar el clic.") }
            return evento
        }
        // Soltar queda en la cola antes de apretar: un botón de AppKit espera ahí mismo a que llegue.
        NSApp.postEvent(evento(.leftMouseUp), atStart: false)
        ventana.sendEvent(evento(.leftMouseDown))
    }

    private func agrandarYVolver() async {
        let normal = await altoQuieto(ventana)
        let campo = camposDeTexto.first?.frame.height ?? 0
        // Hasta el tope: con un solo paso el campo podría medir lo mismo sin estar malo.
        for paso in 1..<Letra.escalas.count {
            await tecla("+", codigo: 24, .command)
            await esperar("⌘+ agranda la letra") { letra.paso == paso }
        }
        let grande = await altoQuieto(ventana)
        let campoGrande = camposDeTexto.first?.frame.height ?? 0
        comprobar(
            "la ventana y el campo crecen: \(normal) y \(campo), \(grande) y \(campoGrande)",
            grande > normal && campoGrande > campo)
        await foto("r5-letra-grande")
        await tecla("0", codigo: 29, .command)
        await esperar("⌘0 vuelve a la letra normal") { letra.paso == 0 }
        let otraVez = await altoQuieto(ventana)
        comprobar("la ventana vuelve a su alto: \(otraVez) y era \(normal)", abs(otraVez - normal) <= 1)
    }

    /// La app termina sola, con salida 0. Si no, falla.
    private func cerrarSinPregunta() async {
        fflush(nil)
        await tecla("w", codigo: 13, .command)
        await esperar("⌘W cierra sin preguntar") { false }
    }

    // MARK: lo que se mira

    private func hay(_ descripcion: String, _ precio: String) -> Bool {
        estado.aviso == .guardado && estado.descripcion == descripcion && estado.precio == precio
    }

    /// Lo que muestra la lista, si ya terminó de buscar.
    var filas: [BorradorResumido]? {
        guard case .lista = app.pantalla, let lista = app.lista, !lista.cargando else { return nil }
        return lista.datos
    }

    private func estaMarcada(_ lugar: Int) -> Bool {
        guard let marcado = app.lista?.marcado, let filas, filas.count > lugar else { return false }
        return marcado == filas[lugar].id
    }

    /// 0 es «Qué vendiste» y 1 es el precio.
    var camposDeTexto: [NSTextField] {
        ventana.contentView.map { Ventana.camposDeTexto(en: $0) } ?? []
    }

    private var campoConFoco: Int? { campoConFoco(en: ventana) }

    func campoConFoco(en ventana: NSWindow) -> Int? {
        guard let vista = ventana.contentView, let campo = campoEnfocado(de: ventana)
        else { return nil }
        return Ventana.camposDeTexto(en: vista).firstIndex { $0 === campo }
    }

    /// La hoja que baja: una pregunta o una ficha. Baja con movimiento; se espera a que llegue.
    func pregunta(_ que: String) async -> NSWindow {
        await esperar(que) { ventana.attachedSheet != nil }
        guard let hoja = ventana.attachedSheet else { noPaso(que) }
        _ = await altoQuieto(hoja)
        // Las hojas de la app llevan su propia banda. Los carteles son de macOS: dónde caen, se anota.
        if buscarMarca(Banda.marca, en: hoja) == nil, let banda = buscarMarca(Banda.marca, en: ventana) {
            let suya = ventana.convertToScreen(banda.convert(banda.bounds, to: nil))
            if hoja.frame.intersects(suya) { print("Nota: «\(que)» cae sobre la banda de borrador.") }
        }
        return hoja
    }

    func esperar(_ que: String, hasta listo: () -> Bool) async {
        if await !paso(en: .seconds(5), listo) { noPaso(que) }
    }

    func paso(en plazo: Duration, _ listo: () -> Bool) async -> Bool {
        let fin = ContinuousClock.now + plazo
        while ContinuousClock.now < fin {
            if listo() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return listo()
    }

    /// Aprieta un botón de una hoja con su tecla. Con la ventana adelante solo vale la tecla. Atrás,
    /// macOS puede no dársela al botón: si no llegó, se aprieta directo y se dice.
    func apretar(
        _ nombre: String, _ atajo: String, en hoja: NSWindow, _ que: String, hasta listo: () -> Bool
    ) async {
        let boton = botones(de: hoja).first { $0.nombre == nombre }
        // Esto es de la app, no de la ventana atrás: se exige siempre. SwiftUI no lo muestra.
        if app.ficha == nil {
            let tiene = boton.map { "tiene «\($0.atajo)»" } ?? "no está"
            comprobar("«\(nombre)» es el botón de \(atajo): \(tiene)", boton?.atajo == atajo)
        }
        let adelante = hoja.isKeyWindow
        if atajo == "⏎" {
            await tecla("\r", codigo: 36, en: hoja)
        } else if atajo == "⎋" {
            await tecla("\u{1b}", codigo: 53, en: hoja)
        } else {
            await tecla("d", codigo: 2, .command, en: hoja)
        }
        if adelante {
            await esperar(que, hasta: listo)
            return
        }
        if await paso(en: .seconds(1), listo) {
            print("«\(nombre)»: \(atajo) llegó con la ventana atrás.")
            return
        }
        guard let boton else {
            noPaso("\(que): \(atajo) no llegó con la ventana atrás, y no se encontró «\(nombre)»")
        }
        print("Nota: «\(nombre)», botón apretado directo, no con \(atajo == "⏎" ? "Enter" : atajo).")
        fflush(nil)
        boton.apretar()
        await esperar(que, hasta: listo)
    }

    func botones(de hoja: NSWindow) -> [Boton] {
        let (deAppKit, delLector) = botonesPorVia(de: hoja)
        return deAppKit + delLector
    }

    /// Un mismo botón puede salir por las dos vías. Para contar se mira cada una por separado.
    func botonesPorVia(de hoja: NSWindow) -> (deAppKit: [Boton], delLector: [Boton]) {
        let deEnter = hoja.defaultButtonCell
        func deAppKit(_ vista: NSView) -> [Boton] {
            if let boton = vista as? NSButton, !boton.isHidden, !boton.title.isEmpty {
                var tecla = ["\r": "⏎", "\u{1b}": "⎋"][boton.keyEquivalent] ?? boton.keyEquivalent
                // macOS puede guardar el de Enter en la ventana y no en el botón.
                if tecla.isEmpty, let deEnter, deEnter === boton.cell { tecla = "⏎" }
                let comando = boton.keyEquivalentModifierMask.contains(.command) && tecla.count == 1
                return [
                    Boton(
                        nombre: boton.title,
                        atajo: (comando && !["⏎", "⎋"].contains(tecla) ? "⌘" : "") + tecla,
                        apretar: { boton.performClick(nil) })
                ]
            }
            return vista.subviews.flatMap { deAppKit($0) }
        }
        // SwiftUI puede dibujar los suyos sin NSButton: se buscan como los ve el lector de pantalla.
        func deAccesibilidad(_ cosa: Any, _ hondo: Int) -> [Boton] {
            guard hondo < 40, let cosa = cosa as? any NSAccessibilityProtocol else { return [] }
            if cosa.accessibilityRole() == .button {
                let nombre = [cosa.accessibilityLabel(), cosa.accessibilityTitle()]
                    .compactMap { $0 }.first { !$0.isEmpty }
                return [
                    Boton(
                        nombre: nombre ?? "sin nombre", atajo: "",
                        apretar: { _ = cosa.accessibilityPerformPress() })
                ]
            }
            return (cosa.accessibilityChildren() ?? []).flatMap { deAccesibilidad($0, hondo + 1) }
        }
        guard let vista = hoja.contentView else { return ([], []) }
        return (deAppKit(vista), deAccesibilidad(vista, 0))
    }

    func comprobar(_ que: String, _ bien: Bool) {
        if !bien { noPaso(que) }
    }

    func noPaso(_ que: String) -> Never {
        // Primero lo escrito: si la foto fallara, no se lo lleva.
        var hoja = "no"
        if let abierta = ventana.attachedSheet {
            let nombres = botones(de: abierta).map { "«\($0.nombre)» \($0.atajo)" }
            hoja = "sí, con \(nombres.isEmpty ? "ningún botón" : nombres.joined(separator: ", "))"
                + (abierta.isKeyWindow ? ", adelante" : ", atrás")
            let campo = campoConFoco(en: abierta).map(String.init) ?? "ninguno"
            let campos = abierta.contentView.map { Ventana.camposDeTexto(en: $0).count } ?? 0
            let quien = abierta.firstResponder.map { String(describing: type(of: $0)) } ?? "nadie"
            hoja += ". Su foco: campo \(campo) de \(campos), \(quien)"
        }
        FileHandle.standardError.write(Data("getfactura: falló \(parte.rawValue): \(que)\n".utf8))
        if let vista = ventana.contentView { guardarFoto(vista, "FALLA\(parte.rawValue)", carpeta) }
        if let vista = ventana.attachedSheet?.contentView {
            guardarFoto(vista, "FALLA\(parte.rawValue)-hoja", carpeta)
        }
        fallar(
            """
            No pasó: \(que).
              aviso: \(estado.aviso)
              escrito: «\(estado.descripcion)», «\(estado.precio)», total \(estado.totales?.total ?? "—")
              foco en la ventana de abajo: campo \(campoConFoco.map(String.init) ?? "ninguno") de \(camposDeTexto.count), \
            \(ventana.firstResponder.map { String(describing: type(of: $0)) } ?? "nadie")
              borrador de la empresa: \(app.editor.map { "\($0.aviso), \($0.errores.count) errores" } ?? "no"), \
            lista: \(filas?.count ?? -1)
              ficha: \(app.ficha?.falla ?? "sin falla"), \(app.ficha?.errores.values.joined(separator: " ") ?? "")
              ventana en primer plano: \(ventana.isKeyWindow), app activa: \(NSApp.isActive), \
            hoja abierta: \(hoja)
              prueba: \(prueba?.resumen ?? "no")
            """)
    }

    func foto(_ nombre: String, de otra: NSWindow? = nil) async {
        _ = await altoQuieto(otra ?? ventana)
        guard let vista = (otra ?? ventana).contentView else { fallar("La ventana está vacía.") }
        guardarFoto(vista, nombre, carpeta)
    }

    // MARK: teclas

    func escribir(_ texto: String, en otra: NSWindow? = nil) async {
        for letra in texto { await tecla(String(letra), codigo: 0, en: otra) }
    }

    /// Con el foco ya en el precio.
    private func cambiarPrecio(_ nuevo: String) async {
        // El campo recién enfocado termina de acomodar su selección antes de tocarla.
        _ = await altoQuieto(ventana)
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        let largo = (estado.precio as NSString).length
        await esperar("se selecciona el precio") {
            (ventana.firstResponder as? NSText)?.selectedRange.length == largo
        }
        await escribir(nuevo)
    }

    func tecla(
        _ texto: String, codigo: UInt16, _ con: NSEvent.ModifierFlags = [], en otra: NSWindow? = nil,
        repetida: Bool = false
    ) async {
        let destino = otra ?? ventana
        for tipo in [NSEvent.EventType.keyDown, .keyUp] {
            // Si la tecla cerró la ventana o la pregunta, ya no hay a quién soltársela.
            if tipo == .keyUp, !destino.isVisible { break }
            guard
                let evento = NSEvent.keyEvent(
                    with: tipo, location: .zero, modifierFlags: con,
                    timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: destino.windowNumber, context: nil, characters: texto,
                    charactersIgnoringModifiers: texto, isARepeat: repetida && tipo == .keyDown, keyCode: codigo)
            else { fallar("No se pudo armar la tecla \(texto).") }
            if destino.isKeyWindow {
                // El mismo camino de una tecla de verdad: la cola de la app, el menú y la ventana.
                NSApp.postEvent(evento, atStart: false)
            } else if tipo == .keyDown, con.contains(.command), otra == nil {
                _ = NSApp.mainMenu?.performKeyEquivalent(with: evento)
            } else if tipo == .keyUp || !destino.performKeyEquivalent(with: evento) {
                destino.sendEvent(evento)
            }
        }
        try? await Task.sleep(for: .milliseconds(20))
    }
}
