//! Rutas y defensas del servidor. Secciones 5, 7 y 8 del contrato.
use std::future::poll_fn;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::task::Poll;

use axum::body::{Body, Bytes};
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use axum::{Json, Router};
use serde::Serialize;

use crate::errores::ErrorApi;
use crate::pantalla;

pub const CUERPO_MAXIMO: usize = 256 * 1024;
/// Una planilla de 2 MB, en base64 y dentro del JSON.
pub const PLANILLA_MAXIMA: usize = 3 * 1024 * 1024;
/// Las dos rutas que la reciben.
const CON_PLANILLA: [&str; 2] = [
    "/api/v1/empresas/{e}/planilla/revisar",
    "/api/v1/empresas/{e}/planilla",
];

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
                   connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Lo único que `/health` necesita de la base. El error va solo al registro.
pub trait Salud: Send + Sync + 'static {
    fn revisar(&self) -> Result<(), String>;
}

pub type Ruta = (String, MethodRouter);

pub fn rutas(base: Arc<dyn Salud>) -> Vec<Ruta> {
    let mut rutas = vec![("/health".to_string(), get(move || health(base)))];
    rutas.extend(pantalla::rutas());
    rutas
}

/// Une las rutas con las defensas que valen para todas. La última capa es la primera en
/// revisar: encabezados → pánico → Host y Origin → ruta y método → tamaño → la ruta.
pub fn aplicacion(rutas: Vec<Ruta>, puerto: u16) -> Router {
    rutas
        .into_iter()
        .fold(Router::new(), |router, (ruta, metodos)| {
            let con_planilla = CON_PLANILLA.contains(&&*ruta);
            let tope = if con_planilla {
                PLANILLA_MAXIMA
            } else {
                CUERPO_MAXIMO
            };
            let metodos = metodos
                .route_layer(from_fn_with_state(con_planilla, limitar_cuerpo))
                .route_layer(DefaultBodyLimit::max(tope));
            router.route(&ruta, metodos)
        })
        .method_not_allowed_fallback(async || ErrorApi::METODO_NO_PERMITIDO)
        .fallback(async || ErrorApi::RUTA_NO_EXISTE)
        .layer(from_fn_with_state(puerto, revisar_procedencia))
        .layer(from_fn(atrapar_panico))
        .layer(from_fn(poner_encabezados))
}

#[derive(Serialize)]
struct Estado {
    estado: &'static str,
    base: &'static str,
    version: &'static str,
}

async fn health(base: Arc<dyn Salud>) -> Result<Json<Estado>, ErrorApi> {
    match tokio::task::spawn_blocking(move || base.revisar()).await {
        Ok(Ok(())) => Ok(Json(Estado {
            estado: "ok",
            base: "ok",
            version: env!("CARGO_PKG_VERSION"),
        })),
        Ok(Err(causa)) => {
            eprintln!("getfactura: la base no responde bien: {causa}");
            Err(ErrorApi::BASE_NO_DISPONIBLE)
        }
        Err(_) => Err(ErrorApi::ERROR_INTERNO),
    }
}

async fn poner_encabezados(peticion: Request, siguiente: Next) -> Response {
    let es_api = !pantalla::es_de_pantalla(peticion.uri().path());
    let mut respuesta = siguiente.run(peticion).await;
    let encabezados = respuesta.headers_mut();
    for (nombre, valor) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CONTENT_SECURITY_POLICY, CSP),
    ] {
        encabezados.insert(nombre, HeaderValue::from_static(valor));
    }
    if es_api {
        encabezados.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    respuesta
}

/// Un pánico al atender una petición responde 500 en vez de cortar la conexión.
async fn atrapar_panico(peticion: Request, siguiente: Next) -> Response {
    let mut atencion = Box::pin(siguiente.run(peticion));
    poll_fn(move |contexto| {
        catch_unwind(AssertUnwindSafe(|| atencion.as_mut().poll(contexto)))
            .unwrap_or_else(|_| Poll::Ready(ErrorApi::ERROR_INTERNO.into_response()))
    })
    .await
}

/// Defensa contra páginas web ajenas: sección 5 del contrato, puntos 1 a 3.
async fn revisar_procedencia(
    State(puerto): State<u16>,
    peticion: Request,
    siguiente: Next,
) -> Result<Response, ErrorApi> {
    let propios = [format!("127.0.0.1:{puerto}"), format!("localhost:{puerto}")];
    let es_propio = |host: &[u8]| propios.iter().any(|propio| propio.as_bytes() == host);
    let encabezados = peticion.headers();

    if !unico(encabezados, header::HOST).is_some_and(es_propio) {
        return Err(ErrorApi::HOST_NO_PERMITIDO);
    }
    let permitido = if encabezados.contains_key(header::ORIGIN) {
        unico(encabezados, header::ORIGIN)
            .and_then(|origen| origen.strip_prefix(b"http://"))
            .is_some_and(es_propio)
    } else {
        puede_faltar_origin(&peticion)
    };
    if !permitido {
        return Err(ErrorApi::ORIGEN_NO_PERMITIDO);
    }
    Ok(siguiente.run(peticion).await)
}

/// El valor de un encabezado que debe venir una sola vez.
pub fn unico(encabezados: &HeaderMap, nombre: HeaderName) -> Option<&[u8]> {
    let mut valores = encabezados.get_all(nombre).iter();
    match (valores.next(), valores.next()) {
        (Some(valor), None) => Some(valor.as_bytes()),
        _ => None,
    }
}

fn puede_faltar_origin(peticion: &Request) -> bool {
    let es_get = peticion.method() == Method::GET;
    let con_bearer = unico(peticion.headers(), header::AUTHORIZATION)
        .and_then(token_bearer)
        .is_some();
    // Entrar desde otro sistema: lo decide esa ruta después de leer `tipo` en el JSON.
    let es_entrar = peticion.method() == Method::POST && peticion.uri().path() == "/api/v1/sesion";
    es_get || con_bearer || es_entrar
}

/// El token de `Authorization: Bearer <token>`.
pub fn token_bearer(valor: &[u8]) -> Option<&[u8]> {
    let (tipo, token) = valor.split_at_checked(7)?;
    (tipo.eq_ignore_ascii_case(b"Bearer ") && !token.is_empty()).then_some(token)
}

/// Lee el cuerpo antes de atender, para que el tamaño se revise primero, con o sin
/// `Content-Length`. El tope lo pone `DefaultBodyLimit`.
async fn limitar_cuerpo(
    State(con_planilla): State<bool>,
    partes: Parts,
    cuerpo: Result<Bytes, BytesRejection>,
    siguiente: Next,
) -> Result<Response, ErrorApi> {
    let cuerpo = cuerpo.map_err(|error| {
        if con_planilla && error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ErrorApi::PLANILLA_MUY_GRANDE
        } else {
            error_de_cuerpo(error)
        }
    })?;
    let peticion = Request::from_parts(partes, Body::from(cuerpo));
    Ok(siguiente.run(peticion).await)
}

pub fn error_de_cuerpo(error: BytesRejection) -> ErrorApi {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ErrorApi::CUERPO_MUY_GRANDE
    } else {
        ErrorApi::JSON_INVALIDO
    }
}

#[cfg(test)]
mod pruebas;
