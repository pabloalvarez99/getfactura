/// Lo que falla al leer llaves o al firmar. Nunca lleva datos de una llave.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorFiscal {
    #[error("El código de folios no sirve: {0}.")]
    Caf(&'static str),
    #[error("El certificado no sirve: {0}.")]
    Certificado(&'static str),
    #[error("La fecha {0}.")]
    Fecha(&'static str),
    #[error("El documento no sirve: {0}.")]
    Documento(&'static str),
    #[error("Hay letras que no se pueden usar en un documento tributario.")]
    Letras,
    #[error("La semilla del servidor no es un número.")]
    Semilla,
    #[error("La llave no sirve o no se pudo usar.")]
    Llave,
}
