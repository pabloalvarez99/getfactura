import AppKit
import Comun
import SwiftUI

/// Lo que usa `armar.sh` para mirar, recorrer y medir la ventana. Solo con una base de prueba.
enum Ensayo {
    case capturas(URL)
    case recorrer(Recorrido.Parte, URL)
    /// La hora en que se mandó abrir la app, en segundos desde 1970.
    case medir(TimeInterval)
    /// Lo mismo, con la base grande de `Rapidez.swift`.
    case medirGrande(TimeInterval)
    case sembrarGrande

    init?(_ argumentos: [String]) {
        guard argumentos.count > 1 else { return nil }
        let parte = Recorrido.Parte(rawValue: argumentos[1])
        guard parte != nil || ["--capturas", "--medir", "--medir-grande", "--sembrar-grande"].contains(argumentos[1])
        else { return nil }
        guard argumentos.count == 3 else { fallar("\(argumentos[1]) pide un dato más.") }
        if argumentos[1] == "--sembrar-grande" {
            self = .sembrarGrande
        } else if argumentos[1].hasPrefix("--medir") {
            guard let partida = TimeInterval(argumentos[2]) else { fallar("La hora no se entiende.") }
            self = argumentos[1] == "--medir" ? .medir(partida) : .medirGrande(partida)
        } else {
            let carpeta = URL(filePath: argumentos[2], directoryHint: .isDirectory)
            if let parte { self = .recorrer(parte, carpeta) } else { self = .capturas(carpeta) }
        }
        // Nunca sobre los datos de verdad.
        let base = ProcessInfo.processInfo.environment["GETFACTURA_BASE", default: ""]
        if base.isEmpty { fallar("Falta GETFACTURA_BASE, con una base de prueba.") }
        if Self.esDeVerdad(base) {
            fallar("GETFACTURA_BASE es la base de verdad. Usa una de prueba.")
        }
    }

    /// Si está en la carpeta de getfactura de esta cuenta, aunque venga por un enlace.
    static func esDeVerdad(_ base: String, casa: String = casaDeLaCuenta()) -> Bool {
        let carpeta = rutaReal(casa + "/Library/Application Support/getfactura").lowercased()
        // El disco de un Mac no distingue mayúsculas.
        let real = rutaReal(base).lowercased()
        return real == carpeta || real.hasPrefix(carpeta + "/")
    }

    /// La que dice el sistema: `HOME` puede venir cambiada, justo para ensayar.
    private static func casaDeLaCuenta() -> String {
        guard let cuenta = getpwuid(getuid()), let casa = cuenta.pointee.pw_dir else {
            return NSHomeDirectory()
        }
        return String(cString: casa)
    }

    /// Sigue los enlaces de todo el camino, también los rotos y los de algo que aún no existe.
    private static func rutaReal(_ ruta: String, vueltas: Int = 0) -> String {
        let lugar = URL(filePath: ruta).standardizedFileURL
        guard lugar.path != "/", vueltas < 200 else { return lugar.path }
        let padre = rutaReal(lugar.deletingLastPathComponent().path, vueltas: vueltas + 1)
        let aqui = (padre as NSString).appendingPathComponent(lugar.lastPathComponent)
        guard let destino = try? FileManager.default.destinationOfSymbolicLink(atPath: aqui) else {
            return aqui
        }
        let entero =
            destino.hasPrefix("/") ? destino : (padre as NSString).appendingPathComponent(destino)
        return rutaReal(entero, vueltas: vueltas + 1)
    }
}

func fallar(_ motivo: String) -> Never {
    FileHandle.standardError.write(Data("getfactura: \(motivo)\n".utf8))
    exit(1)
}

/// Escribe «abrir guardar», en milisegundos. Abrir va desde que se mandó abrir hasta que se puede
/// escribir; guardar, desde Enter hasta que dice «Guardado».
@MainActor
func medir(_ estado: EstadoBorrador, _ ventana: NSWindow, desde partida: TimeInterval) async {
    guard estado.seEscribe else { fallar("No abrió: \(estado.aviso)") }
    ventana.contentView?.layoutSubtreeIfNeeded()
    ventana.displayIfNeeded()
    let abrir = Date().timeIntervalSince1970 - partida
    estado.escribir(descripcion: "Asesoría \(UUID().uuidString)")
    estado.escribir(precio: "150.000")
    let antes = Date().timeIntervalSince1970
    guard await estado.guardar() else { fallar("No guardó: \(estado.aviso)") }
    ventana.contentView?.layoutSubtreeIfNeeded()
    ventana.displayIfNeeded()
    let guardar = Date().timeIntervalSince1970 - antes
    print("\(Int(abrir * 1000)) \(Int(guardar * 1000))")
    exit(0)
}

/// Lo que no midió lo que debía. Se dice al final: una falla no deja sin las demás capturas.
@MainActor private var malas: [String] = []
/// Cuántas veces se miró con letra normal, y en cuántas SwiftUI midió el campo de más por dentro.
@MainActor private var miradas = 0
@MainActor private var deMas = 0

/// Cada estado, claro y oscuro, con letra normal y grande. La app dibuja su propia vista: no mira
/// la pantalla y no pide permiso para grabarla.
@MainActor
func sacarCapturas(en carpeta: URL) async {
    let puente = Puente()
    let base = rutaDeLaBase()
    let app = EstadoApp(puente: puente, ruta: base)
    let uno = app.primero
    await fotografiar(app, "1-abriendo", carpeta)
    await uno.iniciar()
    guard uno.aviso == .nuevo else { fallar("La base de las capturas tiene que ser nueva.") }
    await fotografiar(app, "2-nuevo", carpeta)

    // Lo más alto y lo más bajo que se escribe. El precio no tiene el foco: ahí se mide.
    let altas = "ÁÑ gjpq 😀"
    uno.escribir(descripcion: altas)
    uno.escribir(precio: altas)
    await fotografiar(app, "11-letras-altas", carpeta, letras: altas)
    uno.escribir(precio: "")

    uno.escribir(descripcion: "Asesoría de arquitectura")
    uno.escribir(precio: "1.5")
    await uno.guardar()
    await fotografiar(app, "3-no-guardado", carpeta)
    uno.escribir(precio: "50.000")
    await uno.calculando?.value
    await fotografiar(app, "4-sin-guardar", carpeta)
    uno.aviso = .guardando
    await fotografiar(app, "5-guardando", carpeta)
    uno.aviso = .sinGuardar
    guard await uno.guardar() else { fallar("No guardó: \(uno.aviso)") }
    await fotografiar(app, "6-guardado", carpeta)
    await repetir(app, "primer borrador")

    uno.escribir(precio: "55.000")
    await uno.calculando?.value
    await puente.fallarAlResponder(
        ErrorPuente(
            code: "disco_no_responde",
            message: "No se pudo usar el disco. Revisa que esté bien y que le quede espacio. "
                + "No se sabe si lo último quedó guardado: vuelve a intentarlo."))
    guard await !uno.guardar(), case .noSeSabe = uno.aviso else {
        fallar("El primer borrador no dijo la falla del disco: \(uno.aviso)")
    }
    await fotografiar(app, "12-sin-disco", carpeta)
    guard await uno.guardar() else { fallar("No guardó después de la falla: \(uno.aviso)") }

    await conRespaldoLargo(app, puente, carpeta) {
        await fotografiar(app, "20-respaldando", carpeta, tras: .seconds(1))
        // Quiso cerrar, dos veces: el aviso más largo.
        _ = app.cerrarEspera()
        _ = app.cerrarEspera()
        await fotografiar(app, "21-cerrar-igual", carpeta)
    }

    let otra = EstadoBorrador(puente: puente, ruta: base)
    await otra.iniciar()
    otra.escribir(precio: "80.000")
    guard await otra.guardar() else { fallar("La otra ventana no guardó: \(otra.aviso)") }
    uno.escribir(precio: "60.000")
    await uno.calculando?.value
    await uno.guardar()
    guard case .otraVentana = uno.aviso else { fallar("No notó la otra ventana: \(uno.aviso)") }
    await fotografiar(app, "7-otra-ventana", carpeta)

    let ajeno = base + "-ajeno.txt"
    guard FileManager.default.createFile(atPath: ajeno, contents: Data("mis notas".utf8)) else {
        fallar("No se pudo escribir junto a la base de prueba.")
    }
    let mala = EstadoApp(puente: Puente(), ruta: ajeno)
    await mala.iniciar()
    guard case .noAbrio = mala.primero.aviso else { fallar("Abrió como base un archivo ajeno.") }
    await fotografiar(mala, "8-no-abrio", carpeta)

    do {
        try await fotografiarEmpresa(puente, base, carpeta)
    } catch {
        fallar("No se pudo armar la empresa de las capturas: \(error)")
    }
    print("Con letra normal se miró \(miradas) veces; SwiftUI midió el campo de más en \(deMas).")
    if !malas.isEmpty { fallar("Alto malo:\n  " + malas.joined(separator: "\n  ")) }
    exit(0)
}

@MainActor
private func fotografiarEmpresa(_ puente: Puente, _ base: String, _ carpeta: URL) async throws {
    // Sin giro ni dirección: así se ve lo que falta.
    let empresa = EmpresaNueva(identificador: "11111111-1", nombre: "Ejemplo SpA")
    let id = try await puente.mandar(PedidoEmpezar(empresa: empresa)).empresa.id
    let cliente = try await puente.mandar(
        PedidoConClave<Cliente>(
            empresa: id,
            cliente: Ficha(identificador: "22222222-2", nombre: "Almacén Inventado Ltda.")))
    let harina = Item(
        descripcion: "Harina 25 kg", cantidad: "3", precioUnitario: "15990",
        descuento: Descuento(tipo: "porcentaje", valor: "10"), impuesto: "iva")
    let flete = Item(descripcion: "Flete", cantidad: "1", precioUnitario: "8000", impuesto: "iva")
    let contenido = Contenido(clienteId: cliente.id, fecha: "2026-12-24", items: [harina, flete])
    let borrador = try await puente.mandar(
        PedidoConClave<BorradorVisto>(empresa: id, borrador: contenido))

    let app = EstadoApp(puente: puente, ruta: base)
    await app.iniciar()
    await app.lista?.pidiendo?.value
    guard app.lista?.datos.count == 2 else { fallar("La lista no muestra los dos borradores.") }
    await fotografiar(app, "9-lista", carpeta)
    await repetir(app, "lista", ida: .borrador(borrador.id))
    app.ir(a: .borrador(borrador.id))
    await app.abriendo?.value
    guard let editor = app.editor else {
        fallar("No se abrió el borrador: \(app.falla?.motivo ?? "")")
    }
    await fotografiar(app, "10-borrador", carpeta)
    await conRespaldoLargo(app, puente, carpeta) {
        app.misDatos()
        await fotografiar(app, "19-abriendo-y-respaldando", carpeta, tras: .seconds(1))
        if app.esperando == nil { malas.append("19: no se alcanzó a ver «Abriendo…»") }
    }
    await app.abriendo?.value
    app.cerrarFicha()
    try await fotografiarDemoras(app, editor, puente, base, carpeta)
    try await fotografiarErrores(app, editor, puente, base, carpeta)
}

extension Puente {
    /// Como un respaldo largo: nada más se atiende hasta que termina.
    fileprivate func ocupar(hasta fin: DispatchSemaphore) { fin.wait() }
}

/// Mira la app con un respaldo que no termina hasta que `mirar` acaba.
@MainActor
private func conRespaldoLargo(
    _ app: EstadoApp, _ puente: Puente, _ carpeta: URL, mirar: @MainActor () async -> Void
) async {
    let fin = DispatchSemaphore(value: 0)
    let deSiempre = app.hacerRespaldo
    app.hacerRespaldo = { _ in await puente.ocupar(hasta: fin) }
    let respaldo = Task { await app.respaldar(en: carpeta.appending(path: "no-se-escribe.getfactura")) }
    // Que el motor ya esté ocupado antes de pedirle otra cosa.
    try? await Task.sleep(for: .milliseconds(300))
    await mirar()
    if !app.respaldando { malas.append("no se alcanzó a ver «Respaldando…»") }
    fin.signal()
    await respaldo.value
    app.respaldo = nil
    app.hacerRespaldo = deSiempre
}

/// Deja al motor sin contestar, como con el disco mudo, hasta que se suelta.
@MainActor
final class Mudo {
    private let puente: Puente
    private var fin: DispatchSemaphore?

    init(_ puente: Puente) { self.puente = puente }

    func callar() async {
        let fin = DispatchSemaphore(value: 0)
        self.fin = fin
        Task { [puente] in await puente.ocupar(hasta: fin) }
        // Que el motor ya esté ocupado antes de pedirle algo.
        try? await Task.sleep(for: .milliseconds(300))
    }

    func soltar() {
        fin?.signal()
        fin = nil
    }
}

/// El motor no contesta y ya pasó lo normal: aquí, medio segundo.
@MainActor
private func fotografiarDemoras(
    _ app: EstadoApp, _ editor: EstadoEditor, _ puente: Puente, _ base: String, _ carpeta: URL
) async throws {
    let deSiempre = app.pasaLoNormal
    app.pasaLoNormal = { try? await Task.sleep(for: .milliseconds(500)) }
    let mudo = Mudo(puente)

    let lugar = EstadoEditor.Lugar(linea: editor.lineas[0].id, campo: .precio)
    let precio = editor.lineas[0].precio
    editor.escribir(lugar, "14.000")
    await editor.calculando?.value
    await mudo.callar()
    let guardando = Task { await editor.guardar() }
    await fotografiar(app, "22-guardar-demora", carpeta, tras: .seconds(1))
    if app.demora != .guardar { malas.append("22: no se dijo que guardar demora") }
    mudo.soltar()
    guard await guardando.value else { fallar("Después de demorar, no guardó: \(editor.aviso)") }
    // Como estaba, para las fotos que siguen.
    editor.escribir(EstadoEditor.Lugar(linea: editor.lineas[0].id, campo: .precio), precio)
    guard await editor.guardar() else { fallar("No volvió a como estaba: \(editor.aviso)") }
    await editor.calculando?.value

    let respaldo = URL(filePath: base + "-demora.getfactura")
    try await puente.respaldar(en: respaldo.path(percentEncoded: false))
    await fotografiarHoja(app, "23-recuperar-demora", carpeta) {
        await mudo.callar()
        Task { await app.revisarRespaldo(respaldo) }
        try? await Task.sleep(for: .seconds(1))
        if app.demora != .revisar { malas.append("23: no se dijo que revisar demora") }
    } quitar: {
        mudo.soltar()
        Task {
            // El motor contesta recién ahora: la hoja se cierra cuando termina.
            while app.recuperacion == .revisando { try? await Task.sleep(for: .milliseconds(20)) }
            app.cerrarRecuperacion()
        }
    }
    // La última hoja también termina antes de seguir.
    while app.recuperacion != nil { try? await Task.sleep(for: .milliseconds(20)) }
    try? FileManager.default.removeItem(at: respaldo)
    app.pasaLoNormal = deSiempre
}

/// Lo que se ve cuando algo falla. La falla del disco es la respuesta del motor, puesta a mano; en
/// las demás la base está cerrada de verdad, o el archivo no es un respaldo.
@MainActor
private func fotografiarErrores(
    _ app: EstadoApp, _ editor: EstadoEditor, _ puente: Puente, _ base: String, _ carpeta: URL
) async throws {
    let sinEspacio = ErrorPuente(
        code: "sin_espacio",
        message: "No queda espacio en el disco. Libera espacio y vuelve a intentarlo. "
            + "Lo último no quedó guardado.")
    guard let id = editor.visto?.id else { fallar("El borrador de las capturas no está guardado.") }

    editor.escribir(.init(linea: editor.lineas[0].id, campo: .precio), "16.000")
    await puente.fallarAlResponder(sinEspacio)
    guard await !editor.guardar(), case .noSeSabe = editor.aviso else {
        fallar("El borrador no dijo la falla del disco: \(editor.aviso)")
    }
    await editor.calculando?.value
    await fotografiar(app, "13-borrador-sin-disco", carpeta)

    app.misDatos()
    await app.abriendo?.value
    guard let ficha = app.ficha else { fallar("No se abrió «Mis datos».") }
    ficha.escribir(.direccion, "Calle Inventada 123")
    await puente.fallarAlResponder(sinEspacio)
    guard await !ficha.guardar(), ficha.falla != nil else { fallar("La ficha no dijo la falla.") }
    await fotografiarHoja(app, "14-ficha-sin-disco", carpeta) {
        app.ficha = ficha
    } quitar: {
        app.ficha = nil
    }

    // Uno nuevo, para que se vea el buscador de clientes.
    app.hacer(.nuevo)
    guard let nuevo = app.editor else { fallar("No se abrió un borrador nuevo.") }
    await puente.cerrar()
    nuevo.clientes.cargar()
    await nuevo.clientes.pidiendo?.value
    guard nuevo.clientes.falla != nil else { fallar("Los clientes salieron con la base cerrada.") }
    await fotografiar(app, "15-clientes-falla", carpeta)

    app.hacer(.lista)
    await app.lista?.pidiendo?.value
    guard app.lista?.falla != nil else { fallar("La lista salió con la base cerrada.") }
    await fotografiar(app, "16-lista-falla", carpeta)

    app.hacer(.borrador(id))
    await app.abriendo?.value
    guard let falla = app.falla else { fallar("El borrador se abrió con la base cerrada.") }
    // El cartel es de macOS: su letra no cambia con ⌘+.
    await fotografiarHoja(app, "17-no-se-pudo-abrir", carpeta, crece: false) {
        app.falla = falla
    } quitar: {
        app.falla = nil
    }

    try await puente.abrir(base)
    let ajeno = URL(filePath: base + "-ajeno.txt")
    func revisar() async {
        await app.revisarRespaldo(ajeno)
        guard case .termino(let fin) = app.recuperacion, !fin.bien else {
            fallar("Aceptó como respaldo un archivo ajeno.")
        }
    }
    await fotografiarHoja(app, "18-recuperar-falla", carpeta) {
        await revisar()
    } quitar: {
        app.cerrarRecuperacion()
    }
}

/// Lo mismo que `fotografiar`, para lo que baja encima de la ventana. Al cerrar la hoja SwiftUI la
/// olvida: `poner` la pide de nuevo para cada foto.
@MainActor
private func fotografiarHoja(
    _ app: EstadoApp, _ nombre: String, _ carpeta: URL, crece: Bool = true,
    poner: @MainActor () async -> Void, quitar: @MainActor () -> Void
) async {
    let tonos: [(String, NSAppearance.Name)] = [("claro", .aqua), ("oscuro", .darkAqua)]
    quitar()
    for (tono, aspecto) in tonos {
        // Los carteles toman el tono de la app, y no el de su ventana.
        NSApp.appearance = NSAppearance(named: aspecto)
        var anchos: [CGFloat] = []
        for (tamano, paso) in [("normal", 0), ("grande", Letra.escalas.count - 1)] {
            let ventana = crearVentana(app, Letra(paso: paso))
            ventana.makeKeyAndOrderFront(nil)
            _ = await altoQuieto(ventana)
            await poner()
            for _ in 0..<250 where ventana.attachedSheet == nil {
                try? await Task.sleep(for: .milliseconds(20))
            }
            guard let hoja = ventana.attachedSheet, let vista = hoja.contentView else {
                malas.append("\(nombre)-\(tono)-\(tamano): no bajó la hoja")
                quitar()
                ventana.contentView = nil
                ventana.orderOut(nil)
                continue
            }
            _ = await altoQuieto(hoja)
            guardarFoto(vista, "\(nombre)-\(tono)-\(tamano)", carpeta)
            // Los carteles son de macOS: no la llevan ni crecen.
            if crece, !tieneBanda(vista) {
                malas.append("\(nombre)-\(tono)-\(tamano): falta la banda de borrador")
            }
            anchos.append(hoja.frame.width)
            quitar()
            for _ in 0..<250 where ventana.attachedSheet != nil {
                try? await Task.sleep(for: .milliseconds(20))
            }
            // Que no quede otra ventana mirando el mismo estado: bajaría su propia hoja.
            ventana.contentView = nil
            ventana.orderOut(nil)
        }
        if crece, anchos.count == 2, anchos[1] < anchos[0] * 1.3 {
            malas.append("\(nombre)-\(tono): la hoja con letra grande mide casi lo mismo, \(anchos)")
        }
    }
    NSApp.appearance = nil
}

@MainActor
private func fotografiar(
    _ app: EstadoApp, _ nombre: String, _ carpeta: URL, letras: String? = nil,
    tras espera: Duration = .zero
) async {
    let tonos: [(String, NSAppearance.Name)] = [("claro", .aqua), ("oscuro", .darkAqua)]
    var normales: [CGFloat] = []
    for (tono, aspecto) in tonos {
        var altos: [CGFloat] = []
        var anchos: [[CGFloat]] = []
        var topa = false
        for (tamano, paso) in [("normal", 0), ("grande", Letra.escalas.count - 1)] {
            let ventana = crearVentana(app, Letra(paso: paso))
            ventana.appearance = NSAppearance(named: aspecto)
            // A la vista: así se mide y se dibuja como la verdadera.
            ventana.makeKeyAndOrderFront(nil)
            if espera != .zero { try? await Task.sleep(for: espera) }
            let alto = await altoQuieto(ventana)
            // En una pantalla baja la ventana llega hasta donde cabe, y lo demás se desliza.
            topa = ventana.frame.height >= (ventana.screen?.visibleFrame.height ?? .infinity) - 1
            guard let vista = ventana.contentView else { fallar("La ventana está vacía.") }
            if topa, app.enPrimero, app.primero.seEscribe {
                // El aviso sale un poco después. Si justo cupo, no hace falta: queda en la salida.
                try? await Task.sleep(for: .milliseconds(500))
                let dice = tiene(VistaBorrador.hayMas, vista) ? "dice" : "NO dice"
                print("\(nombre)-\(tono)-\(tamano): la ventana topa con la pantalla, y \(dice) que hay más.")
            }
            // La ventana del primer borrador mide lo que tiene adentro. En las otras el alto es fijo:
            // se mira el campo, con su borde.
            if !tieneBanda(vista) { malas.append("\(nombre)-\(tono)-\(tamano): falta la banda de borrador") }
            altos.append(app.enPrimero ? alto : recuadros(en: vista).first ?? 0)
            anchos.append(controles(en: vista).map { $0.intrinsicContentSize.width })
            guardarFoto(vista, "\(nombre)-\(tono)-\(tamano)", carpeta)
            if let letras {
                mirarSiSeCortan(letras, en: vista, Letra(paso: paso), "\(nombre)-\(tono)-\(tamano)")
            }
            // Mientras abre, y si no abrió, no hay dónde escribir.
            if app.enPrimero, !app.primero.seEscribe {
                let sobran = recuadros(en: vista)
                if !sobran.isEmpty {
                    malas.append("\(nombre)-\(tono)-\(tamano): se ven campos de \(sobran) y no debería haber")
                }
            } else if paso == 0 {
                await mirarNormal(ventana, Letra(paso: paso), "\(nombre)-\(tono)")
            }
            // Esta ventana ya no se usa: si queda, baja también las hojas de las que siguen.
            ventana.contentView = nil
            ventana.orderOut(nil)
        }
        // Al doble de letra, si solo crecieran los espacios no llegaría a esto.
        if altos[0] <= 0 || altos[1] < altos[0] * 1.6, !(topa && altos[1] > altos[0]) {
            malas.append("\(nombre)-\(tono): la letra grande mide casi lo mismo, \(altos[0]) y \(altos[1])")
        }
        // «Mostrar» y la fecha: su ancho sale de la letra que de verdad usan.
        if anchos[0].count != anchos[1].count || zip(anchos[0], anchos[1]).contains(where: { $1 < $0 * 1.3 }) {
            malas.append("\(nombre)-\(tono): un control no crece con la letra, \(anchos[0]) y \(anchos[1])")
        }
        normales.append(altos[0])
        print("\(nombre)-\(tono): alto \(Int(altos[0])) normal, \(Int(altos[1])) grande")
    }
    if abs(normales[0] - normales[1]) > 1 {
        malas.append("\(nombre): la letra normal mide \(normales[0]) en claro y \(normales[1]) en oscuro")
    }
}

/// Un campo que mide de más sale a ratos: se repite lo que lo provocó, letra normal después de grande.
/// Con ventanas nuevas, como las capturas, y en la misma, como la persona con ⌘+, ⌘0 y otra pantalla.
@MainActor
private func repetir(_ app: EstadoApp, _ nombre: String, ida: EstadoApp.Destino? = nil) async {
    let tope = Letra.escalas.count - 1
    for vez in 1...6 {
        for paso in [tope, 0] {
            let letra = Letra(paso: paso)
            let ventana = crearVentana(app, letra)
            ventana.makeKeyAndOrderFront(nil)
            _ = await altoQuieto(ventana)
            if paso == 0 { await mirarNormal(ventana, letra, "\(nombre), ventana nueva \(vez)") }
            ventana.contentView = nil
            ventana.orderOut(nil)
        }
    }
    let letra = Letra()
    let ventana = crearVentana(app, letra)
    ventana.makeKeyAndOrderFront(nil)
    for vez in 1...6 {
        for _ in 0..<tope { letra.agrandar() }
        _ = await altoQuieto(ventana)
        letra.normal()
        // Una vez sin esperar: los campos de la otra pantalla nacen recién salidos de la letra grande.
        if vez % 2 == 0 {
            _ = await altoQuieto(ventana)
            await mirarNormal(ventana, letra, "\(nombre), ⌘0 número \(vez)")
        }
        guard let ida else { continue }
        app.hacer(ida)
        await app.abriendo?.value
        guard case .editor = app.pantalla else { fallar("No se abrió el borrador: \(app.falla?.motivo ?? "")") }
        _ = await altoQuieto(ventana)
        await mirarNormal(ventana, letra, "\(nombre), otra pantalla \(vez)")
        app.hacer(.lista)
        await app.lista?.pidiendo?.value
        _ = await altoQuieto(ventana)
        await mirarNormal(ventana, letra, "\(nombre), de vuelta \(vez)")
    }
    ventana.contentView = nil
    ventana.orderOut(nil)
}

/// Todos los campos a la vista miden lo de la letra normal. Si uno no, se mira de nuevo un segundo
/// después: así se sabe si se arregla solo.
@MainActor
private func mirarNormal(_ ventana: NSWindow, _ letra: Letra, _ donde: String) async {
    guard let vista = ventana.contentView else { fallar("La ventana está vacía.") }
    let debe = letra.altoDeCampo + 12
    let altos = recuadros(en: vista)
    let porDentro = camposDeTexto(en: vista).map { $0.frame.height }
    guard !altos.isEmpty else { return malas.append("\(donde): no se ve ningún campo") }
    miradas += 1
    if porDentro.contains(where: { $0 > letra.altoDeCampo + 1 }) {
        deMas += 1
        print("Nota: \(donde): por dentro \(porDentro), con recuadros de \(altos).")
    }
    guard altos.contains(where: { abs($0 - debe) > 1 }) else { return }
    try? await Task.sleep(for: .seconds(1))
    malas.append("\(donde): campos de \(altos) y no \(debe); un segundo después, \(recuadros(en: vista))")
}

/// El alto de cada campo con su borde, que es lo que se ve.
@MainActor
private func recuadros(en vista: NSView) -> [CGFloat] {
    marcasDeCampo(en: vista).map { $0.frame.height }
}

@MainActor
private func tieneBanda(_ vista: NSView) -> Bool { tiene(Banda.marca, vista) }

@MainActor
private func tiene(_ marca: String, _ vista: NSView) -> Bool {
    vista.identifier?.rawValue == marca && vista.bounds.height > 0
        || vista.subviews.contains { tiene(marca, $0) }
}

@MainActor
private func controles(en vista: NSView) -> [NSControl] {
    if vista is NSPopUpButton || vista is NSDatePicker { return (vista as? NSControl).map { [$0] } ?? [] }
    return vista.subviews.flatMap { controles(en: $0) }
}

@MainActor
private func marcasDeCampo(en vista: NSView) -> [NSView] {
    if vista.identifier?.rawValue == BordeDeCampo.marca { return [vista] }
    return vista.subviews.flatMap { marcasDeCampo(en: $0) }
}

/// Compara el alto de lo dibujado en el último campo con el del mismo texto dibujado con espacio de
/// sobra. Si algo sale cortado, mide menos.
@MainActor
private func mirarSiSeCortan(_ texto: String, en vista: NSView, _ letra: Letra, _ donde: String) {
    let campos = marcasDeCampo(en: vista).map { $0.convert($0.bounds, to: vista) }
    guard let foto = vista.bitmapImageRepForCachingDisplay(in: vista.bounds),
        let campo = campos.max(by: { vista.isFlipped ? $0.minY < $1.minY : $0.minY > $1.minY })
    else { fallar("No se pudo mirar la letra de \(donde).") }
    vista.cacheDisplay(in: vista.bounds, to: foto)
    let escala = CGFloat(foto.pixelsWide) / vista.bounds.width

    let suelto = NSAttributedString(
        string: texto, attributes: [.font: letra.letraDeCampo, .foregroundColor: NSColor.black])
    let lugar = NSSize(width: suelto.size().width + 20, height: suelto.size().height + 20)
    guard
        let aparte = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: Int(lugar.width * escala),
            pixelsHigh: Int(lugar.height * escala), bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0,
            bitsPerPixel: 0)
    else { fallar("No se pudo dibujar la letra de \(donde).") }
    aparte.size = lugar
    guard let lienzo = NSGraphicsContext(bitmapImageRep: aparte) else {
        fallar("No se pudo dibujar la letra de \(donde).")
    }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = lienzo
    suelto.draw(at: NSPoint(x: 10, y: 10))
    lienzo.flushGraphics()
    NSGraphicsContext.restoreGraphicsState()

    // Sin el borde. A lo ancho basta lo que ocupa el texto.
    var adentro = campo.insetBy(dx: 5, dy: 3)
    adentro.size.width = min(adentro.width, lugar.width)
    if !vista.isFlipped { adentro.origin.y = vista.bounds.height - adentro.maxY }
    let sale = altoDibujado(
        foto,
        CGRect(
            x: adentro.minX * escala, y: adentro.minY * escala, width: adentro.width * escala,
            height: adentro.height * escala)) / escala
    let debe = altoDibujado(
        aparte, CGRect(x: 0, y: 0, width: aparte.pixelsWide, height: aparte.pixelsHigh)) / escala
    print("\(donde): «\(texto)» ocupa \(sale) de alto, y suelto \(debe)")
    if debe <= 0 || sale < debe - 1 {
        malas.append("\(donde): la letra sale cortada, \(sale) de \(debe)")
    }
}

/// Desde la primera fila con algo hasta la última, en puntos de la foto. El fondo es la esquina.
private func altoDibujado(_ foto: NSBitmapImageRep, _ lugar: CGRect) -> CGFloat {
    func partes(_ x: Int, _ y: Int) -> [CGFloat]? {
        guard let color = foto.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB) else { return nil }
        return [color.redComponent, color.greenComponent, color.blueComponent, color.alphaComponent]
    }
    let (izquierda, arriba) = (Int(lugar.minX), Int(lugar.minY))
    guard let fondo = partes(izquierda, arriba) else { return 0 }
    let filas = (arriba..<Int(lugar.maxY)).filter { y in
        (izquierda..<Int(lugar.maxX)).contains { x in
            guard let punto = partes(x, y) else { return false }
            return zip(punto, fondo).contains { abs($0 - $1) > 0.3 }
        }
    }
    guard let primera = filas.first, let ultima = filas.last else { return 0 }
    return CGFloat(ultima - primera + 1)
}

/// De arriba abajo y de izquierda a derecha.
@MainActor
func camposDeTexto(en vista: NSView) -> [NSTextField] {
    func buscar(_ vista: NSView) -> [NSTextField] {
        if let campo = vista as? NSTextField, campo.isEditable { return [campo] }
        return vista.subviews.flatMap { buscar($0) }
    }
    return buscar(vista).sorted { uno, otro in
        let (a, b) = (uno.convert(uno.bounds, to: nil), otro.convert(otro.bounds, to: nil))
        return abs(a.midY - b.midY) > 2 ? a.midY > b.midY : a.minX < b.minX
    }
}

/// El alto de lo que hay en la ventana, cuando ya dejó de cambiar.
@MainActor
func altoQuieto(_ ventana: NSWindow) async -> CGFloat {
    var alto: CGFloat = 0
    var iguales = 0
    for _ in 0..<100 where iguales < 10 {
        try? await Task.sleep(for: .milliseconds(20))
        let ahora = ventana.contentView?.bounds.height ?? 0
        iguales = ahora == alto ? iguales + 1 : 0
        alto = ahora
    }
    return alto
}

/// Cuántos de cada mil puntos de un pedazo de la ventana están oscuros. Mira lo mismo que queda en la foto.
@MainActor
func tinta(en vista: NSView, _ donde: NSRect) -> Int {
    guard let foto = vista.bitmapImageRepForCachingDisplay(in: donde) else { return 0 }
    vista.cacheDisplay(in: donde, to: foto)
    var (oscuros, todos) = (0, 0)
    for x in stride(from: 0, to: foto.pixelsWide, by: 3) {
        for y in stride(from: 0, to: foto.pixelsHigh, by: 3) {
            guard let color = foto.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB) else { continue }
            todos += 1
            if color.alphaComponent > 0.5, color.brightnessComponent < 0.5 { oscuros += 1 }
        }
    }
    return todos == 0 ? 0 : oscuros * 1000 / todos
}

/// En una hoja escrita hay entre 20 y 40 de cada mil. En blanco, ninguno; sin dibujar, con el
/// fondo oscuro, todos.
func pareceEscrita(_ tinta: Int) -> Bool { tinta > 10 && tinta < 300 }

@MainActor
func guardarFoto(_ vista: NSView, _ nombre: String, _ carpeta: URL) {
    vista.layoutSubtreeIfNeeded()
    guard let foto = vista.bitmapImageRepForCachingDisplay(in: vista.bounds) else {
        fallar("No se pudo dibujar \(nombre).")
    }
    vista.cacheDisplay(in: vista.bounds, to: foto)
    // El fondo de una hoja lo pinta su ventana, no la vista: sin esto queda letra clara sin fondo.
    guard let conFondo = vista.bitmapImageRepForCachingDisplay(in: vista.bounds),
        let lienzo = NSGraphicsContext(bitmapImageRep: conFondo)
    else { fallar("No se pudo dibujar \(nombre).") }
    let todo = NSRect(origin: .zero, size: vista.bounds.size)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = lienzo
    vista.effectiveAppearance.performAsCurrentDrawingAppearance {
        NSColor.windowBackgroundColor.setFill()
        todo.fill()
    }
    _ = foto.draw(
        in: todo, from: todo, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
    lienzo.flushGraphics()
    NSGraphicsContext.restoreGraphicsState()
    guard let png = conFondo.representation(using: .png, properties: [:]) else {
        fallar("No se pudo dibujar \(nombre).")
    }
    do {
        try png.write(to: carpeta.appending(path: "\(nombre).png"))
    } catch {
        fallar("No se pudo guardar \(nombre).png.")
    }
}
