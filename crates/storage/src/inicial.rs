//! El primer borrador, antes de conocer la empresa. Secciones 9 y 11 del contrato.

use getfactura_domain::{Contenido, Ficha};
use rusqlite::{Connection, OptionalExtension, params};

use crate::borradores::{buscar_borrador, insertar_borrador};
use crate::empresas::{buscar_empresa_de, insertar_empresa};
use crate::{Almacen, Borrador, Creado, Empresa, ErrorAlmacen, Repeticion, si_falta_referencia};

#[derive(Debug, Clone, PartialEq)]
pub struct Inicial {
    pub pais: String,
    /// El JSON recibido, que ya se validó.
    pub contenido: String,
    pub version: i64,
}

impl Almacen {
    pub fn inicial(&self, usuario_id: &str) -> Result<Option<Inicial>, ErrorAlmacen> {
        buscar_inicial(&self.con(), usuario_id)
    }

    /// `version` es la que se leyó, o `None` si todavía no hay uno.
    pub fn guardar_inicial(
        &self,
        usuario_id: &str,
        pais: &str,
        contenido: &str,
        version: Option<i64>,
        ahora: i64,
    ) -> Result<Inicial, ErrorAlmacen> {
        self.escribir(|tx| {
            let vigente = buscar_inicial(tx, usuario_id)?.map(|inicial| inicial.version);
            if vigente != version {
                return Err(ErrorAlmacen::VersionDesactualizada);
            }
            // Cuenta también los que ya pasaron a una empresa: una versión no se repite.
            let ultima: Option<i64> = tx
                .query_row(
                    "SELECT version FROM borrador_inicial WHERE usuario_id = ?1",
                    [usuario_id],
                    |f| f.get(0),
                )
                .optional()?;
            let nueva = ultima.unwrap_or(0) + 1;
            tx.execute(
                "INSERT INTO borrador_inicial
                     (usuario_id, pais, contenido, version, creado_en, actualizado_en)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)
                 ON CONFLICT (usuario_id) DO UPDATE SET pais = ?2, contenido = ?3,
                     version = ?4, actualizado_en = ?5,
                     creado_en = iif(contenido IS NULL, ?5, creado_en)",
                params![usuario_id, pais, contenido, nueva, ahora],
            )
            .map_err(si_falta_referencia(ErrorAlmacen::NoEncontrado))?;
            Ok(Inicial {
                pais: pais.to_owned(),
                contenido: contenido.to_owned(),
                version: nueva,
            })
        })
    }

    /// Crea la empresa, pasa a ella el borrador inicial y lo vacía: todo o nada.
    /// `leer` entiende el contenido guardado.
    pub fn empezar(
        &self,
        pais: &str,
        ficha: &Ficha,
        repeticion: &Repeticion,
        ahora: i64,
        leer: impl FnOnce(&Inicial) -> Result<Contenido, ErrorAlmacen>,
    ) -> Result<Creado<(Empresa, Option<Borrador>)>, ErrorAlmacen> {
        let r = repeticion;
        // La repetición guarda un solo id, el de la empresa. El del borrador va en otra igual.
        let ruta_del_borrador = format!("{} borrador", r.ruta);
        self.crear_una_vez(
            r,
            ahora,
            |tx| {
                let inicial = buscar_inicial(tx, &r.usuario_id)?;
                if inicial.as_ref().is_some_and(|inicial| inicial.pais != pais) {
                    return Err(ErrorAlmacen::OtroPais);
                }
                let empresa = insertar_empresa(tx, pais, ficha, &r.usuario_id, ahora)?;
                if let Some(inicial) = inicial {
                    let borrador = insertar_borrador(tx, &empresa, &leer(&inicial)?, ahora)?;
                    tx.execute(
                        "UPDATE borrador_inicial SET contenido = NULL, actualizado_en = ?2
                         WHERE usuario_id = ?1",
                        params![r.usuario_id, ahora],
                    )?;
                    tx.execute(
                        "INSERT INTO repeticiones
                         (usuario_id, ruta, clave, cuerpo_hash, recurso_id, creada_en)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            r.usuario_id,
                            ruta_del_borrador,
                            r.clave,
                            r.cuerpo_hash,
                            borrador,
                            ahora
                        ],
                    )?;
                }
                Ok(empresa)
            },
            |tx, id| {
                let empresa = buscar_empresa_de(tx, &r.usuario_id, id)?;
                let borrador: Option<String> = tx
                    .query_row(
                        "SELECT recurso_id FROM repeticiones
                         WHERE usuario_id = ?1 AND ruta = ?2 AND clave = ?3",
                        params![r.usuario_id, ruta_del_borrador, r.clave],
                        |f| f.get(0),
                    )
                    .optional()?;
                let borrador = borrador.map(|borrador| buscar_borrador(tx, id, &borrador));
                Ok((empresa, borrador.transpose()?))
            },
        )
    }
}

/// Uno sin contenido ya pasó a su empresa: queda solo por su versión.
pub(crate) fn buscar_inicial(
    con: &Connection,
    usuario_id: &str,
) -> Result<Option<Inicial>, ErrorAlmacen> {
    Ok(con
        .query_row(
            "SELECT pais, contenido, version FROM borrador_inicial
             WHERE usuario_id = ?1 AND contenido IS NOT NULL",
            [usuario_id],
            |f| {
                Ok(Inicial {
                    pais: f.get(0)?,
                    contenido: f.get(1)?,
                    version: f.get(2)?,
                })
            },
        )
        .optional()?)
}
