use getfactura_domain::{Ficha, Item};
use rust_decimal::Decimal;
use time::Date;

use crate::Tipo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emisor {
    pub ficha: Ficha,
    /// Códigos de actividad económica del SII. `011101` se escribe `11101`.
    pub actividades: Vec<u32>,
}

/// El número es el del SII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormaDePago {
    Contado = 1,
    Credito = 2,
}

/// Qué hace una nota con el documento que nombra. El número es el del SII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correccion {
    Anula = 1,
    Texto = 2,
    Montos = 3,
}

/// El documento que corrige una nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referencia {
    pub tipo: Tipo,
    pub folio: u32,
    pub fecha: Date,
    pub correccion: Correccion,
    /// Puede ir vacía.
    pub razon: String,
    /// La factura o boleta del comienzo: de ella salen los precios. Es igual a `tipo`,
    /// salvo cuando una nota corrige otra nota.
    pub origen: Tipo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pedido {
    pub tipo: Tipo,
    pub fecha: Date,
    pub emisor: Emisor,
    pub receptor: Option<Ficha>,
    /// Obligatoria en facturas; en lo demás no va.
    pub forma_de_pago: Option<FormaDePago>,
    pub items: Vec<Item>,
    pub descuento_global: Option<Decimal>,
    /// Obligatoria en notas; en lo demás no va.
    pub referencia: Option<Referencia>,
}
