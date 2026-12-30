//! Las rutas de `/api/v1`. Sección 8 del contrato.
mod acceso;
mod borradores;
mod clientes;
mod cuentas;
mod documentos;
mod empresas;
mod entrada;
mod formas;
mod planillas;

use std::sync::Arc;

use axum::http::Method as M;
use getfactura_domain::Accion::{Administrar, Editar, Ver};
use getfactura_domain::ErrorValidacion;
use getfactura_motor::{ErrorMotor, Motor};
use getfactura_storage::{Almacen, ErrorAlmacen};
use time::OffsetDateTime;

use crate::claves::Claves;
use crate::errores::ErrorApi;
use crate::servidor;
use acceso::Permiso::{Empresa, Libre, Sesion};
use acceso::Ruta;

/// Lo que comparten todas las rutas.
#[derive(Clone)]
pub struct Api {
    base: Arc<Almacen>,
    motor: Motor,
    claves: Arc<Claves>,
    /// La base es la de prueba: solo ahí existen las rutas de los documentos.
    prueba: bool,
}

impl Api {
    pub fn nueva(base: Arc<Almacen>, prueba: bool) -> Result<Api, String> {
        let claves = Arc::new(Claves::nuevas()?);
        let motor = Motor::nuevo(base.clone());
        Ok(Api {
            base,
            motor,
            claves,
            prueba,
        })
    }

    /// Usa la base fuera de los hilos que atienden la red.
    async fn con_base<T: Send + 'static>(
        &self,
        tarea: impl FnOnce(&Almacen) -> Result<T, ErrorApi> + Send + 'static,
    ) -> Result<T, ErrorApi> {
        let base = self.base.clone();
        tokio::task::spawn_blocking(move || tarea(&base))
            .await
            .map_err(|_| ErrorApi::ERROR_INTERNO)?
    }

    async fn con_motor<T: Send + 'static>(
        &self,
        tarea: impl FnOnce(&Motor) -> Result<T, ErrorMotor> + Send + 'static,
    ) -> Result<T, ErrorApi> {
        let motor = self.motor.clone();
        self.con_base(move |_| Ok(tarea(&motor)?)).await
    }
}

fn ahora() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// Toda ruta dice aquí quién puede usarla: sin permiso no se puede escribir la línea.
fn tabla() -> Vec<Ruta> {
    vec![
        Ruta::nueva(M::GET, "/inicio", Libre, cuentas::ver_inicio),
        Ruta::nueva(M::POST, "/inicio", Libre, cuentas::iniciar),
        Ruta::nueva(M::POST, "/sesion", Libre, cuentas::entrar),
        Ruta::nueva(M::GET, "/sesion", Sesion, cuentas::ver_sesion),
        Ruta::nueva(M::DELETE, "/sesion", Sesion, cuentas::salir),
        Ruta::nueva(M::GET, "/empresas", Sesion, empresas::listar),
        Ruta::nueva(M::POST, "/empresas", Sesion, empresas::crear),
        Ruta::nueva(M::GET, "/empresas/{e}", Empresa(Ver), empresas::ver),
        Ruta::nueva(
            M::PUT,
            "/empresas/{e}",
            Empresa(Administrar),
            empresas::editar,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/miembros",
            Empresa(Administrar),
            cuentas::miembros,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/miembros",
            Empresa(Administrar),
            cuentas::agregar_miembro,
        ),
        Ruta::nueva(
            M::DELETE,
            "/empresas/{e}/miembros/{id}",
            Empresa(Administrar),
            cuentas::quitar_miembro,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/clientes",
            Empresa(Ver),
            clientes::listar,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/clientes",
            Empresa(Editar),
            clientes::crear,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/clientes/{id}",
            Empresa(Ver),
            clientes::ver,
        ),
        Ruta::nueva(
            M::PUT,
            "/empresas/{e}/clientes/{id}",
            Empresa(Editar),
            clientes::editar,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/calculo",
            Empresa(Ver),
            borradores::calcular,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/borradores",
            Empresa(Ver),
            borradores::listar,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/borradores",
            Empresa(Editar),
            borradores::crear,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/borradores/{id}",
            Empresa(Ver),
            borradores::ver,
        ),
        Ruta::nueva(
            M::PUT,
            "/empresas/{e}/borradores/{id}",
            Empresa(Editar),
            borradores::editar,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/borradores/{id}/estado",
            Empresa(Editar),
            borradores::cambiar_estado,
        ),
    ]
}

/// Las de la sección 2 del contrato de la tanda B, y la planilla de ejemplo.
fn tabla_de_planillas() -> Vec<Ruta> {
    vec![
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/planilla/ejemplo",
            Empresa(Editar),
            planillas::ejemplo,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/planilla/revisar",
            Empresa(Editar),
            planillas::revisar,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/planilla",
            Empresa(Editar),
            planillas::crear,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/planillas/{id}/descartar",
            Empresa(Editar),
            planillas::descartar,
        ),
    ]
}

/// Las de la sección 9 del contrato fiscal. Solo con `--prueba`.
fn tabla_de_prueba() -> Vec<Ruta> {
    vec![
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/folios",
            Empresa(Ver),
            documentos::ver_folios,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/folios/prueba",
            Empresa(Administrar),
            documentos::pedir_folios,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/certificado/prueba",
            Empresa(Administrar),
            documentos::crear_certificado,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/emision/reanudar",
            Empresa(Administrar),
            documentos::reanudar,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/actividades",
            Empresa(Ver),
            documentos::ver_actividades,
        ),
        Ruta::nueva(
            M::PUT,
            "/empresas/{e}/actividades",
            Empresa(Administrar),
            documentos::guardar_actividades,
        ),
        Ruta::nueva(
            M::POST,
            "/empresas/{e}/documentos",
            Empresa(Editar),
            documentos::crear,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/documentos",
            Empresa(Ver),
            documentos::listar,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/documentos/{id}",
            Empresa(Ver),
            documentos::ver,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/documentos/{id}/xml",
            Empresa(Ver),
            documentos::xml,
        ),
        Ruta::nueva(
            M::GET,
            "/empresas/{e}/documentos/{id}/pdf",
            Empresa(Ver),
            documentos::pdf,
        ),
    ]
}

pub fn rutas(api: &Api) -> impl Iterator<Item = servidor::Ruta> {
    let de_prueba = api.prueba.then(tabla_de_prueba).into_iter().flatten();
    let todas = tabla()
        .into_iter()
        .chain(tabla_de_planillas())
        .chain(de_prueba);
    todas.map(|ruta| ruta.con_acceso(api))
}

impl From<ErrorMotor> for ErrorApi {
    fn from(error: ErrorMotor) -> ErrorApi {
        if let Some(detalle) = &error.detalle {
            eprintln!("getfactura: {detalle}");
        }
        ErrorApi::del_motor(error)
    }
}

impl From<ErrorValidacion> for ErrorApi {
    fn from(error: ErrorValidacion) -> ErrorApi {
        ErrorMotor::from(error).into()
    }
}

impl From<ErrorAlmacen> for ErrorApi {
    fn from(error: ErrorAlmacen) -> ErrorApi {
        ErrorMotor::from(error).into()
    }
}

#[cfg(test)]
mod pruebas;
