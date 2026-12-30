//! Lo que llega por HTTP. El JSON y la clave de repetición los revisa el motor.
use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Query, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use getfactura_motor::{Clave, leer_json};
use serde::de::DeserializeOwned;

use crate::errores::ErrorApi;
use crate::servidor::error_de_cuerpo;

/// El JSON de una cuenta, ya con la estructura correcta.
pub struct Cuerpo<T>(pub T);

/// Un cuerpo que dice ser JSON, tal como llegó.
pub struct Recibido(pub Bytes);

/// Una petición que crea algo, tal como llegó.
pub struct Nuevo {
    pub cuerpo: Bytes,
    ruta: String,
    clave: Option<String>,
}

impl Nuevo {
    pub fn clave(&self) -> Clave<'_> {
        Clave {
            ruta: &self.ruta,
            clave: self.clave.as_deref(),
        }
    }
}

pub struct Consulta<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Cuerpo<T> {
    type Rejection = ErrorApi;

    async fn from_request(peticion: Request, estado: &S) -> Result<Self, ErrorApi> {
        let cuerpo = recibir(peticion, estado).await?;
        Ok(Cuerpo(leer_json(&cuerpo)?))
    }
}

impl<S: Send + Sync> FromRequest<S> for Recibido {
    type Rejection = ErrorApi;

    async fn from_request(peticion: Request, estado: &S) -> Result<Self, ErrorApi> {
        recibir(peticion, estado).await.map(Recibido)
    }
}

impl<S: Send + Sync> FromRequest<S> for Nuevo {
    type Rejection = ErrorApi;

    async fn from_request(peticion: Request, estado: &S) -> Result<Self, ErrorApi> {
        let clave = clave_de_repeticion(peticion.headers());
        let ruta = peticion.uri().path().to_string();
        let cuerpo = recibir(peticion, estado).await?;
        Ok(Nuevo {
            cuerpo,
            ruta,
            clave,
        })
    }
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for Consulta<T> {
    type Rejection = ErrorApi;

    async fn from_request_parts(partes: &mut Parts, estado: &S) -> Result<Self, ErrorApi> {
        let consulta = Query::from_request_parts(partes, estado).await;
        let Query(consulta) = consulta.map_err(|_| ErrorApi::CONSULTA_INVALIDA)?;
        Ok(Consulta(consulta))
    }
}

async fn recibir<S: Send + Sync>(peticion: Request, estado: &S) -> Result<Bytes, ErrorApi> {
    if !es_json(peticion.headers()) {
        return Err(ErrorApi::TIPO_NO_SOPORTADO);
    }
    let cuerpo = Bytes::from_request(peticion, estado).await;
    cuerpo.map_err(error_de_cuerpo)
}

fn es_json(encabezados: &HeaderMap) -> bool {
    encabezados
        .get(header::CONTENT_TYPE)
        .and_then(|tipo| tipo.to_str().ok())
        .and_then(|tipo| tipo.split(';').next())
        .is_some_and(|tipo| tipo.trim().eq_ignore_ascii_case("application/json"))
}

/// Repetida o con letras raras queda vacía, que nunca vale: así el motor revisa antes el JSON.
fn clave_de_repeticion(encabezados: &HeaderMap) -> Option<String> {
    let mut claves = encabezados.get_all("idempotency-key").iter();
    let clave = claves.next()?.to_str().unwrap_or_default();
    let clave = if claves.next().is_none() { clave } else { "" };
    Some(clave.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn tipo_de_contenido() {
        let con = |tipo: &str| {
            let mut encabezados = HeaderMap::new();
            encabezados.insert(header::CONTENT_TYPE, tipo.parse().expect("tipo"));
            es_json(&encabezados)
        };
        assert!(con("application/json"));
        assert!(con("Application/JSON; charset=utf-8"));
        assert!(!con("text/plain"));
        assert!(!con("application/jsonx"));
        assert!(!con("text/plain; application/json"));
        assert!(!es_json(&HeaderMap::new()));
    }
}
