//! Lo que hace getfactura, sin servidor. Contrato: docs/contrato.md, sección 11.
//!
//! Recibe el JSON de la sección 8 y devuelve las mismas formas. No sabe de HTTP.
mod actividades;
mod borradores;
mod clientes;
mod documentos;
mod empresas;
mod entrada;
mod error;
mod folios;
mod formas;
mod inicial;
mod planillas;
mod respaldo;

use std::sync::Arc;

use getfactura_domain::{Accion, Perfil, Rol, perfil};
use getfactura_storage::Almacen;

pub use actividades::Actividades;
pub use borradores::{BorradorResumido, BorradorVisto, ContenidoVisto, NetoVisto, TotalesVistos};
pub use documentos::{Archivo, DocumentoVisto};
pub use entrada::{Clave, leer_json, presente};
pub use error::{ErrorMotor, avisos};
pub use folios::{
    FolioConocido, FolioDicho, FoliosVistos, PausaVista, RangoVisto, Reanudacion, Salto,
    aviso_de_huso, leer_reanudacion,
};
pub use formas::{ClienteVisto, EmpresaResumida, EmpresaVista, Lista, ListaPaginada, instante};
pub use getfactura_fiscal::{Tipo, a_base64};
pub use getfactura_storage::{Creado, Usuario, ahora_local};
pub use inicial::{BorradorInicial, Empezado};
pub use planillas::{PlanillaCargada, PlanillaDeEjemplo, PlanillaDescartada, PlanillaRevisada};
pub use respaldo::{
    Recuperado, RespaldoVisto, ResumenVisto, explicar_respaldo, recuperar_respaldo,
    revisar_respaldo,
};
pub use time::{OffsetDateTime, UtcOffset};

#[derive(Debug, Clone)]
pub struct Motor {
    almacen: Arc<Almacen>,
}

/// Permiso de una persona en una empresa. Solo lo crea `Motor::acceso`.
#[derive(Debug, Clone, PartialEq)]
pub struct Acceso {
    usuario: String,
    empresa: String,
    rol: Rol,
}

impl Motor {
    pub fn nuevo(almacen: Arc<Almacen>) -> Motor {
        Motor { almacen }
    }

    /// Una empresa ajena responde igual que una que no existe.
    pub fn acceso(
        &self,
        usuario_id: &str,
        empresa_id: &str,
        accion: Accion,
    ) -> Result<Acceso, ErrorMotor> {
        let rol = self.almacen.rol(usuario_id, empresa_id)?;
        let acceso = Acceso {
            usuario: usuario_id.to_string(),
            empresa: empresa_id.to_string(),
            rol: rol.ok_or(avisos::NO_ENCONTRADO)?,
        };
        acceso.exigir(accion)?;
        Ok(acceso)
    }

    fn perfil_de(&self, acceso: &Acceso) -> Result<&'static Perfil, ErrorMotor> {
        Ok(perfil(&self.almacen.empresa(&acceso.empresa)?.pais)?)
    }
}

impl Acceso {
    fn exigir(&self, accion: Accion) -> Result<(), ErrorMotor> {
        if !self.rol.puede(accion) {
            return Err(avisos::ROL_INSUFICIENTE.into());
        }
        Ok(())
    }
}
