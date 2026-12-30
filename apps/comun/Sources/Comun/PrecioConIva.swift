import Foundation

/// Un precio neto y lo que da con IVA. La cuenta la hace el motor: contrato, sección 12.
public struct Opcion: Decodable, Equatable, Sendable {
    public var precio: String
    public var total: String
}

public struct SinIva: Decodable, Equatable, Sendable {
    public var exacto: Opcion?
    public var cercanos: [Opcion]
}

/// Para quien acordó un precio final: del precio con IVA al que va en el campo.
public struct PrecioConIva: Equatable, Sendable {
    /// El botón: cuándo sirve y qué hace.
    public static let pregunta = "¿Ya incluye IVA? Quitarlo"

    public enum Paso: Equatable, Sendable {
        case buscando
        /// Ninguno da justo: elige la persona.
        case elegir([Opcion])
        case puesto(Opcion)
        case falla(String)
    }

    /// Otro nombre que el de `paso(para:)`, que es el que se mira.
    private var actual: Paso?
    /// Lo que dice el campo mientras vale `actual`. Con otro precio ya no se muestra.
    private var campo = ""
    /// Como lo escribió la persona. Es a lo que vuelve «Deshacer».
    public private(set) var escrito = ""
    private var pedido = ""
    private var seEscribio = false
    /// Solo vale la respuesta a lo último que se pidió.
    private var turno = 0

    public init() {}

    public func paso(para precio: String) -> Paso? { precio == campo ? actual : nil }

    /// Solo con un precio escrito en esta visita: el de uno guardado ya es neto, y no se sabe si
    /// antes se le quitó el IVA. Con el IVA ya quitado, o por elegir, no se quita otra vez.
    public func sePuede(con precio: String) -> Bool {
        guard seEscribio else { return false }
        switch paso(para: precio) {
        case nil, .falla: break
        default: return false
        }
        guard case .valor(let valor) = Numero.leerMonto(precio) else { return false }
        return !Numero.esCero(valor)
    }

    /// Si puede llegar a salir: vacío o escrito aquí. Con uno ya guardado no quedaría más que un hueco.
    public func ocupaLugar(con precio: String) -> Bool { seEscribio || precio.sinOrillas.isEmpty }

    public func eligiendo(con precio: String) -> Bool {
        if case .elegir = paso(para: precio) { return true }
        return false
    }

    /// Lo que se lee. `cadaUno`: se vende más de uno, y el precio es el de cada uno.
    public func texto(para precio: String, cadaUno: Bool) -> String? {
        func dinero(_ valor: String) -> String { Numero.dinero(valor, moneda: "CLP") }
        return switch paso(para: precio) {
        case nil, .buscando: nil
        case .elegir:
            (cadaUno ? "Para uno solo, no" : "No") + " hay un precio que dé justo \(dinero(pedido))."
        case .puesto(let opcion):
            "\(dinero(opcion.total)) con IVA son \(dinero(opcion.precio)) sin IVA"
                + (cadaUno ? ", cada uno." : ".")
        case .falla(let motivo): motivo
        }
    }

    /// La persona cambió el precio.
    public mutating func escribir() {
        olvidar()
        seEscribio = true
    }

    public mutating func olvidar() {
        turno += 1
        actual = nil
    }

    public mutating func pedir(_ precio: String, valor: String) -> Int {
        olvidar()
        (campo, escrito, pedido) = (precio, precio, valor)
        actual = .buscando
        return turno
    }

    public func espera(_ suyo: Int, con precio: String) -> Bool {
        suyo == turno && paso(para: precio) == .buscando
    }

    /// El que da justo, si existe. Si no, queda por elegir.
    public mutating func recibir(_ respuesta: Result<SinIva, ErrorPuente>) -> Opcion? {
        switch respuesta {
        case .success(let hallado):
            if let exacto = hallado.exacto { return exacto }
            actual = .elegir(hallado.cercanos)
        case .failure(let falla): actual = .falla(falla.message)
        }
        return nil
    }

    /// El campo ya dice `campo`, que es el neto.
    public mutating func poner(_ opcion: Opcion, campo nuevo: String, escrito antes: String) {
        olvidar()
        (campo, escrito) = (nuevo, antes)
        actual = .puesto(opcion)
    }

    /// `cantidad` como la da el motor: «1.5».
    public static func masDeUno(_ cantidad: String) -> Bool { (Decimal(string: cantidad) ?? 0) > 1 }
}

extension Puente {
    /// No guarda nada. Una falla es parte de la respuesta: se dice, y lo escrito queda.
    public func sinIva(_ valor: String) -> Result<SinIva, ErrorPuente> {
        do {
            return .success(try quitarIva(pais: "CL", conIva: valor))
        } catch {
            return .failure(error as? ErrorPuente ?? .interno)
        }
    }
}
