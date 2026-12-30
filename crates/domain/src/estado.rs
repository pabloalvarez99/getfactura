use crate::ErrorValidacion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    Borrador,
    Completo,
    Descartado,
}

impl Estado {
    pub fn como_texto(self) -> &'static str {
        match self {
            Estado::Borrador => "borrador",
            Estado::Completo => "completo",
            Estado::Descartado => "descartado",
        }
    }

    pub fn desde_texto(texto: &str) -> Option<Estado> {
        match texto {
            "borrador" => Some(Estado::Borrador),
            "completo" => Some(Estado::Completo),
            "descartado" => Some(Estado::Descartado),
            _ => None,
        }
    }

    /// Que no haya faltantes al pasar a `Completo` lo revisa quien llama, con `faltantes`.
    pub fn pasar_a(self, nuevo: Estado) -> Result<Estado, ErrorValidacion> {
        match (self, nuevo) {
            (Estado::Borrador, Estado::Completo | Estado::Descartado)
            | (Estado::Completo, Estado::Borrador | Estado::Descartado) => Ok(nuevo),
            _ => Err(ErrorValidacion::nuevo(
                "transicion_no_permitida",
                "Ese cambio de estado no se puede hacer.",
            )),
        }
    }
}
