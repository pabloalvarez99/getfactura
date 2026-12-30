//! Los JSON que son solo de la API: cuentas y respuestas.
use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use getfactura_motor::{Archivo, Creado};
use getfactura_storage::Usuario;
use serde::Serialize;

#[derive(Serialize)]
pub struct UsuarioVisto {
    id: String,
    nombre: String,
}

impl From<Usuario> for UsuarioVisto {
    fn from(usuario: Usuario) -> Self {
        UsuarioVisto {
            id: usuario.id,
            nombre: usuario.nombre,
        }
    }
}

/// 201, con la marca de repetición si no se creó nada nuevo.
pub fn creado(nuevo: Creado<impl Serialize>) -> Response {
    let marca = nuevo.repetido.then_some([("idempotency-replayed", "true")]);
    (StatusCode::CREATED, marca, Json(nuevo.valor)).into_response()
}

/// El nombre lo arma el motor, solo con letras, cifras y guiones.
pub fn entregar(tipo: &'static str, archivo: Archivo) -> Response {
    let nombre = format!("attachment; filename=\"{}\"", archivo.nombre);
    let encabezados = [
        (header::CONTENT_TYPE, tipo.to_string()),
        (header::CONTENT_DISPOSITION, nombre),
    ];
    (encabezados, archivo.contenido).into_response()
}
