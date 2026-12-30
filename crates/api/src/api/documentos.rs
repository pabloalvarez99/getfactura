//! Los documentos de prueba y lo que necesitan. Contrato fiscal, sección 9.
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use getfactura_motor::{
    Actividades, DocumentoVisto, FoliosVistos, ListaPaginada, RangoVisto, Reanudacion, ahora_local,
};
use serde::Deserialize;

use super::Api;
use super::acceso::EnEmpresa;
use super::entrada::{Consulta, Nuevo, Recibido};
use super::formas::{creado, entregar};
use crate::errores::ErrorApi;

pub async fn ver_actividades(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<Json<Actividades>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.actividades(&lugar.acceso))
        .await?;
    Ok(Json(visto))
}

pub async fn guardar_actividades(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<Actividades>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.guardar_actividades(&lugar.acceso, &cuerpo))
        .await?;
    Ok(Json(visto))
}

pub async fn ver_folios(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<Json<FoliosVistos>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.folios(&lugar.acceso))
        .await?;
    Ok(Json(visto))
}

pub async fn pedir_folios(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<(StatusCode, Json<RangoVisto>), ErrorApi> {
    let rango = api
        .con_motor(move |motor| motor.pedir_folios(&lugar.acceso, &cuerpo, ahora_local()?))
        .await?;
    Ok((StatusCode::CREATED, Json(rango)))
}

pub async fn crear_certificado(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<StatusCode, ErrorApi> {
    api.con_motor(move |motor| motor.crear_certificado(&lugar.acceso, ahora_local()?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn reanudar(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<Reanudacion>, ErrorApi> {
    let hecho = api
        .con_motor(move |motor| motor.reanudar(&lugar.acceso, &cuerpo, ahora_local()?))
        .await?;
    Ok(Json(hecho))
}

pub async fn crear(
    State(api): State<Api>,
    lugar: EnEmpresa,
    nuevo: Nuevo,
) -> Result<Response, ErrorApi> {
    let nuevo = api
        .con_motor(move |motor| {
            motor.emitir(&lugar.acceso, &nuevo.cuerpo, nuevo.clave(), ahora_local)
        })
        .await?;
    Ok(creado(nuevo))
}

pub async fn ver(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<Json<DocumentoVisto>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.documento(&lugar.acceso, &lugar.recurso))
        .await?;
    Ok(Json(visto))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Busqueda {
    tipo: Option<u32>,
    #[serde(default)]
    buscar: String,
    #[serde(default = "primera")]
    pagina: u32,
}

fn primera() -> u32 {
    1
}

pub async fn listar(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Consulta(Busqueda {
        tipo,
        buscar,
        pagina,
    }): Consulta<Busqueda>,
) -> Result<Json<ListaPaginada<DocumentoVisto>>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.documentos(&lugar.acceso, tipo, &buscar, pagina))
        .await?;
    Ok(Json(visto))
}

pub async fn xml(State(api): State<Api>, lugar: EnEmpresa) -> Result<Response, ErrorApi> {
    let archivo = api
        .con_motor(move |motor| motor.documento_xml(&lugar.acceso, &lugar.recurso))
        .await?;
    Ok(entregar("application/xml; charset=ISO-8859-1", archivo))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Impresion {
    hoja: Option<String>,
    copia: Option<String>,
}

pub async fn pdf(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Consulta(Impresion { hoja, copia }): Consulta<Impresion>,
) -> Result<Response, ErrorApi> {
    let archivo = api
        .con_motor(move |motor| {
            let (hoja, copia) = (hoja.as_deref(), copia.as_deref());
            motor.documento_pdf(&lugar.acceso, &lugar.recurso, hoja, copia)
        })
        .await?;
    Ok(entregar("application/pdf", archivo))
}
