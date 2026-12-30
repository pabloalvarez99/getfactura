import AppKit
import Comun
import QuartzCore

/// La medida de rapidez: 1.000 clientes y 5.000 borradores. Lo usa `armar.sh medir`.
enum BaseGrande {
    static let clientes = 1000
    static let borradores = 5000
    /// Los más nuevos, que son los que se ven primero, son los más pesados.
    static let largos = 50
    static let itemsDeUnLargo = 60

    /// Lo que se busca y cuántos borradores tienen que salir.
    static let busquedas = [
        (nombre: "buscar-cliente", texto: "inventado 0777", salen: 5),
        (nombre: "buscar-vendido", texto: "zapallo", salen: 7),
        (nombre: "buscar-nada", texto: "xilofono", salen: 0),
    ]

    static func cliente(_ numero: Int) -> Ficha {
        let nombre = "Almacén Inventado " + String(format: "%04d", numero) + " Ltda."
        return Ficha(
            identificador: rut(20_000_000 + numero), nombre: nombre, actividad: "Almacén",
            direccion: "Calle Inventada \(numero)", localidad: "Ñuñoa")
    }

    static func borrador(_ numero: Int, cliente: String) -> Contenido {
        let cuantos = numero >= borradores - largos ? itemsDeUnLargo : 1 + numero % 19
        let cosas = ["Harina 25 kg", "Pan amasado", "Leña seca", "Asesoría", "Flete", "Té", "Queso"]
        var items = (0..<cuantos).map { lugar in
            Item(
                descripcion: "\(cosas[(numero + lugar) % cosas.count]) número \(lugar + 1)",
                cantidad: "\(1 + lugar % 5)", precioUnitario: "\(1000 + (numero * 37 + lugar) % 90000)",
                impuesto: lugar % 10 == 9 ? "exento" : "iva")
        }
        // Repartido por toda la base, y nunca en el primer ítem si hay más de uno.
        if numero % 700 == 350 { items[cuantos - 1].descripcion = "Zapallo camote" }
        return Contenido(clienteId: cliente, fecha: "2026-12-24", items: items)
    }

    static func rut(_ numero: Int) -> String {
        var (resto, suma, peso) = (numero, 0, 2)
        while resto > 0 {
            suma += resto % 10 * peso
            resto /= 10
            peso = peso == 7 ? 2 : peso + 1
        }
        let digito = 11 - suma % 11
        return "\(numero)-\(digito == 11 ? "0" : digito == 10 ? "K" : "\(digito)")"
    }

    /// Por el puente, como lo haría una persona. Demora: `armar.sh` la guarda para la otra vez.
    static func sembrar(
        en ruta: String, clientes: Int = BaseGrande.clientes, borradores: Int = BaseGrande.borradores
    ) async throws {
        let puente = Puente()
        try await puente.abrir(ruta)
        let empresa = try await puente.mandar(PedidoEmpezar(empresa: EmpresaNueva(
            identificador: "11111111-1", nombre: "Ejemplo SpA"))).empresa.id
        var ids: [String] = []
        for numero in 0..<clientes {
            let pedido = try PedidoConClave<Cliente>(empresa: empresa, cliente: cliente(numero))
            ids.append(try await puente.mandar(pedido).id)
        }
        for numero in (BaseGrande.borradores - borradores)..<BaseGrande.borradores {
            let contenido = borrador(numero, cliente: ids[numero % clientes])
            _ = try await puente.mandar(
                PedidoConClave<BorradorVisto>(empresa: empresa, borrador: contenido))
        }
        await puente.cerrar()
    }
}

/// Una apertura de la app: mide abrir, buscar y guardar, y escribe «nombre milisegundos».
/// Cada medida termina con la ventana dibujada, no con la respuesta del motor.
@MainActor
struct Rapidez {
    let app: EstadoApp
    let ventana: NSWindow
    /// La hora en que se mandó abrir la app, en segundos desde 1970.
    let partida: TimeInterval

    func medir() async {
        // Adelante, aunque otra app no suelte el primer plano.
        ventana.orderFrontRegardless()
        await medir("abrir", desde: partida) {
            seVe && lista?.datos.count == 50 && lista?.cargando == false && escribiendo
        }
        for busqueda in BaseGrande.busquedas { await buscar(busqueda) }

        app.hacer(.nuevo)
        await esperar("se abre uno nuevo") {
            app.editor?.visto == nil && app.editor?.clientes.datos.isEmpty == false && escribiendo
        }
        guard let nuevo = app.editor, let cliente = nuevo.clientes.datos.first else { return }
        nuevo.elegir(cliente)
        nuevo.escribir(.init(linea: nuevo.lineas[0].id, campo: .descripcion), "Asesoría")
        nuevo.escribir(.init(linea: nuevo.lineas[0].id, campo: .precio), "150.000")
        await guardar("guardar-nuevo", nuevo)

        app.hacer(.lista)
        await esperar("vuelve a la lista") { app.editor == nil && lista?.cargando == false }
        lista?.escribir(buscar: "")
        await esperar("está la lista entera") { lista?.datos.count == 50 && lista?.cargando == false }
        guard let largo = lista?.datos.first(where: { $0.items == BaseGrande.itemsDeUnLargo }) else {
            fallar("No hay un borrador de \(BaseGrande.itemsDeUnLargo) ítems a la vista.")
        }
        app.hacer(.borrador(largo.id))
        await esperar("se abre el largo") { app.editor?.visto?.id == largo.id && escribiendo }
        guard let editor = app.editor else { return }
        let linea = editor.lineas[0]
        editor.escribir(
            .init(linea: linea.id, campo: .precio), linea.precio == "2.000" ? "3.000" : "2.000")
        await guardar("guardar-de-la-lista", editor)

        exit(salioMal.valor ? 1 : 0)
    }

    private let salioMal = Marcador()
    private final class Marcador { var valor = false }

    init(app: EstadoApp, ventana: NSWindow, partida: TimeInterval) {
        self.app = app
        self.ventana = ventana
        self.partida = partida
    }

    /// Tapada, o con la pantalla apagada, macOS puede no dibujarla: ese número no vale.
    private var seVe: Bool {
        ventana.occlusionState.contains(.visible) && CGDisplayIsAsleep(CGMainDisplayID()) == 0
    }

    private var lista: EstadoBusqueda<BorradorResumido>? { app.lista }
    /// Hay un campo que recibe las teclas.
    private var escribiendo: Bool { ventana.firstResponder is NSText }

    /// Las dos últimas letras van al ritmo de una persona: así la búsqueda anterior puede estar a
    /// medio camino cuando llega la última, como pasa de verdad.
    private func buscar(_ busqueda: (nombre: String, texto: String, salen: Int)) async {
        (ventana.firstResponder as? NSText)?.selectAll(nil)
        for letra in busqueda.texto.dropLast(2) { escribir(String(letra)) }
        for letra in busqueda.texto.suffix(2).dropLast() {
            try? await Task.sleep(for: .milliseconds(150))
            escribir(String(letra))
        }
        try? await Task.sleep(for: .milliseconds(150))
        let antes = Date().timeIntervalSince1970
        escribir(String(busqueda.texto.suffix(1)))
        await medir(busqueda.nombre, desde: antes) {
            lista?.buscar == busqueda.texto && lista?.cargando == false
        }
        if lista?.datos.count != busqueda.salen {
            fallar("«\(busqueda.texto)» da \(lista?.datos.count ?? -1) y no \(busqueda.salen).")
        }
    }

    /// Desde ⌘S hasta que se lee «Guardado».
    private func guardar(_ nombre: String, _ editor: EstadoEditor) async {
        await editor.calculando?.value
        await esperar("se ve el total") { editor.totales != nil && editor.aviso == .sinGuardar }
        let antes = Date().timeIntervalSince1970
        guard let tecla = self.tecla("s", codigo: 1, .command, .keyDown),
            NSApp.mainMenu?.performKeyEquivalent(with: tecla) == true
        else { fallar("⌘S no llegó.") }
        await medir(nombre, desde: antes) { editor.aviso == .guardado && !editor.sinGuardar }
    }

    private func medir(_ nombre: String, desde antes: TimeInterval, _ listo: () -> Bool) async {
        await esperar(nombre, listo)
        // Dentro del reloj: sacar la foto obliga a dibujar lo que falte, y eso también se espera.
        let recien = retratar()
        let ms = Int((Date().timeIntervalSince1970 - antes) * 1000)
        exigirQueSeVea()
        // Fuera del reloj: si la ventana sigue cambiando, no estaba dibujada y el número no vale.
        try? await Task.sleep(for: .milliseconds(150))
        pintar()
        let despues = retratar()
        exigirQueSeVea()
        print("\(nombre) \(ms)")
        let puntos = distintos(recien, despues)
        // El cursor que parpadea son menos de 200.
        guard puntos > 400 else { return }
        salioMal.valor = true
        FileHandle.standardError.write(
            Data("getfactura: \(nombre) no estaba dibujado: después cambiaron \(puntos) puntos.\n".utf8))
        let carpeta = URL(filePath: rutaDeLaBase()).deletingLastPathComponent()
        for (cual, foto) in [("a", recien), ("b", despues)] {
            let archivo = carpeta.appending(path: "medir-\(nombre)-\(cual).png")
            try? foto.representation(using: .png, properties: [:])?.write(to: archivo)
        }
    }

    private func esperar(_ que: String, _ listo: () -> Bool) async {
        let fin = ContinuousClock.now + .seconds(20)
        while !listo() {
            if ContinuousClock.now > fin {
                exigirQueSeVea()
                fallar("No pasó: \(que).")
            }
            try? await Task.sleep(for: .milliseconds(1))
        }
        // Una vuelta más, para que SwiftUI tome lo último, y se dibuja.
        try? await Task.sleep(for: .milliseconds(1))
        pintar()
    }

    private func exigirQueSeVea() {
        if !seVe { fallar("La ventana está tapada o la pantalla está apagada: así no se mide.") }
    }

    private func pintar() {
        ventana.contentView?.layoutSubtreeIfNeeded()
        ventana.displayIfNeeded()
        CATransaction.flush()
    }

    private func retratar() -> NSBitmapImageRep {
        guard let vista = ventana.contentView,
            let foto = vista.bitmapImageRepForCachingDisplay(in: vista.bounds)
        else { fallar("No se pudo dibujar la ventana.") }
        vista.cacheDisplay(in: vista.bounds, to: foto)
        return foto
    }

    /// Sin la orilla derecha: ahí la barra de deslizar aparece y se va sola.
    private func distintos(_ una: NSBitmapImageRep, _ otra: NSBitmapImageRep) -> Int {
        guard let a = una.bitmapData, let b = otra.bitmapData, una.bytesPerRow == otra.bytesPerRow,
            una.pixelsHigh == otra.pixelsHigh, una.bitsPerPixel == otra.bitsPerPixel
        else { return .max }
        let bytes = una.bitsPerPixel / 8
        let orilla = Int(20 * CGFloat(una.pixelsWide) / max(una.size.width, 1))
        var cuantos = 0
        for y in 0..<una.pixelsHigh {
            for x in 0..<max(una.pixelsWide - orilla, 0) {
                let lugar = y * una.bytesPerRow + x * bytes
                for i in lugar..<(lugar + bytes) where abs(Int(a[i]) - Int(b[i])) > 40 {
                    cuantos += 1
                    break
                }
            }
        }
        return cuantos
    }

    private func escribir(_ letra: String) {
        for tipo in [NSEvent.EventType.keyDown, .keyUp] {
            guard let tecla = self.tecla(letra, codigo: 0, [], tipo) else { fallar("No se pudo armar la tecla.") }
            ventana.sendEvent(tecla)
        }
    }

    private func tecla(
        _ texto: String, codigo: UInt16, _ con: NSEvent.ModifierFlags, _ tipo: NSEvent.EventType
    ) -> NSEvent? {
        NSEvent.keyEvent(
            with: tipo, location: .zero, modifierFlags: con,
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: ventana.windowNumber,
            context: nil, characters: texto, charactersIgnoringModifiers: texto, isARepeat: false,
            keyCode: codigo)
    }
}
