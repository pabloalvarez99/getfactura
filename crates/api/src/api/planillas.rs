//! Cargar una planilla. Contrato de la tanda B, sección 2.
use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use getfactura_motor::{PlanillaDescartada, PlanillaRevisada, ahora_local};

use super::acceso::EnEmpresa;
use super::entrada::{Nuevo, Recibido};
use super::formas::{creado, entregar};
use super::{Api, ahora};
use crate::errores::ErrorApi;

/// Con `rut-inventados: true` si la empresa no tiene clientes.
pub async fn ejemplo(State(api): State<Api>, lugar: EnEmpresa) -> Result<Response, ErrorApi> {
    let ejemplo = api
        .con_motor(move |motor| motor.planilla_de_ejemplo(&lugar.acceso))
        .await?;
    let marca = ejemplo
        .rut_inventados
        .then_some([("rut-inventados", "true")]);
    let archivo = entregar("text/csv; charset=utf-8", ejemplo.archivo);
    Ok((marca, archivo).into_response())
}

pub async fn revisar(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<PlanillaRevisada>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.revisar_planilla(&lugar.acceso, &cuerpo, ahora_local()?))
        .await?;
    Ok(Json(visto))
}

pub async fn crear(
    State(api): State<Api>,
    lugar: EnEmpresa,
    nuevo: Nuevo,
) -> Result<Response, ErrorApi> {
    let creada = api
        .con_motor(move |motor| {
            let ahora = ahora_local()?;
            motor.crear_de_planilla(&lugar.acceso, &nuevo.cuerpo, nuevo.clave(), ahora)
        })
        .await?;
    Ok(creado(creada))
}

pub async fn descartar(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<Json<PlanillaDescartada>, ErrorApi> {
    let hecho = api
        .con_motor(move |motor| motor.descartar_planilla(&lugar.acceso, &lugar.recurso, ahora()))
        .await?;
    Ok(Json(hecho))
}
