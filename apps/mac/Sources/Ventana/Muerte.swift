import Comun
import Foundation

/// La app muere apenas dice «Guardado en este Mac», y al abrirla está todo. Son ocho vueltas: cada
/// una mira lo que dejó la anterior, guarda lo suyo, lo avisa y espera que `armar.sh` la mate.
extension Recorrido {
    /// La dice `armar.sh`: así lo que tiene que haber no sale de la misma base que se mira.
    private var vuelta: Int {
        guard let numero = ProcessInfo.processInfo.environment["GETFACTURA_VUELTA"].flatMap({ Int($0) })
        else { fallar("Falta GETFACTURA_VUELTA, el número de la vuelta.") }
        return numero
    }

    private func descripcion(_ vuelta: Int) -> String { "Vuelta \(vuelta), ñandú y té" }
    private func cobro(_ vuelta: Int) -> String { "\(vuelta).500" }

    // MARK: el primer borrador, el mismo en todas las vueltas

    func morirPrimero() async {
        let vuelta = self.vuelta
        await quedoElPrimero(vuelta - 1)
        estado.escribir(descripcion: descripcion(vuelta))
        estado.escribir(precio: cobro(vuelta))
        await guardarYMorir { estado.aviso == .guardado }
    }

    func siguePrimero() async {
        await quedoElPrimero(vuelta)
        await foto("y1-sigue-el-primero")
        print("Primer borrador: la app murió \(vuelta) veces al decir «Guardado», y está lo último.")
        exit(0)
    }

    private func quedoElPrimero(_ vuelta: Int) async {
        await esperar("está lo de la vuelta \(vuelta), entero") {
            guard app.enPrimero else { return false }
            if vuelta == 0 { return estado.aviso == .nuevo }
            return estado.aviso == .guardado && estado.descripcion == descripcion(vuelta)
                && estado.precio == cobro(vuelta) && estado.totales != nil
        }
    }

    // MARK: los de la empresa. Una vuelta crea uno, y la que sigue lo edita

    func morirEmpresa() async {
        let vuelta = self.vuelta
        await quedaronLosDeLaEmpresa(vuelta - 1)
        if vuelta % 2 == 1 { app.hacer(.nuevo) }
        guard let editor = app.editor else { noPaso("hay un borrador abierto") }
        editor.escribir(.init(linea: editor.lineas[0].id, campo: .descripcion), descripcion(vuelta))
        editor.escribir(.init(linea: editor.lineas[0].id, campo: .precio), cobro(vuelta))
        await guardarYMorir { editor.aviso == .guardado }
    }

    func sigueEmpresa() async {
        await quedaronLosDeLaEmpresa(vuelta)
        await foto("y2-siguen-los-de-la-empresa")
        print("Empresa: la app murió \(vuelta) veces al decir «Guardado», y están todos, sin repetirse.")
        exit(0)
    }

    /// Los de antes están como los dejó su edición. El último queda abierto.
    private func quedaronLosDeLaEmpresa(_ vuelta: Int) async {
        let deben = Set((0...vuelta).filter { $0 > 0 && ($0 % 2 == 0 || $0 == vuelta) }.map { descripcion($0) })
        await esperar("la lista tiene lo de \(vuelta) vueltas y nada más") {
            guard let filas else { return false }
            return filas.count == deben.count && Set(filas.compactMap(\.vendido)) == deben
        }
        for numero in 1...max(vuelta, 1) where deben.contains(descripcion(numero)) {
            app.hacer(.lista)
            await esperar("vuelve a la lista") { filas?.count == deben.count }
            guard let fila = filas?.first(where: { $0.vendido == descripcion(numero) }) else {
                noPaso("está el de la vuelta \(numero)")
            }
            app.hacer(.borrador(fila.id))
            await esperar("el de la vuelta \(numero) está entero") {
                guard let editor = app.editor, editor.visto?.id == fila.id else { return false }
                return editor.lineas.count == 1 && editor.lineas[0].descripcion == descripcion(numero)
                    && editor.lineas[0].precio == cobro(numero) && editor.aviso == .guardado
            }
        }
    }

    // MARK: morir

    /// No espera a que se dibuje: avisa en el mismo instante en que la app da por guardado.
    private func guardarYMorir(_ guardado: () -> Bool) async {
        comprobar("lo nuevo todavía no está guardado", !guardado())
        let guardando = Task { await app.guardar() }
        let fin = ContinuousClock.now + .seconds(5)
        while !guardado() {
            if ContinuousClock.now > fin { noPaso("dice que guardó") }
            await Task.yield()
        }
        print("guardado \(vuelta)")
        fflush(nil)
        _ = await guardando.value
        try? await Task.sleep(for: .seconds(30))
        noPaso("armar.sh la mata")
    }
}
