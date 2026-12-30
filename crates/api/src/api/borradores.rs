//! Borradores y cálculo.
use axum::Json;
use axum::extract::State;
use axum::response::Response;
use getfactura_motor::{BorradorResumido, BorradorVisto, ListaPaginada, TotalesVistos};
use serde::Deserialize;

use super::acceso::EnEmpresa;
use super::entrada::{Consulta, Nuevo, Recibido};
use super::formas::creado;
use super::{Api, ahora};
use crate::errores::ErrorApi;

pub async fn calcular(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<TotalesVistos>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.calcular(&lugar.acceso, &cuerpo))
        .await?;
    Ok(Json(visto))
}

pub async fn crear(
    State(api): State<Api>,
    lugar: EnEmpresa,
    nuevo: Nuevo,
) -> Result<Response, ErrorApi> {
    let nuevo = api
        .con_motor(move |motor| {
            motor.crear_borrador(&lugar.acceso, &nuevo.cuerpo, nuevo.clave(), ahora())
        })
        .await?;
    Ok(creado(nuevo))
}

pub async fn ver(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<Json<BorradorVisto>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.borrador(&lugar.acceso, &lugar.recurso))
        .await?;
    Ok(Json(visto))
}

pub async fn editar(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<BorradorVisto>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| {
            motor.editar_borrador(&lugar.acceso, &lugar.recurso, &cuerpo, ahora())
        })
        .await?;
    Ok(Json(visto))
}

pub async fn cambiar_estado(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<BorradorVisto>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| {
            motor.cambiar_estado(&lugar.acceso, &lugar.recurso, &cuerpo, ahora())
        })
        .await?;
    Ok(Json(visto))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Busqueda {
    estado: Option<String>,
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
        estado,
        buscar,
        pagina,
    }): Consulta<Busqueda>,
) -> Result<Json<ListaPaginada<BorradorResumido>>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.borradores(&lugar.acceso, estado.as_deref(), &buscar, pagina))
        .await?;
    Ok(Json(visto))
}
