//! Los JSON que salen, y las fichas que llegan. Sección 8 del contrato.
use getfactura_domain::{Ficha, Perfil, Rol, escribir_decimal};
use getfactura_storage::{Cliente, Empresa};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::error::ErrorMotor;

/// Estructuras que llegan con los siete datos de una ficha y algo más.
macro_rules! con_ficha {
    ($(#[$nota:meta])* $nombre:ident { $($campo:ident: $tipo:ty),* }) => {
        $(#[$nota])*
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $nombre {
            $(pub $campo: $tipo,)*
            identificador: String,
            nombre: String,
            actividad: String,
            direccion: String,
            localidad: String,
            correo: String,
            telefono: String,
        }

        impl $nombre {
            pub fn ficha(self) -> Ficha {
                Ficha {
                    identificador: self.identificador,
                    nombre: self.nombre,
                    actividad: self.actividad,
                    direccion: self.direccion,
                    localidad: self.localidad,
                    correo: self.correo,
                    telefono: self.telefono,
                }
            }
        }
    };
}

con_ficha!(EmpresaNueva { pais: String });
con_ficha!(ClienteNuevo {});
con_ficha!(
    /// Edición de una empresa o de un cliente.
    FichaEditada { version: i64 }
);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lista<T> {
    pub datos: Vec<T>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ListaPaginada<T> {
    pub datos: Vec<T>,
    pub pagina: u32,
    pub hay_mas: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FichaVista {
    identificador: String,
    nombre: String,
    actividad: String,
    direccion: String,
    localidad: String,
    correo: String,
    telefono: String,
}

impl From<Ficha> for FichaVista {
    fn from(ficha: Ficha) -> Self {
        FichaVista {
            identificador: ficha.identificador,
            nombre: ficha.nombre,
            actividad: ficha.actividad,
            direccion: ficha.direccion,
            localidad: ficha.localidad,
            correo: ficha.correo,
            telefono: ficha.telefono,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClienteVisto {
    id: String,
    #[serde(flatten)]
    ficha: FichaVista,
    version: i64,
    creado_en: String,
    actualizado_en: String,
}

impl ClienteVisto {
    pub fn nuevo(cliente: Cliente) -> Result<ClienteVisto, ErrorMotor> {
        Ok(ClienteVisto {
            id: cliente.id,
            ficha: cliente.ficha.into(),
            version: cliente.version,
            creado_en: instante(cliente.creado_en)?,
            actualizado_en: instante(cliente.actualizado_en)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EmpresaResumida {
    id: String,
    nombre: String,
    identificador: String,
    rol: &'static str,
}

impl From<(Empresa, Rol)> for EmpresaResumida {
    fn from((empresa, rol): (Empresa, Rol)) -> Self {
        EmpresaResumida {
            id: empresa.id,
            nombre: empresa.ficha.nombre,
            identificador: empresa.ficha.identificador,
            rol: rol.como_texto(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EmpresaVista {
    id: String,
    pais: String,
    #[serde(flatten)]
    ficha: FichaVista,
    version: i64,
    creado_en: String,
    actualizado_en: String,
    rol: &'static str,
    perfil: PerfilVisto,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct PerfilVisto {
    moneda: &'static str,
    decimales: u32,
    impuestos: Vec<ImpuestoVisto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct ImpuestoVisto {
    codigo: &'static str,
    nombre: &'static str,
    tasa: Option<String>,
}

impl EmpresaVista {
    pub fn nueva(empresa: Empresa, rol: Rol) -> Result<EmpresaVista, ErrorMotor> {
        let perfil: &Perfil = getfactura_domain::perfil(&empresa.pais)?;
        let impuestos = perfil.impuestos.iter().map(|regla| ImpuestoVisto {
            codigo: regla.codigo,
            nombre: regla.nombre,
            tasa: regla.tasa.map(escribir_decimal),
        });
        Ok(EmpresaVista {
            perfil: PerfilVisto {
                moneda: perfil.moneda.codigo,
                decimales: perfil.moneda.decimales,
                impuestos: impuestos.collect(),
            },
            id: empresa.id,
            pais: empresa.pais,
            ficha: empresa.ficha.into(),
            version: empresa.version,
            creado_en: instante(empresa.creado_en)?,
            actualizado_en: instante(empresa.actualizado_en)?,
            rol: rol.como_texto(),
        })
    }
}

/// Segundos Unix a RFC 3339 en UTC.
pub fn instante(segundos: i64) -> Result<String, ErrorMotor> {
    OffsetDateTime::from_unix_timestamp(segundos)
        .ok()
        .and_then(|momento| momento.format(&Rfc3339).ok())
        .ok_or_else(|| ErrorMotor::interno(format!("hora imposible en la base: {segundos}")))
}
