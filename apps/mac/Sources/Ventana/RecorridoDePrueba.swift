import AppKit
import Comun
import PDFKit

/// «Probar documentos» de punta a punta, solo con teclas: se prepara sola, los seis tipos de documento,
/// la lista y salir de una pausa. Todo es inventado, en una base temporal y con la llave en memoria.
extension Recorrido {
    var nombreDeFoto: String {
        switch parte {
        case .documentosGrande: "p-grande"
        case .documentosOscuro: "p-oscuro"
        default: "p-normal"
        }
    }

    private var suya: EstadoPrueba {
        guard let prueba else { noPaso("es la ventana de prueba") }
        return prueba
    }

    private func enter(_ hoja: NSWindow? = nil) async { await tecla("\r", codigo: 36, en: hoja) }

    /// Enter que se dejó apretado. Con la ventana atrás la tecla no pasa por la cola de la app, y ahí no se
    /// puede saber si es repetida: se dice y no se mira.
    private func enterApretadoNoDecide(_ hoja: NSWindow, sigue: () -> Bool) async {
        guard hoja.isKeyWindow else {
            // `armar.sh` lo repite al final: esa parte no cuenta como probada.
            let que = "\(parte.rawValue): Enter apretado en «\(suya.resumen)», la hoja estaba atrás\n"
            print("NO SE MIRÓ \(que)", terminator: "")
            let lista = carpeta.appending(path: "sin-mirar.txt")
            let antes = (try? String(contentsOf: lista, encoding: .utf8)) ?? ""
            do { try (antes + que).write(to: lista, atomically: true, encoding: .utf8) } catch {
                noPaso("se anota lo que no se miró: \(error)")
            }
            return
        }
        for _ in 0..<3 { await tecla("\r", codigo: 36, en: hoja, repetida: true) }
        try? await Task.sleep(for: .milliseconds(200))
        comprobar("Enter apretado no decide", sigue())
    }

    /// La hoja que está abajo, ya quieta y con su franja.
    private func verHoja(_ que: String, _ foto: String, hasta listo: () -> Bool) async -> NSWindow {
        await esperar(que, hasta: listo)
        let hoja = await pregunta(que)
        await self.foto("\(nombreDeFoto)-\(foto)", de: hoja)
        seVe(PieDeEmision.titulo, en: hoja)
        return hoja
    }

    func documentos() async {
        let prueba = suya
        await esperar("se prepara sola y deja abierto el ejemplo") {
            prueba.paso == .listo && app.editor?.aviso == .guardado
        }
        comprobar("el título dice PRUEBA", ventana.title.contains("PRUEBA"))
        await foto("\(nombreDeFoto)-1-borrador")

        await tecla("r", codigo: 15, .command)
        let hacer = await verHoja("⌘R pregunta qué hacer", "3-hacer") {
            if case .hacer(let estado) = prueba.hoja { estado.elegida == nil } else { false }
        }
        await tecla("1", codigo: 18, .command, en: hacer)
        await esperar("⌘1 elige y se ve el total") {
            if case .hacer(let estado) = prueba.hoja { estado.sePuede } else { false }
        }
        await foto("\(nombreDeFoto)-3-vista-final", de: hacer)
        seVeLoQueDecide(hacer)
        await enterApretadoNoDecide(hacer) {
            if case .hacer(let estado) = prueba.hoja { estado.emision.paso == .lista } else { false }
        }
        // Dos Enter seguidos: sale una sola.
        await enter(hacer)
        await enter(hacer)
        let ficha = await verHoja("se abre la factura con su PDF", "4-factura-con-pdf") {
            prueba.documento?.pdf != nil
        }
        await seVeElPdf(ficha)
        let factura = prueba.hecho
        comprobar("es la factura N° 1", factura?.titulo == "Factura N° 1")
        await hojaDelPdf("4-factura")
        print("Toques hasta ver el PDF: hacer documento, elegir y hacer. Tres.")
        await tecla("\u{1b}", codigo: 53, en: ficha)
        await esperar("Esc vuelve al borrador") { prueba.hoja == nil && ventana.attachedSheet == nil }

        await tecla("o", codigo: 31, .command)
        let lista = await verHoja("⌘O abre la lista, con una sola", "5-lista") {
            if case .lista(let lista) = prueba.hoja { lista.datos.count == 1 } else { false }
        }
        await tecla("\u{F701}", codigo: 125, en: lista)
        await esperar("la flecha marca la primera") {
            if case .lista(let lista) = prueba.hoja { lista.marcado != nil } else { false }
        }
        await enter(lista)
        await esperar("Enter la abre") { prueba.documento?.pdf != nil }

        await tecla("u", codigo: 32, .command)
        let nota = await verHoja("⌘U pregunta qué corregir", "6-nota") {
            if case .nota = prueba.hoja { true } else { false }
        }
        await tecla("1", codigo: 18, .command, en: nota)
        await anular(nota, sale: .notaDeCredito, "7-nota-de-credito")
        // De una nota solo se puede anular: no hay nada que elegir.
        await tecla("u", codigo: 32, .command)
        let deLaNota = await verHoja("⌘U también corrige la nota", "7-anular-la-nota") {
            if case .nota(let estado) = prueba.hoja { estado.opciones == [.anular] } else { false }
        }
        await anular(deLaNota, sale: .notaDeDebito, "7-nota-de-debito")
        await tecla("\u{1b}", codigo: 53, en: await pregunta("está la nota de débito"))
        let otraVez = await verHoja("Esc vuelve a la lista, con las tres", "7-lista-anulada") {
            if case .lista(let lista) = prueba.hoja {
                lista.datos.count == 3 && lista.datos.last?.anulacion != nil
            } else { false }
        }
        if case .lista(let lista) = prueba.hoja {
            // De la última a la primera: la de débito, la de crédito y la factura.
            let dicen = lista.datos.map { $0.anulacion ?? "" }
            comprobar(
                "la lista dice qué pasó con cada nota: \(dicen)",
                dicen == [
                    "", "Anulada por la Nota de débito N° 1.",
                    "Anulada por la Nota de crédito N° 1, que después se anuló.",
                ])
        }
        await tecla("\u{1b}", codigo: 53, en: otraVez)
        await esperar("Esc cierra la lista") { ventana.attachedSheet == nil }

        // Tres de 14.993: con IVA en cada precio, el total sube un peso y se dice.
        await poner("14.993", en: 1)
        await poner("3", en: 2)
        await otro("3", 20, sale: .boleta, "7-boleta") { $0.cambio?.contains("$53.526") == true }
        await tecla("j", codigo: 38, .command)
        await esperar("⌘J marca el ítem sin IVA") { app.editor?.lineas.first?.exento == true }
        await foto("\(nombreDeFoto)-7-exento")
        await otro("1", 18, sale: .facturaExenta, "7-factura-exenta") { $0.cambio == nil }
        await otro("3", 20, sale: .boletaExenta, "7-boleta-exenta") { $0.cambio == nil }

        guard let empresa = app.empresa,
            let hechos = try? await prueba.puente.documentos(empresa: empresa.id, pagina: 1).datos
        else { noPaso("se leen los documentos hechos") }
        comprobar("están los seis tipos, uno de cada uno", hechos.count == 6)
        comprobar("no falta ninguno", Set(hechos.map(\.tipo)) == Set(TipoDeDocumento.allCases))
        await dosMontos()
    }

    /// Una factura con afecto y exento se deja en cero con una nota de dos montos: la hoja más alta.
    private func dosMontos() async {
        let prueba = suya
        // Al ítem que ya está sin IVA, tres de 14.993, se le suma uno de 100 con IVA. Agregarlo con el
        // teclado se prueba en otra parte.
        guard let editor = app.editor, let nueva = editor.agregarLinea() else { noPaso("se agrega un ítem") }
        editor.escribir(.init(linea: nueva, campo: .descripcion), "Con IVA")
        editor.escribir(.init(linea: nueva, campo: .cantidad), "1")
        editor.escribir(.init(linea: nueva, campo: .precio), "100")
        await otro("1", 18, sale: .factura, "7-factura-de-los-dos") { $0.total == "45098" }

        await tecla("o", codigo: 31, .command)
        await esperar("⌘O abre la lista, con la nueva arriba") {
            if case .lista(let lista) = prueba.hoja { lista.datos.first?.total == "45098" } else { false }
        }
        let lista = await pregunta("está la lista")
        await tecla("\u{F701}", codigo: 125, en: lista)
        await esperar("la flecha marca la primera") {
            if case .lista(let lista) = prueba.hoja { lista.marcado == lista.datos.first?.id } else { false }
        }
        await enter(lista)
        await esperar("Enter la abre") { prueba.documento?.pdf != nil }

        await tecla("u", codigo: 32, .command)
        await esperar("⌘U pregunta qué corregir") {
            if case .nota(let estado) = prueba.hoja { estado.hayDeLosDos } else { false }
        }
        let nota = await pregunta("está la nota")
        guard case .nota(let estado) = prueba.hoja else { noPaso("es la nota") }
        await tecla("3", codigo: 20, .command, en: nota)
        await esperar("⌘3 rebaja y el foco pasa a «Con IVA»") {
            estado.eleccion == .rebajar && campoConFoco(en: nota) == 0
        }
        await escribir("200", en: nota)
        await enter(nota)
        await esperar("Enter pasa a «Exento»") { campoConFoco(en: nota) == 1 }
        await escribir("44979", en: nota)
        await foto("\(nombreDeFoto)-6-dos-montos", de: nota)
        await enter(nota)
        await esperar("Enter pasa a la razón") { campoConFoco(en: nota) == 2 }
        await escribir("Se devolvio", en: nota)
        // Cien pesos de más: el motor no la hace y dice cuánto cabe. Es el pie más alto.
        await esperar("se puede pedir") { estado.total == "45217" && estado.sePuede }
        await enter(nota)
        await esperar("el motor no la hace") {
            if case .noSeHizo = estado.emision.paso { true } else { false }
        }
        await foto("\(nombreDeFoto)-6-rechazada", de: nota)
        seVeLoQueDecide(nota)
        seVe(PieDeEmision.noSeHizo, en: nota)

        guard let vista = nota.contentView, let primero = Ventana.camposDeTexto(en: vista).first else {
            noPaso("está el campo «Con IVA»")
        }
        nota.makeFirstResponder(primero)
        await esperar("el foco vuelve a «Con IVA»") { campoConFoco(en: nota) == 0 }
        (nota.firstResponder as? NSText)?.selectAll(nil)
        await escribir("100", en: nota)
        await esperar("rebaja todo") {
            estado.monto == "100" && estado.total == "45098" && estado.sePuede
        }
        await enter(nota)
        await esperar("Enter pasa de nuevo a «Exento»") { campoConFoco(en: nota) == 1 }
        await enter(nota)
        await esperar("y a la razón") { campoConFoco(en: nota) == 2 }
        await foto("\(nombreDeFoto)-6-dos-montos-final", de: nota)
        seVeLoQueDecide(nota)
        await enterApretadoNoDecide(nota) { estado.emision.paso == .lista }
        await enter(nota)
        let ficha = await verHoja("se abre la nota por los dos montos", "7-nota-de-los-dos") {
            prueba.documento?.documento.tipo == .notaDeCredito && prueba.documento?.pdf != nil
        }
        comprobar("rebaja lo mismo que se cobró", prueba.documento?.documento.total == "45098")
        await tecla("\u{1b}", codigo: 53, en: ficha)
        await esperar("Esc vuelve a la lista") {
            if case .lista = prueba.hoja { true } else { false }
        }
        await tecla("\u{1b}", codigo: 53, en: await pregunta("está la lista"))
        await esperar("Esc cierra la lista") { prueba.hoja == nil && ventana.attachedSheet == nil }
    }

    /// Desde la hoja de la nota, con «Anularlo» elegido o recién apretado.
    private func anular(_ nota: NSWindow, sale tipo: TipoDeDocumento, _ foto: String) async {
        let prueba = suya
        await esperar("está elegido anular y el foco pasa a la razón") {
            if case .nota(let estado) = prueba.hoja, estado.eleccion == .anular {
                campoConFoco(en: nota) == 0
            } else { false }
        }
        await escribir("Se devolvio", en: nota)
        await esperar("se puede hacer") {
            if case .nota(let estado) = prueba.hoja { estado.sePuede } else { false }
        }
        await self.foto("\(nombreDeFoto)-6-anular-con-\(tipo.rawValue)", de: nota)
        seVeLoQueDecide(nota)
        await enterApretadoNoDecide(nota) {
            if case .nota(let estado) = prueba.hoja { estado.emision.paso == .lista } else { false }
        }
        await enter(nota)
        let ficha = await verHoja("se abre la \(tipo.nombre)", foto) {
            prueba.documento?.documento.tipo == tipo && prueba.documento?.pdf != nil
        }
        await seVeElPdf(ficha)
        await hojaDelPdf(foto)
    }

    /// Otro documento del borrador abierto: ⌘R, la opción y Enter. Al final cierra la ficha.
    private func otro(
        _ opcion: String, _ codigo: UInt16, sale tipo: TipoDeDocumento, _ foto: String,
        antes: (EstadoHacer) -> Bool
    ) async {
        let prueba = suya
        await tecla("r", codigo: 15, .command)
        await esperar("⌘R guarda y pregunta qué hacer") {
            if case .hacer = prueba.hoja { true } else { false }
        }
        let hacer = await pregunta("baja la hoja")
        await tecla(opcion, codigo: codigo, .command, en: hacer)
        await esperar("se elige \(tipo.nombre), con su total") {
            if case .hacer(let estado) = prueba.hoja {
                estado.eleccion?.tipo == tipo && estado.sePuede && antes(estado)
            } else { false }
        }
        await self.foto("\(nombreDeFoto)-\(foto)-antes", de: hacer)
        seVeLoQueDecide(hacer)
        // Todos salen del mismo borrador: siempre hay otro de antes.
        seVe(PieDeEmision.yaSalio, en: hacer)
        seVe(PieDeEmision.cliente, en: hacer)
        if case .hacer(let estado) = prueba.hoja, estado.cambio != nil { seVe(PieDeEmision.cambio, en: hacer) }
        await enter(hacer)
        let ficha = await verHoja("se abre la \(tipo.nombre)", foto) {
            prueba.documento?.documento.tipo == tipo && prueba.documento?.pdf != nil
        }
        await seVeElPdf(ficha)
        await hojaDelPdf(foto)
        await tecla("\u{1b}", codigo: 53, en: ficha)
        await esperar("Esc vuelve al borrador") { ventana.attachedSheet == nil }
    }

    /// Reemplaza lo que hay en un campo del borrador: 0 es «Qué vendiste», 1 el precio y 2 la cantidad.
    private func poner(_ texto: String, en lugar: Int) async {
        comprobar("está el campo \(lugar)", camposDeTexto.count > lugar)
        ventana.makeFirstResponder(camposDeTexto[lugar])
        await esperar("el foco está en el campo \(lugar)") { campoConFoco(en: ventana) == lugar }
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        await escribir(texto)
        await esperar("se lee «\(texto)»") {
            let linea = app.editor?.lineas.first
            return (lugar == 1 ? linea?.precio : linea?.cantidad) == texto
        }
    }

    /// La persona ve la primera hoja escrita: ni en blanco, ni sin dibujar. Se mira la ventana, no el PDF.
    private func seVeElPdf(_ ficha: NSWindow) async {
        func buscar(_ vista: NSView) -> HojasDelPdf? {
            (vista as? HojasDelPdf) ?? vista.subviews.lazy.compactMap { buscar($0) }.first
        }
        guard let todo = ficha.contentView, let hojas = buscar(todo), let primera = hojas.marcos.first else {
            noPaso("está el PDF en la ficha")
        }
        let visible = primera.intersection(hojas.visibleRect)
        comprobar("se ve al menos un cuarto de la primera hoja", visible.height > primera.height / 4)
        let oscuros = tinta(en: todo, hojas.convert(visible, to: todo))
        comprobar("el PDF se ve escrito en la ventana: \(oscuros) de cada mil puntos oscuros", pareceEscrita(oscuros))
        comprobar(
            "se puede oír lo que dice el PDF",
            (hojas.accessibilityValue() as? String)?.sinOrillas.isEmpty == false)
    }

    /// La primera hoja entera, dibujada por PDFKit: en la ventana se ve solo hasta donde cabe.
    private func hojaDelPdf(_ nombre: String) async {
        guard let datos = suya.documento?.pdf?.contenido,
            let hoja = PDFDocument(data: datos)?.page(at: 0)
        else { noPaso("el PDF de \(nombre) se abre y tiene una hoja") }
        let papel = hoja.bounds(for: .mediaBox).size
        let imagen = hoja.thumbnail(of: NSSize(width: papel.width * 2, height: papel.height * 2), for: .mediaBox)
        guard let tiff = imagen.tiffRepresentation,
            let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
        else { noPaso("se dibuja la hoja de \(nombre)") }
        do {
            try png.write(to: carpeta.appending(path: "\(nombreDeFoto)-\(nombre)-hoja.png"))
        } catch { noPaso("se guarda la hoja de \(nombre): \(error)") }
    }

    /// Está entero a la vista y dibujado, no solo en el estado. En oscuro la tinta no sirve: ahí se mira
    /// solo el lugar.
    private func seVe(_ marca: String, en hoja: NSWindow) {
        guard let todo = hoja.contentView, let punto = buscarMarca(marca, en: hoja) else {
            noPaso("está «\(marca)»")
        }
        let (visible, entero) = (punto.visibleRect, punto.bounds)
        comprobar(
            "«\(marca)» se ve entero: \(visible) de \(entero)",
            entero.height > 5 && visible.height > entero.height - 2 && visible.width > entero.width - 2)
        if let pantalla = hoja.screen?.frame {
            let lugar = hoja.convertToScreen(punto.convert(entero, to: nil))
            comprobar("«\(marca)» cabe en la pantalla: \(lugar) en \(pantalla)", pantalla.contains(lugar))
        }
        guard parte != .documentosOscuro, ![VistaPausa.seguir, PieDeEmision.hacer, PieDeEmision.cancelar].contains(marca) else {
            return
        }
        let oscuros = tinta(en: todo, punto.convert(entero, to: todo))
        comprobar("«\(marca)» está escrito: \(oscuros) de cada mil puntos oscuros", oscuros > 10)
    }

    private func seVeLoQueDecide(_ hoja: NSWindow) {
        seVe(PieDeEmision.titulo, en: hoja)
        seVe(PieDeEmision.total, en: hoja)
        seVe(PieDeEmision.cancelar, en: hoja)
        seVe(PieDeEmision.hacer, en: hoja)
    }

    /// Se abrió sin su testigo, como una copia vieja.
    func pausa() async {
        let prueba = suya
        let hoja = await verHoja("al abrir se explica la pausa", "8-pausa") {
            if case .pausa = prueba.hoja { true } else { false }
        }
        guard case .pausa(let estado) = prueba.hoja else { noPaso("es la pausa") }
        await esperar("el foco parte en el primer folio") { campoConFoco(en: hoja) == 0 }
        // Tres más de los que se conocen: se tienen que saltar.
        let dichos = estado.campos.map { String($0.conocido.folio + 3) }
        for (lugar, folio) in dichos.enumerated() {
            await esperar("el foco está en el folio \(lugar + 1)") { campoConFoco(en: hoja) == lugar }
            await escribir(folio, en: hoja)
            await enter(hoja)
        }
        await dosEnterNoConfirman(estado, hoja)

        await tecla("\u{1b}", codigo: 53, en: hoja)
        await esperar("«Volver» deja lo escrito y el cursor en el primer folio") {
            estado.paso == .preguntando && estado.campos.map(\.texto) == dichos && campoConFoco(en: hoja) == 0
        }
        for lugar in dichos.indices {
            await esperar("de vuelta, el foco está en el folio \(lugar + 1)") { campoConFoco(en: hoja) == lugar }
            await enter(hoja)
        }
        await dosEnterNoConfirman(estado, hoja)
        await foto("\(nombreDeFoto)-8-que-se-salta", de: hoja)
        seVe(PieDeEmision.titulo, en: hoja)
        for lugar in estado.campos.indices { seVe(VistaPausa.marca(lugar), en: hoja) }
        seVe(VistaPausa.resumen, en: hoja)
        seVe(VistaPausa.seguir, en: hoja)
        comprobar("dice cuántos: \(estado.resumen ?? "")", estado.resumen == "Se saltan \(estado.campos.count * 3) folios.")
        comprobar("ya no están los campos", campoConFoco(en: hoja) == nil)
        await enterApretadoNoDecide(hoja) {
            if case .porConfirmar = estado.paso { prueba.pausa != nil } else { false }
        }
        comprobar("todavía no reanuda", prueba.pausa != nil)
        // Con el teclado se llega igual: Tab hasta el botón, y espacio.
        for _ in 0..<6 where buscarMarca(VistaPausa.conFoco, en: hoja) == nil {
            await tecla("\t", codigo: 48, en: hoja)
            _ = await paso(en: .milliseconds(300)) { buscarMarca(VistaPausa.conFoco, en: hoja) != nil }
        }
        comprobar("Tab llega a confirmar", buscarMarca(VistaPausa.conFoco, en: hoja) != nil)
        await tecla(" ", codigo: 49, en: hoja)
        await esperar("espacio confirma y termina la pausa") {
            prueba.pausa == nil && ventana.attachedSheet == nil
        }
        await anotacionDanada()
    }

    /// Recién mandado el Enter del último folio: otro sin esperar, otro apenas se ve la lista, y otro cuando
    /// ya se puede confirmar. Ninguno confirma.
    private func dosEnterNoConfirman(_ estado: EstadoPausa, _ hoja: NSWindow) async {
        await enter(hoja)
        await esperar("Enter muestra qué se salta") {
            if case .porConfirmar(let saltos) = estado.paso { saltos.count == estado.campos.count } else { false }
        }
        comprobar("el botón parte apagado", !estado.sePuede)
        await enter(hoja)
        await esperar("al rato se puede confirmar") { estado.sePuede }
        await enter(hoja)
        try? await Task.sleep(for: .milliseconds(300))
        comprobar("ningún Enter confirma: \(estado.paso)", estado.paso == .porConfirmar(estado.viendo ?? []))
        comprobar("sigue en pausa", suya.pausa != nil)
    }

    /// Lo anotado no se lee, y al apartarlo falla: el aviso se tiene que ver. Después sí se aparta.
    private func anotacionDanada() async {
        let prueba = suya
        let archivo = prueba.anotado.archivo
        func danar() {
            comprobar(
                "se deja una anotación dañada",
                FileManager.default.createFile(atPath: archivo, contents: Data("dañada".utf8)))
        }
        danar()
        await prueba.trasReanudar()
        let hoja = await verHoja("se avisa de la anotación dañada", "8-revisar") {
            if case .revisar(let estado) = prueba.hoja { estado.emision == nil } else { false }
        }
        guard case .revisar(let estado) = prueba.hoja else { noPaso("es la de revisar") }
        // Sin el archivo no hay qué mover: falla.
        do { try FileManager.default.removeItem(atPath: archivo) } catch { noPaso("se quita: \(error)") }
        await apretar(VistaRevisar.yaLoMire, en: hoja, siNo: { estado.yaLoMire() }) { estado.falla != nil }
        await foto("\(nombreDeFoto)-8-no-se-aparto", de: hoja)
        seVe(VistaRevisar.falla, en: hoja)
        danar()
        await apretar(VistaRevisar.yaLoMire, en: hoja, siNo: { estado.yaLoMire() }) { prueba.hoja == nil }
        await esperar("se cierra al apartarla") { ventana.attachedSheet == nil }
    }
}
