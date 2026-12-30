import Testing

@testable import Ventana

@MainActor
extension EstadoEditor {
    func escribir(_ lugar: Int, _ campo: Campo, _ texto: String) {
        escribir(Lugar(linea: lineas[lugar].id, campo: campo), texto)
    }
    func error(_ lugar: Int, _ campo: Campo) -> String? {
        errores[Lugar(linea: lineas[lugar].id, campo: campo)]
    }
}

extension Trait where Self == TimeLimitTrait {
    /// Una prueba pegada en otra cosa queda nombrada en la salida.
    static var conTope: Self { .timeLimit(.minutes(3)) }
}
