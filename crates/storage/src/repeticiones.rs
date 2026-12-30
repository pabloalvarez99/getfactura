//! Repetir una petición no crea dos veces (contrato, sección 6).

use rusqlite::{OptionalExtension, Transaction, params};

use crate::{Almacen, ErrorAlmacen};

/// Lo que identifica una petición que crea algo.
#[derive(Debug, Clone, PartialEq)]
pub struct Repeticion {
    pub usuario_id: String,
    pub ruta: String,
    pub clave: String,
    pub cuerpo_hash: [u8; 32],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Creado<T> {
    pub valor: T,
    /// `true` si ya se había creado con la misma petición.
    pub repetido: bool,
}

impl Almacen {
    /// Crea una sola vez. `crear` devuelve el id nuevo y `leer` entrega el recurso como está hoy.
    /// Todo va en una transacción: si algo se rechaza, la clave no se gasta.
    pub(crate) fn crear_una_vez<T>(
        &self,
        repeticion: &Repeticion,
        ahora: i64,
        crear: impl FnOnce(&Transaction) -> Result<String, ErrorAlmacen>,
        leer: impl FnOnce(&Transaction, &str) -> Result<T, ErrorAlmacen>,
    ) -> Result<Creado<T>, ErrorAlmacen> {
        let r = repeticion;
        self.escribir(|tx| {
            let anterior: Option<([u8; 32], String)> = tx
                .query_row(
                    "SELECT cuerpo_hash, recurso_id FROM repeticiones
                     WHERE usuario_id = ?1 AND ruta = ?2 AND clave = ?3",
                    params![r.usuario_id, r.ruta, r.clave],
                    |f| Ok((f.get(0)?, f.get(1)?)),
                )
                .optional()?;
            if let Some((cuerpo_hash, id)) = anterior {
                if cuerpo_hash != r.cuerpo_hash {
                    return Err(ErrorAlmacen::ClaveConOtroCuerpo);
                }
                let valor = leer(tx, &id)?;
                return Ok(Creado {
                    valor,
                    repetido: true,
                });
            }
            let id = crear(tx)?;
            tx.execute(
                "INSERT INTO repeticiones
                 (usuario_id, ruta, clave, cuerpo_hash, recurso_id, creada_en)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![r.usuario_id, r.ruta, r.clave, r.cuerpo_hash, id, ahora],
            )?;
            let valor = leer(tx, &id)?;
            Ok(Creado {
                valor,
                repetido: false,
            })
        })
    }
}
