import Testing

extension Trait where Self == TimeLimitTrait {
    /// Una prueba pegada en otra cosa queda nombrada en la salida.
    static var conTope: Self { .timeLimit(.minutes(3)) }
}
