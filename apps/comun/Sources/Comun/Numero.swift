import Foundation

/// Pasa del modo de escribir en Chile (1.500,5) al del motor ("1500.5") y al revés.
/// Es la misma regla de `crates/api/ui/formato.js`: si cambia una, cambia la otra.
/// Todo se hace con texto: un monto nunca pasa por Double.
public enum Numero {
    public enum Lectura: Equatable, Sendable {
        case valor(String)
        case error(String)
    }

    private static let ejemplo = "Los miles van con punto y los decimales con coma. Ejemplo: 1.500,5"

    /// Lo dudoso no se adivina: se pregunta.
    public static func leer(_ texto: String, decimales: Int = 4) -> Lectura {
        let limpio = texto.trimmingCharacters(in: .whitespacesAndNewlines)
        if limpio.isEmpty { return .error("Escribe un número.") }
        guard limpio.allSatisfy({ "0123456789.,".contains($0) }) else {
            return .error("Usa solo números. Ejemplo: 1.500,5")
        }

        let partes = separar(limpio, por: ",")
        if partes.count > 2 { return .error("Usa una sola coma, para los decimales.") }
        let entero = partes[0]
        let decimal = partes.count == 2 ? partes[1] : nil
        if decimal == "" { return .error("Falta el número después de la coma.") }

        let grupos = separar(entero, por: ".")
        if grupos.count > 1, !sonMiles(grupos) {
            if decimal == nil, grupos.count == 2, grupos[0] != "", grupos[1] != "" {
                return .error("¿Quisiste escribir \(grupos[0]),\(grupos[1])? Los decimales van con coma.")
            }
            return .error(ejemplo)
        }
        if let decimal, decimal.contains(".") { return .error(ejemplo) }

        let sinCeros = String(grupos.joined().drop { $0 == "0" })
        let enteros = sinCeros.isEmpty ? "0" : sinCeros
        var fraccion = decimal ?? ""
        while fraccion.last == "0" { fraccion.removeLast() }
        if fraccion.count > decimales {
            return .error(
                decimales == 0 ? "Escribe un monto sin decimales." : "Usa hasta \(decimales) decimales."
            )
        }
        return .valor(fraccion.isEmpty ? enteros : "\(enteros).\(fraccion)")
    }

    /// Un monto también puede venir como se escribe en Chile: «$ 150.000» o «150.000.-».
    public static func leerMonto(_ texto: String, decimales: Int = 4) -> Lectura {
        var limpio = texto.trimmingCharacters(in: .whitespacesAndNewlines)
        if limpio.hasPrefix("$") { limpio.removeFirst() }
        if limpio.hasSuffix(".-") { limpio.removeLast(2) }
        limpio = limpio.trimmingCharacters(in: .whitespacesAndNewlines)
        // «150,000» puede ser 150 o 150 mil, y «1.500,000» también.
        if let partes = limpio.wholeMatch(of: comaYTres) {
            let otra = partes.2 == "000" ? "" : " Si son decimales, escribe \(limpio)0."
            let miles = conMiles("\(partes.1)\(partes.2)".filter { $0 != "." })
            return .error("¿Quisiste escribir \(miles)? Los miles van con punto.\(otra)")
        }
        return leer(limpio, decimales: decimales)
    }

    public static func mostrar(_ valor: String) -> String {
        let partes = separar(valor, por: ".")
        let entero = conMiles(partes[0])
        return partes.count == 1 ? entero : "\(entero),\(partes[1])"
    }

    /// Para un campo: como lo entiende `leerMonto`. Con tres decimales justos se agrega un cero.
    public static func mostrarMonto(_ valor: String) -> String {
        let texto = mostrar(valor)
        return texto.wholeMatch(of: comaYTres) == nil ? texto : texto + "0"
    }

    private static var comaYTres: Regex<(Substring, Substring, Substring)> {
        /([1-9][0-9]*|[1-9][0-9]{0,2}(?:\.[0-9]{3})+),([0-9]{3})/
    }

    /// Mientras se escribe en el iPhone, el campo muestra solo las cifras y nadie se lo cambia: un campo
    /// al que se le reescribe el texto entre dos teclas a veces se queda con el suyo, y mueve el cursor.
    public static func paraEscribir(_ precio: String) -> String {
        let cifras = precio.filter { $0 != "." }
        return soloCifras(cifras) && conMiles(cifras) == precio ? cifras : precio
    }

    /// Lo que mandó ese campo, con sus puntos. Lo pegado con otra forma queda como viene: «1.5» no es 15.
    public static func alEscribir(_ campo: String) -> String {
        soloCifras(campo) ? conMiles(campo) : campo
    }

    private static func soloCifras(_ texto: String) -> Bool {
        texto.allSatisfy { "0123456789".contains($0) }
    }

    public static func dinero(_ valor: String, moneda: String) -> String {
        (moneda == "CLP" ? "$" : "\(moneda) ") + mostrar(valor)
    }

    public static func esCero(_ valor: String) -> Bool { valor.allSatisfy { $0 == "0" || $0 == "." } }

    private static func separar(_ texto: String, por signo: Character) -> [String] {
        texto.split(separator: signo, omittingEmptySubsequences: false).map(String.init)
    }

    /// «50.000» sí; «50.00», «0.500» y «12.34.567» no.
    private static func sonMiles(_ grupos: [String]) -> Bool {
        (1...3).contains(grupos[0].count) && !grupos[0].hasPrefix("0")
            && grupos.dropFirst().allSatisfy { $0.count == 3 }
    }

    public static func conMiles(_ entero: String) -> String {
        var salida = ""
        for (lugar, cifra) in entero.enumerated() {
            if lugar > 0, (entero.count - lugar) % 3 == 0 { salida.append(".") }
            salida.append(cifra)
        }
        return salida
    }
}

extension String {
    public var sinOrillas: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
