import Foundation

/// Las mismas reglas de `crates/api/ui/formato.js`. Si es válido lo decide el motor.
public enum Rut {
    public static func mostrar(_ rut: String) -> String {
        let partes = rut.split(separator: "-", omittingEmptySubsequences: false)
        guard partes.count == 2 else { return rut }
        return "\(Numero.conMiles(String(partes[0])))-\(partes[1])"
    }

    /// Pone los puntos y el guion que falten. Lo dudoso queda como se escribió: sin guion, solo se
    /// ordena con 8 cifras y el dígito, o con 7 y una K, que solo puede ser el dígito. Si no, no se
    /// sabe si lo olvidaron, y saldría el RUT de otra persona.
    public static func ordenar(_ texto: String) -> String {
        let junto = texto.filter { !$0.isWhitespace }.uppercased()
        let conGuion = /([1-9][0-9]{0,7}|[1-9][0-9]{0,2}(?:\.[0-9]{3}){1,2})-([0-9K])/
        let sinGuion = /([1-9][0-9]{7}|[1-9][0-9]\.[0-9]{3}\.[0-9]{3})([0-9K])/
        let conK = /([1-9][0-9]{6}|[1-9]\.[0-9]{3}\.[0-9]{3})(K)/
        guard
            let partes = junto.wholeMatch(of: conGuion) ?? junto.wholeMatch(of: sinGuion)
                ?? junto.wholeMatch(of: conK)
        else { return texto }
        return mostrar("\(partes.1.filter { $0 != "." })-\(partes.2)")
    }

    /// `nil` si se puede mandar al motor.
    public static func problema(_ texto: String) -> String? {
        if texto.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Falta el RUT." }
        if texto.wholeMatch(of: /[0-9.\s]+[kK]?\s*/) != nil {
            return "Escribe el RUT con guion y su último dígito. Ejemplo: 11.111.111-1"
        }
        return nil
    }
}

/// Fechas de calendario, como las pide el motor: «2026-12-24».
public enum Fecha {
    private static let calendario = Calendar(identifier: .gregorian)

    public static func hoy() -> String { texto(.now) }

    public static func texto(_ fecha: Date) -> String {
        let partes = calendario.dateComponents([.year, .month, .day], from: fecha)
        return String(format: "%04d-%02d-%02d", partes.year ?? 0, partes.month ?? 0, partes.day ?? 0)
    }

    /// Al mediodía: un cambio de hora no la corre de día.
    public static func leer(_ texto: String) -> Date? {
        let partes = texto.split(separator: "-").compactMap { Int($0) }
        guard partes.count == 3 else { return nil }
        return calendario.date(
            from: DateComponents(year: partes[0], month: partes[1], day: partes[2], hour: 12))
    }

    public static func instante(_ texto: String) -> Date? { try? Date(texto, strategy: .iso8601) }

    /// Un instante del motor, en la hora de este equipo.
    public static func conHora(_ texto: String) -> String? {
        guard let cuando = instante(texto) else { return nil }
        let partes = calendario.dateComponents([.hour, .minute], from: cuando)
        return mostrar(self.texto(cuando))
            + String(format: ", a las %02d:%02d", partes.hour ?? 0, partes.minute ?? 0)
    }

    public static func mostrar(_ texto: String) -> String {
        texto.split(separator: "-").reversed().joined(separator: "-")
    }
}
