import AppKit
import Comun

/// Cerrar de verdad cuando el motor no contesta. Después de «Cerrar igual» la app tiene que morir: si
/// sigue viva, la parte falla. `armar.sh` abre de nuevo y mira qué quedó.
extension Recorrido {
    private func precio(_ editor: EstadoEditor) -> EstadoEditor.Lugar {
        .init(linea: editor.lineas[0].id, campo: .precio)
    }

    private func dejarMudo() async {
        app.pasaLoNormal = { try? await Task.sleep(for: .milliseconds(500)) }
        await Mudo(app.puente).callar()
    }

    private func seCerro() async -> Never {
        try? await Task.sleep(for: .seconds(5))
        noPaso("«Cerrar igual» cierra la app")
    }

    // MARK: sin hoja, al guardar

    func cerrarGuardando() async {
        await esperar("abre en la lista, sin borradores") { filas?.isEmpty == true }
        app.hacer(.nuevo)
        guard let editor = app.editor else { noPaso("se abre un borrador") }
        editor.escribir(.init(linea: editor.lineas[0].id, campo: .descripcion), "Asesoría")
        editor.escribir(precio(editor), "1.000")
        comprobar("guarda", await app.guardar())
        await esperar("cargan los clientes") { !editor.clientes.cargando }

        await dejarMudo()
        editor.escribir(precio(editor), "2.000")
        await tecla("s", codigo: 1, .command)
        await esperar("dice que guardar demora") { app.demora == .guardar }

        // El botón rojo lleva a elegir, y Esc sigue esperando.
        ventana.performClose(nil)
        let cartel = await pregunta("el botón rojo lleva a elegir")
        await foto("y3-elegir-si-cerrar", de: cartel)
        // Cada vía que ve botones tiene que ver justo esos dos: ni un tercero ni uno repetido.
        let (deAppKit, delLector) = botonesPorVia(de: cartel)
        let vistos = [deAppKit, delLector].map { $0.map(\.nombre).sorted() }.filter { !$0.isEmpty }
        comprobar(
            "solo están los dos botones: \(vistos)",
            !vistos.isEmpty && vistos.allSatisfy { $0 == ["Cerrar igual", "Seguir esperando"] })
        let deEnter = (deAppKit + delLector).filter { $0.atajo == "⏎" }.map(\.nombre)
        comprobar("«Cerrar igual» no es el botón de Enter", !deEnter.contains("Cerrar igual"))
        await apretar("Seguir esperando", "⎋", en: cartel, "Esc sigue esperando") {
            ventana.attachedSheet == nil && !app.eligeSiCerrar
        }
        comprobar("sigue abierta, esperando lo mismo", ventana.isVisible && app.demora == .guardar)
        await foto("y4-cerrar-igual-guardando")
        print("Al guardar: el botón rojo preguntó, Esc siguió esperando. Ahora «Cerrar igual».")
        fflush(nil)
        await apretar(AvisoDeDemoraLarga.cerrarIgual, en: ventana, siNo: { app.cerrarSinEsperar() }) {
            false
        }
        await seCerro()
    }

    /// El motor nunca alcanzó a recibir el 2.000.
    func trasGuardando() async {
        await quedo("1.000")
        await foto("y5-tras-cerrar-guardando")
        print("Al abrir está el 1.000, que es lo que quedó, y la base está sana.")
        exit(0)
    }

    // MARK: con la hoja de recuperar

    func cerrarRecuperando() async {
        await quedo("1.000")
        guard let editor = app.editor else { noPaso("hay un borrador abierto") }
        let archivo = URL(filePath: rutaDeLaBase()).deletingLastPathComponent()
            .appending(path: "con-mil.getfactura")
        await app.respaldar(en: archivo)
        comprobar("respalda", app.respaldo == .hecho(archivo))
        app.respaldo = nil
        await esperar("se cierra el aviso") { ventana.attachedSheet == nil }
        editor.escribir(precio(editor), "3.000")
        comprobar("guarda", await app.guardar())
        await app.revisarRespaldo(archivo)
        guard case .porConfirmar = app.recuperacion else { noPaso("se ve qué trae") }
        let hoja = await pregunta("baja la hoja")

        await dejarMudo()
        Task { await app.recuperar() }
        await esperar("dice que recuperar demora") { app.demora == .recuperar }
        await tecla("q", codigo: 12, .command, en: hoja)
        await esperar("⌘Q lleva a elegir, encima de la hoja") { hoja.attachedSheet != nil }
        guard let cartel = hoja.attachedSheet else { noPaso("baja el cartel") }
        await foto("y6-cerrar-igual-recuperando", de: cartel)
        print("Al recuperar: ⌘Q preguntó encima de la hoja. Ahora «Cerrar igual».")
        fflush(nil)
        apretarEnElCartel("Cerrar igual", cartel)
        await seCerro()
    }

    /// Se cerró antes de cambiar la base: siguen los datos de hoy, y no los del respaldo.
    func trasRecuperando() async {
        await quedo("3.000")
        await foto("y7-tras-cerrar-recuperando")
        print("Al abrir está el 3.000, de hoy, y la base está sana.")
        exit(0)
    }

    // MARK: qué quedó

    /// Hay un solo borrador, con ese precio, y la base pasa la revisión que se le hace a un respaldo.
    private func quedo(_ esperado: String) async {
        await esperar("hay un solo borrador") { filas?.count == 1 }
        guard let id = filas?.first?.id else { return }
        app.hacer(.borrador(id))
        await esperar("quedó en \(esperado), y dice guardado") {
            app.editor?.lineas.first?.precio == esperado && app.editor?.aviso == .guardado
        }
        await esperar("cargan los clientes") { app.editor?.clientes.cargando == false }
        let copia = URL(filePath: rutaDeLaBase()).deletingLastPathComponent()
            .appending(path: "revision-\(UUID()).getfactura")
        let ruta = copia.path(percentEncoded: false)
        do {
            try await app.puente.respaldar(en: ruta)
            let visto = try await app.puente.revisar(respaldo: ruta, para: rutaDeLaBase())
            let hoy = try await app.puente.resumen()
            comprobar("la base está sana y entera", visto.conHuella && visto.trae == hoy)
            try FileManager.default.removeItem(at: copia)
        } catch {
            noPaso("la base está sana: \(error)")
        }
    }
}
