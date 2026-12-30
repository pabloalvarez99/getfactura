//! Documentos tributarios de prueba. Lo que manda: `docs/contrato-fiscal.md`.
//! Sin disco, red, reloj ni azar propio.

mod caf;
mod certificado;
mod documento;
mod error;
mod firmar;
mod hoja;
mod llave;
mod montos;
mod patrones;
mod pdf;
mod pdf417;
mod pedido;
mod preparar;
pub mod prueba;
mod sobre;
mod texto;
mod timbre;
mod tipo;
mod xml;

pub use caf::{AutoridadPublica, Caf};
pub use certificado::Certificado;
pub use error::ErrorFiscal;
pub use firmar::{Firmado, firmar, firmar_semilla};
pub use montos::Montos;
pub use pdf::{Copia, Hoja, pdf};
pub use pedido::{Correccion, Emisor, FormaDePago, Pedido, Referencia};
pub use preparar::{Preparado, preparar};
pub use rsa::rand_core;
pub use sobre::{Enviable, sobre};
pub use tipo::Tipo;
pub use xml::{a_base64, desde_base64};
pub use zeroize::Zeroizing;
