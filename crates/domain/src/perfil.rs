use rust_decimal::Decimal;

use crate::{ErrorValidacion, chile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moneda {
    pub codigo: &'static str,
    pub decimales: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReglaImpuesto {
    pub codigo: &'static str,
    pub nombre: &'static str,
    /// `None` = exento.
    pub tasa: Option<Decimal>,
}

/// Cómo se llaman los datos de una ficha en el país, con artículo: «el giro».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nombres {
    pub identificador: &'static str,
    pub nombre: &'static str,
    pub actividad: &'static str,
    pub localidad: &'static str,
}

/// Lo que cambia de un país a otro.
#[derive(Debug, Clone, Copy)]
pub struct Perfil {
    pub pais: &'static str,
    pub nombres: Nombres,
    pub moneda: Moneda,
    /// El primero con tasa es el general.
    pub impuestos: &'static [ReglaImpuesto],
    /// Devuelve la forma en que se guarda.
    pub validar_identificador: fn(&str) -> Result<String, ErrorValidacion>,
}

/// Perfil de un país, por su código de dos letras.
pub fn perfil(pais: &str) -> Result<&'static Perfil, ErrorValidacion> {
    match pais {
        "CL" => Ok(&chile::PERFIL),
        _ => Err(ErrorValidacion::nuevo(
            "pais_no_soportado",
            "Ese país todavía no está disponible.",
        )),
    }
}
