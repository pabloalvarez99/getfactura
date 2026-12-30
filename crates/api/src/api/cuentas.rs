//! Primer uso, sesiones y miembros.
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use getfactura_domain::{ErrorValidacion, Rol, validar_clave, validar_usuario};
use getfactura_motor::{EmpresaResumida, Lista, instante, presente};
use getfactura_storage::{TipoSesion, Usuario};
use serde::{Deserialize, Serialize};

use super::acceso::{EnEmpresa, Quien, cookie, hash_de_token};
use super::entrada::Cuerpo;
use super::formas::UsuarioVisto;
use super::{Api, ahora};
use crate::errores::ErrorApi;

const DOCE_HORAS: i64 = 12 * 60 * 60;
const TREINTA_DIAS: i64 = 30 * 24 * 60 * 60;

#[derive(Serialize)]
pub struct Inicio {
    configurado: bool,
}

pub async fn ver_inicio(State(api): State<Api>) -> Result<Json<Inicio>, ErrorApi> {
    let configurado = api.con_base(|base| Ok(base.hay_usuarios()?)).await?;
    Ok(Json(Inicio { configurado }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cuenta {
    usuario: String,
    clave: String,
}

pub async fn iniciar(
    State(api): State<Api>,
    Cuerpo(cuenta): Cuerpo<Cuenta>,
) -> Result<Response, ErrorApi> {
    validar_usuario(&cuenta.usuario)?;
    validar_clave(&cuenta.clave)?;
    // Ya configurado se responde sin gastar un cálculo. Quien decide es la base, al crear.
    if api.con_base(|base| Ok(base.hay_usuarios()?)).await? {
        return Err(getfactura_storage::ErrorAlmacen::YaConfigurado.into());
    }
    let hash = api.claves.cifrar(cuenta.clave).await?;
    let usuario = api
        .con_base(move |base| Ok(base.crear_primer_usuario(&cuenta.usuario, &hash, ahora())?))
        .await?;
    let sesion = abrir_sesion(&api, usuario, TipoSesion::Pantalla).await?;
    Ok((StatusCode::CREATED, sesion).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entrada {
    usuario: String,
    clave: String,
    #[serde(default)]
    tipo: Tipo,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Tipo {
    #[default]
    Pantalla,
    Api,
}

pub async fn entrar(
    State(api): State<Api>,
    encabezados: HeaderMap,
    Cuerpo(entrada): Cuerpo<Entrada>,
) -> Result<Response, ErrorApi> {
    // Es la única ruta a la que el servidor deja llegar sin `Origin`.
    if entrada.tipo == Tipo::Pantalla && !encabezados.contains_key(header::ORIGIN) {
        return Err(ErrorApi::ORIGEN_NO_PERMITIDO);
    }
    // Con esa forma no hay cuenta posible: el mismo error, y nada que contar.
    validar_usuario(&entrada.usuario).map_err(|_| ErrorApi::CREDENCIALES_INVALIDAS)?;
    let usuario = api
        .claves
        .clone()
        .comprobar(api.base.clone(), entrada.usuario, entrada.clave)
        .await?;
    let tipo = match entrada.tipo {
        Tipo::Pantalla => TipoSesion::Pantalla,
        Tipo::Api => TipoSesion::Api,
    };
    abrir_sesion(&api, usuario, tipo).await
}

#[derive(Serialize)]
struct SesionAbierta {
    usuario: UsuarioVisto,
    vence_en: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
}

async fn abrir_sesion(api: &Api, usuario: Usuario, tipo: TipoSesion) -> Result<Response, ErrorApi> {
    let token = token_nuevo()?;
    let dura = match tipo {
        TipoSesion::Pantalla => DOCE_HORAS,
        TipoSesion::Api => TREINTA_DIAS,
    };
    let (ahora, token_hash, id) = (ahora(), hash_de_token(&token), usuario.id.clone());
    let vence = ahora + dura;
    api.con_base(move |base| Ok(base.crear_sesion(&id, tipo, token_hash, ahora, vence)?))
        .await?;
    let mut sesion = SesionAbierta {
        usuario: usuario.into(),
        vence_en: instante(vence)?,
        token: None,
    };
    Ok(match tipo {
        TipoSesion::Pantalla => (galleta(api, &token, dura), Json(sesion)).into_response(),
        TipoSesion::Api => {
            sesion.token = Some(token);
            Json(sesion).into_response()
        }
    })
}

/// 32 bytes al azar, en hexadecimal.
fn token_nuevo() -> Result<String, ErrorApi> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| {
        eprintln!("getfactura: no hay azar seguro: {error}");
        ErrorApi::ERROR_INTERNO
    })?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn galleta(api: &Api, token: &str, dura: i64) -> [(header::HeaderName, String); 1] {
    let cookie = cookie(api);
    let valor = format!("{cookie}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={dura}");
    [(header::SET_COOKIE, valor)]
}

#[derive(Serialize)]
pub struct SesionVista {
    usuario: UsuarioVisto,
    vence_en: String,
    empresas: Vec<EmpresaResumida>,
}

pub async fn ver_sesion(
    State(api): State<Api>,
    Quien { sesion, .. }: Quien,
) -> Result<Json<SesionVista>, ErrorApi> {
    let id = sesion.usuario.id.clone();
    let empresas = api.con_motor(move |motor| motor.empresas(&id)).await?;
    Ok(Json(SesionVista {
        usuario: sesion.usuario.into(),
        vence_en: instante(sesion.vence_en)?,
        empresas: empresas.datos,
    }))
}

pub async fn salir(State(api): State<Api>, quien: Quien) -> Result<Response, ErrorApi> {
    api.con_base(move |base| Ok(base.cerrar_sesion(quien.token_hash)?))
        .await?;
    Ok((StatusCode::NO_CONTENT, galleta(&api, "", 0)).into_response())
}

#[derive(Serialize)]
pub struct Miembro {
    usuario: UsuarioVisto,
    rol: &'static str,
}

impl From<(Usuario, Rol)> for Miembro {
    fn from((usuario, rol): (Usuario, Rol)) -> Self {
        Miembro {
            usuario: usuario.into(),
            rol: rol.como_texto(),
        }
    }
}

pub async fn miembros(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<Json<Lista<Miembro>>, ErrorApi> {
    let miembros = api
        .con_base(move |base| Ok(base.miembros(&lugar.empresa)?))
        .await?;
    let datos = miembros.into_iter().map(Miembro::from).collect();
    Ok(Json(Lista { datos }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MiembroNuevo {
    usuario: String,
    /// `null` suma una cuenta que ya existe.
    #[serde(deserialize_with = "presente")]
    clave: Option<String>,
    rol: String,
}

pub async fn agregar_miembro(
    State(api): State<Api>,
    lugar: EnEmpresa,
    Cuerpo(nuevo): Cuerpo<MiembroNuevo>,
) -> Result<Response, ErrorApi> {
    validar_usuario(&nuevo.usuario)?;
    if let Some(clave) = &nuevo.clave {
        validar_clave(clave)?;
    }
    let rol = Rol::desde_texto(&nuevo.rol).ok_or_else(|| ErrorValidacion {
        codigo: "rol_invalido",
        mensaje: "El rol debe ser dueno, editor o lector.".to_string(),
    })?;
    let hash = match nuevo.clave {
        Some(clave) => Some(api.claves.cifrar(clave).await?),
        None => None,
    };
    let usuario = api
        .con_base(move |base| {
            let (empresa, hash) = (&lugar.empresa, hash.as_deref());
            Ok(base.agregar_miembro(empresa, &nuevo.usuario, hash, rol, ahora())?)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(Miembro::from((usuario, rol)))).into_response())
}

pub async fn quitar_miembro(
    State(api): State<Api>,
    lugar: EnEmpresa,
) -> Result<StatusCode, ErrorApi> {
    api.con_base(move |base| Ok(base.quitar_miembro(&lugar.empresa, &lugar.recurso)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
