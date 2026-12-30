//! El único lugar que decide sesión, pertenencia y rol. Sección 5 del contrato.
use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{FromRequestParts, RawPathParams, Request, State};
use axum::handler::Handler;
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::Response;
use axum::routing::{MethodFilter, MethodRouter, on};
use getfactura_domain::Accion;
use getfactura_motor::Acceso;
use getfactura_storage::{Sesion, TipoSesion};
use sha2::{Digest, Sha256};

use super::{Api, ahora};
use crate::errores::{ErrorApi, decir_si_quedo_guardado};
use crate::servidor;

/// El navegador comparte las cookies entre puertos: con el mismo nombre, entrar a la base de prueba
/// cerraría la sesión de la otra.
pub fn cookie(api: &Api) -> &'static str {
    if api.prueba {
        "getfactura_prueba_sesion"
    } else {
        "getfactura_sesion"
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Permiso {
    Libre,
    Sesion,
    /// La ruta lleva `{e}` y la cuenta debe poder hacer esto en esa empresa.
    Empresa(Accion),
}

pub struct Ruta {
    #[cfg(test)]
    pub metodo: Method,
    pub camino: &'static str,
    pub permiso: Permiso,
    escribe: bool,
    atencion: MethodRouter<Api>,
}

impl Ruta {
    pub fn nueva<T: 'static>(
        metodo: Method,
        camino: &'static str,
        permiso: Permiso,
        atender: impl Handler<T, Api>,
    ) -> Ruta {
        // Calcular y revisar una planilla llegan por POST, pero no cambian nada.
        let solo_mira = ["/calculo", "/planilla/revisar"].map(|fin| camino.ends_with(fin));
        let escribe = metodo != Method::GET && solo_mira == [false, false];
        let filtro = MethodFilter::try_from(metodo.clone()).expect("método de la tabla");
        Ruta {
            #[cfg(test)]
            metodo,
            camino,
            permiso,
            escribe,
            atencion: on(filtro, atender),
        }
    }

    /// La única salida hacia el servidor: siempre con la revisión puesta.
    pub fn con_acceso(self, api: &Api) -> servidor::Ruta {
        let revision = from_fn_with_state((api.clone(), self.permiso), revisar_acceso);
        let mut atencion = self.atencion.route_layer(revision);
        if self.escribe {
            atencion = atencion.route_layer(from_fn(decir_si_quedo_guardado));
        }
        (
            format!("/api/v1{}", self.camino),
            atencion.with_state(api.clone()),
        )
    }
}

/// Quién pide. Solo existe si la sesión vale.
#[derive(Clone)]
pub struct Quien {
    pub sesion: Sesion,
    pub token_hash: [u8; 32],
}

/// La empresa de la ruta. Solo existe si quien pide pertenece y su rol alcanza.
#[derive(Clone)]
pub struct EnEmpresa {
    pub acceso: Acceso,
    pub empresa: String,
    /// El `{id}` de la ruta, o vacío si no lleva.
    pub recurso: String,
}

async fn revisar_acceso(
    State((api, permiso)): State<(Api, Permiso)>,
    parametros: Result<RawPathParams, RawPathParamsRejection>,
    mut peticion: Request,
    siguiente: Next,
) -> Result<Response, ErrorApi> {
    if permiso == Permiso::Libre {
        return Ok(siguiente.run(peticion).await);
    }
    let quien = buscar_sesion(&api, peticion.headers()).await?;
    if let Permiso::Empresa(accion) = permiso {
        let parametros = parametros.map_err(|_| ErrorApi::NO_ENCONTRADO)?;
        let leer = |nombre| {
            let mut todos = parametros.iter();
            todos.find_map(|(n, valor)| (n == nombre).then(|| valor.to_string()))
        };
        let empresa = leer("e").ok_or(ErrorApi::NO_ENCONTRADO)?;
        let recurso = leer("id").unwrap_or_default();
        let (usuario, buscada) = (quien.sesion.usuario.id.clone(), empresa.clone());
        let acceso = api
            .con_motor(move |motor| motor.acceso(&usuario, &buscada, accion))
            .await?;
        peticion.extensions_mut().insert(EnEmpresa {
            acceso,
            empresa,
            recurso,
        });
    }
    peticion.extensions_mut().insert(quien);
    Ok(siguiente.run(peticion).await)
}

async fn buscar_sesion(api: &Api, encabezados: &HeaderMap) -> Result<Quien, ErrorApi> {
    let (token, tipo) = credencial(encabezados, cookie(api)).ok_or(ErrorApi::SESION_REQUERIDA)?;
    let token_hash = hash_de_token(token);
    let sesion = api
        .con_base(move |base| Ok(base.sesion(token_hash, ahora())?))
        .await?
        // Cada token sirve solo por su vía.
        .filter(|sesion| sesion.tipo == tipo)
        .ok_or(ErrorApi::SESION_REQUERIDA)?;
    Ok(Quien { sesion, token_hash })
}

/// Si viene `Authorization`, la cookie no cuenta aunque el token sea malo.
fn credencial<'a>(encabezados: &'a HeaderMap, cookie: &str) -> Option<(&'a str, TipoSesion)> {
    if encabezados.contains_key(header::AUTHORIZATION) {
        let valor = servidor::unico(encabezados, header::AUTHORIZATION)?;
        let token = std::str::from_utf8(servidor::token_bearer(valor)?).ok()?;
        return Some((token, TipoSesion::Api));
    }
    let galletas = encabezados.get_all(header::COOKIE).iter();
    galletas
        .filter_map(|valor| valor.to_str().ok())
        .flat_map(|valor| valor.split(';'))
        .filter_map(|par| par.trim().split_once('='))
        .find(|(nombre, _)| *nombre == cookie)
        .map(|(_, token)| (token, TipoSesion::Pantalla))
}

/// En la base va solo esto, nunca el token.
pub fn hash_de_token(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Una ruta sin permiso no tiene de dónde sacar estos datos.
fn dejado_por_la_revision<T: Clone + Send + Sync + 'static>(partes: &Parts) -> Result<T, ErrorApi> {
    let dato = partes.extensions.get().cloned();
    dato.ok_or(ErrorApi::ERROR_INTERNO)
}

impl<S: Sync> FromRequestParts<S> for Quien {
    type Rejection = ErrorApi;

    async fn from_request_parts(partes: &mut Parts, _: &S) -> Result<Self, ErrorApi> {
        dejado_por_la_revision(partes)
    }
}

impl<S: Sync> FromRequestParts<S> for EnEmpresa {
    type Rejection = ErrorApi;

    async fn from_request_parts(partes: &mut Parts, _: &S) -> Result<Self, ErrorApi> {
        dejado_por_la_revision(partes)
    }
}
