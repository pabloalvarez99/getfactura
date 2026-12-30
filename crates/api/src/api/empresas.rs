//! Empresas.
use axum::Json;
use axum::extract::State;
use axum::response::Response;
use getfactura_motor::{EmpresaResumida, EmpresaVista, Lista};

use super::acceso::{EnEmpresa, Quien};
use super::entrada::{Nuevo, Recibido};
use super::formas::creado;
use super::{Api, ahora};
use crate::errores::ErrorApi;

pub async fn listar(
    State(api): State<Api>,
    Quien { sesion, .. }: Quien,
) -> Result<Json<Lista<EmpresaResumida>>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.empresas(&sesion.usuario.id))
        .await?;
    Ok(Json(visto))
}

pub async fn crear(
    State(api): State<Api>,
    Quien { sesion, .. }: Quien,
    nuevo: Nuevo,
) -> Result<Response, ErrorApi> {
    let nuevo = api
        .con_motor(move |motor| {
            motor.crear_empresa(&sesion.usuario.id, &nuevo.cuerpo, nuevo.clave(), ahora())
        })
        .await?;
    Ok(creado(nuevo))
}

pub async fn ver(State(api): State<Api>, lugar: EnEmpresa) -> Result<Json<EmpresaVista>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.empresa(&lugar.acceso))
        .await?;
    Ok(Json(visto))
}

pub async fn editar(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Recibido(cuerpo): Recibido,
) -> Result<Json<EmpresaVista>, ErrorApi> {
    let visto = api
        .con_motor(move |motor| motor.editar_empresa(&lugar.acceso, &cuerpo, ahora()))
        .await?;
    Ok(Json(visto))
}
