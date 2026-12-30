//! Reglas de factura. Sin red, base ni reloj. Contrato: docs/contrato.md

mod calculo;
mod chile;
mod contenido;
mod cuenta;
mod decimales;
pub mod envio;
mod error;
mod estado;
mod ficha;
mod perfil;
pub mod planilla;
mod precio;
mod rol;
mod texto;

pub use calculo::{ImpuestoCalculado, Linea, Totales, calcular};
pub use contenido::{Contenido, Descuento, Faltante, Item, faltantes};
pub use cuenta::{validar_clave, validar_usuario};
pub use decimales::{escribir_decimal, leer_decimal, redondear};
pub use error::ErrorValidacion;
pub use estado::Estado;
pub use ficha::Ficha;
pub use perfil::{Moneda, Nombres, Perfil, ReglaImpuesto, perfil};
pub use precio::{NetoDePrecio, OpcionDePrecio, quitar_impuesto};
pub use rol::{Accion, Rol};
