//! Empresas.
use getfactura_domain::Accion::Administrar;
use getfactura_domain::{Ficha, Perfil, perfil};
use getfactura_storage::{Creado, Empresa, Repeticion};

use crate::entrada::leer_json;
use crate::formas::{EmpresaNueva, EmpresaResumida, EmpresaVista, FichaEditada, Lista};
use crate::{Acceso, Clave, ErrorMotor, Motor, avisos};

impl Motor {
    pub fn empresas(&self, usuario_id: &str) -> Result<Lista<EmpresaResumida>, ErrorMotor> {
        let empresas = self.almacen.empresas_de(usuario_id)?;
        let datos = empresas.into_iter().map(EmpresaResumida::from).collect();
        Ok(Lista { datos })
    }

    pub fn crear_empresa(
        &self,
        usuario_id: &str,
        cuerpo: &[u8],
        clave: Clave,
        ahora: i64,
    ) -> Result<Creado<EmpresaVista>, ErrorMotor> {
        let (perfil, ficha, repeticion) = self.leer_empresa(usuario_id, cuerpo, clave)?;
        let empresa = self
            .almacen
            .crear_empresa(perfil.pais, &ficha, &repeticion, ahora)?;
        Ok(Creado {
            valor: self.ver_empresa_de(usuario_id, empresa.valor)?,
            repetido: empresa.repetido,
        })
    }

    pub(crate) fn leer_empresa(
        &self,
        usuario_id: &str,
        cuerpo: &[u8],
        clave: Clave,
    ) -> Result<(&'static Perfil, Ficha, Repeticion), ErrorMotor> {
        let datos: EmpresaNueva = leer_json(cuerpo)?;
        let repeticion = clave.repeticion(usuario_id, cuerpo)?;
        let perfil = perfil(&datos.pais)?;
        Ok((perfil, datos.ficha().validar(perfil)?, repeticion))
    }

    /// Al repetir, el rol pudo cambiar o ya no haber acceso.
    pub(crate) fn ver_empresa_de(
        &self,
        usuario_id: &str,
        empresa: Empresa,
    ) -> Result<EmpresaVista, ErrorMotor> {
        let rol = self.almacen.rol(usuario_id, &empresa.id)?;
        EmpresaVista::nueva(empresa, rol.ok_or(avisos::NO_ENCONTRADO)?)
    }

    pub fn empresa(&self, acceso: &Acceso) -> Result<EmpresaVista, ErrorMotor> {
        EmpresaVista::nueva(self.almacen.empresa(&acceso.empresa)?, acceso.rol)
    }

    pub fn editar_empresa(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        ahora: i64,
    ) -> Result<EmpresaVista, ErrorMotor> {
        acceso.exigir(Administrar)?;
        let datos: FichaEditada = leer_json(cuerpo)?;
        let version = datos.version;
        let ficha = datos.ficha().validar(self.perfil_de(acceso)?)?;
        let empresa = self
            .almacen
            .editar_empresa(&acceso.empresa, &ficha, version, ahora)?;
        EmpresaVista::nueva(empresa, acceso.rol)
    }
}
