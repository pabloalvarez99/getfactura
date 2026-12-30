import Comun
import Foundation

/// La app con el disco lleno de verdad. Lo corre `armar.sh lleno`, en una imagen de disco chica: se
/// llena esa, nunca el disco del Mac.
extension Recorrido {
    private static let tope = 200_000_000
    /// Lo último que queda guardado, y lo que tiene que estar al abrir de nuevo.
    private static let ultimo = "777.000"

    private var lugar: URL { URL(filePath: rutaDeLaBase()).deletingLastPathComponent() }
    private var relleno: URL { lugar.appending(path: "relleno") }

    func lleno() async {
        // Fuera de la imagen, para tener qué recuperar. La pone `armar.sh`, que la borra al salir; la
        // del sistema no sirve: queda fuera de ~/getfactura.
        guard let temporal = ProcessInfo.processInfo.environment["TMPDIR"], temporal.contains("/getfactura/")
        else { fallar("Falta TMPDIR, la carpeta de armar.sh.") }
        let aparte = URL(filePath: temporal)
        // Antes de escribir nada: si no es la imagen chica, no se sigue.
        guard let datos = try? lugar.resourceValues(forKeys: [.volumeTotalCapacityKey]),
            let mide = datos.volumeTotalCapacity, mide < Self.tope
        else { fallar("La base no está en un disco chico: no se llena.") }

        await esperar("abre en la lista, sin borradores") { filas?.isEmpty == true }
        app.hacer(.nuevo)
        guard let editor = app.editor else { noPaso("se abre un borrador") }
        let precio = EstadoEditor.Lugar(linea: editor.lineas[0].id, campo: .precio)
        editor.escribir(.init(linea: editor.lineas[0].id, campo: .descripcion), "Asesoría")
        editor.escribir(precio, "1.500")
        comprobar("con espacio guarda", await app.guardar())
        let bueno = aparte.appending(path: "antes-de-llenar.getfactura")
        await app.respaldar(en: bueno)
        comprobar("con espacio respalda", app.respaldo == .hecho(bueno))
        await cerrarElAviso()

        // Guardar. Lo primero puede caber en lo que la base ya tenía pedido: se sigue hasta que no.
        llenar()
        var guardados = 0
        while guardados < 300 {
            editor.escribir(precio, "\(guardados + 2).500")
            guard await app.guardar() else { break }
            guardados += 1
        }
        guard let motivo = editor.aviso.falla else { noPaso("con el disco lleno, guardar falla") }
        comprobar("dice que falta espacio: \(motivo)", motivo.contains("espacio"))
        comprobar(
            "lo escrito sigue en la ventana",
            editor.lineas[0].precio == "\(guardados + 2).500" && editor.sinGuardar)
        await foto("z1-guardar-sin-espacio")

        // Respaldar en el mismo disco.
        let malo = lugar.appending(path: "no-cabe.getfactura")
        await app.respaldar(en: malo)
        guard case .noSePudo(let porque) = app.respaldo else { noPaso("con el disco lleno, no respalda") }
        comprobar("dice que falta espacio: \(porque)", porque.contains("espacio"))
        comprobar("no queda un respaldo a medias", dejados("no-cabe").isEmpty)
        await esperar("baja el aviso") { ventana.attachedSheet != nil }
        await foto("z2-respaldar-sin-espacio", de: ventana.attachedSheet)
        await cerrarElAviso()

        // Al liberar espacio, lo mismo se guarda, y una sola vez.
        liberar()
        editor.escribir(precio, Self.ultimo)
        comprobar("con espacio de nuevo, guarda", await app.guardar())
        app.hacer(.lista)
        await esperar("hay un solo borrador") { filas?.count == 1 }

        // Recuperar.
        llenar()
        await app.revisarRespaldo(bueno)
        if case .porConfirmar = app.recuperacion { await app.recuperar() }
        guard case .termino(let fin) = app.recuperacion else { noPaso("recuperar termina") }
        let textos = fin.textos.joined(separator: " ")
        comprobar("con el disco lleno no recupera, y lo dice: \(fin.titulo). \(textos)", !fin.bien)
        comprobar("y dice que los datos no cambiaron", textos.contains(FinDeRecuperar.sinCambios))
        await esperar("baja la hoja") { ventana.attachedSheet != nil }
        await foto("z3-recuperar-sin-espacio", de: ventana.attachedSheet)
        liberar()
        print("Disco lleno: \(guardados) guardados cupieron. Guardar dijo «\(motivo)»")
        print("Respaldar dijo «\(porque)» Recuperar dijo «\(fin.titulo). \(textos)»")
        exit(0)
    }

    /// Otra apertura, con espacio: nada se perdió ni quedó repetido, y se puede seguir.
    func despuesDeLleno() async {
        await esperar("hay un solo borrador") { filas?.count == 1 }
        guard let id = filas?.first?.id else { return }
        app.hacer(.borrador(id))
        await esperar("está lo último que dijo guardado") {
            app.editor?.lineas.first?.precio == Self.ultimo && app.editor?.aviso == .guardado
        }
        guard let editor = app.editor else { return }
        editor.escribir(.init(linea: editor.lineas[0].id, campo: .precio), "1.000")
        comprobar("se puede seguir guardando", await app.guardar())
        await foto("z4-despues")
        print("Al abrir de nuevo estaba lo último guardado, una vez, y se pudo seguir.")
        exit(0)
    }

    private func cerrarElAviso() async {
        app.respaldo = nil
        await esperar("se cierra el aviso") { ventana.attachedSheet == nil }
    }

    private func dejados(_ comienzo: String) -> [String] {
        let nombres = (try? FileManager.default.contentsOfDirectory(
            atPath: lugar.path(percentEncoded: false))) ?? []
        return nombres.filter { $0.contains(comienzo) }
    }

    /// De a pedazos cada vez más chicos, hasta que no cabe nada.
    private func llenar() {
        let ruta = relleno.path(percentEncoded: false)
        guard FileManager.default.createFile(atPath: ruta, contents: nil),
            let archivo = try? FileHandle(forWritingTo: relleno)
        else { noPaso("se crea el relleno") }
        var escrito = 0
        for pedazo in [1 << 20, 1 << 16, 1 << 12] {
            while (try? archivo.write(contentsOf: Data(count: pedazo))) != nil {
                escrito += pedazo
                if escrito > Self.tope { noPaso("el disco chico se llena") }
            }
        }
        try? archivo.synchronize()
        try? archivo.close()
    }

    private func liberar() {
        do { try FileManager.default.removeItem(at: relleno) } catch {
            noPaso("se borra el relleno para liberar espacio: \(error)")
        }
    }
}
