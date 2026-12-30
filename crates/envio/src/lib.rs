//! El envío de documentos y la lectura de respuestas. Solo habla con este mismo equipo.
//! Manda `docs/contrato-envio.md`.

mod destino;
mod hechos;
mod http;
mod mensajes;
pub mod respuestas;
mod xml;

pub use destino::Destino;
pub use hechos::al_preguntar;
pub use http::{Falla, Motivo, Pedido, pedir};
pub use mensajes::{Enviado, Servidor, SinRespuesta, SinSaber};
