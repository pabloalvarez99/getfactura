/// Dato rechazado: código de la sección 7 del contrato y mensaje para el comerciante.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{mensaje}")]
pub struct ErrorValidacion {
    pub codigo: &'static str,
    pub mensaje: String,
}

impl ErrorValidacion {
    pub(crate) fn nuevo(codigo: &'static str, mensaje: impl Into<String>) -> Self {
        ErrorValidacion {
            codigo,
            mensaje: mensaje.into(),
        }
    }
}
