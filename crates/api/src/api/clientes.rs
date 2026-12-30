//! Clientes de una empresa.
use axum::Json;
use axum::extract::State;
use axum::response::Response;
use getfactura_motor::{ClienteVisto, ListaPaginada};
use serde::Deserialize;

use super::acceso::EnEmpresa;
use super::entrada::{Consulta, Nuevo, Recibido};
use super::formas::creado;
use super::{Api, ahora};
use crate::errores::ErrorApi;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Busqueda {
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
    Consulta(Busqueda { buscar, pagina }): Consulta<Busqueda>,
) -> Result<Json<ListaPaginada<ClienteVisto>>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.clientes(&lugar.acceso, &buscar, pagina))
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
            motor.crear_cliente(&lugar.acceso, &nuevo.cuerpo, nuevo.clave(), ahora())
        })
        .await?;
    Ok(creado(nuevo))
}

pub async fn ver(State(api): State<Api>, lugar: EnEmpresa) -> Result<Json<ClienteVisto>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.cliente(&lugar.acceso, &lugar.recurso))
        .await?;
    Ok(Json(visto))
}

pub async fn editar(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<ClienteVisto>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| {
            motor.editar_cliente(&lugar.acceso, &lugar.recurso, &cuerpo, ahora())
        })
        .await?;
    Ok(Json(visto))
}
