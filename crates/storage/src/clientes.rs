//! Clientes de una empresa.

use getfactura_domain::Ficha;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};
use uuid::Uuid;

use crate::{
    Almacen, Busqueda, COINCIDE, Creado, ErrorAlmacen, LIMITE, Pagina, Repeticion, desde_fila,
    leer_ficha, para_buscar, si_repetido,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Cliente {
    pub id: String,
    pub ficha: Ficha,
    pub version: i64,
    pub creado_en: i64,
    pub actualizado_en: i64,
}

impl Almacen {
    pub fn crear_cliente(
        &self,
        empresa_id: &str,
        ficha: &Ficha,
        repeticion: &Repeticion,
        ahora: i64,
    ) -> Result<Creado<Cliente>, ErrorAlmacen> {
        self.crear_una_vez(
            repeticion,
            ahora,
            |tx| {
                let id = Uuid::new_v4().to_string();
                let creados = tx
                    .execute(
                        "INSERT INTO clientes (id, empresa_id, identificador, nombre, actividad,
                             direccion, localidad, correo, telefono, nombre_busqueda,
                             version, creado_en, actualizado_en)
                         SELECT ?1, id, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11, ?11
                         FROM empresas WHERE id = ?2",
                        params![
                            id,
                            empresa_id,
                            ficha.identificador,
                            ficha.nombre,
                            ficha.actividad,
                            ficha.direccion,
                            ficha.localidad,
                            ficha.correo,
                            ficha.telefono,
                            para_buscar(&ficha.nombre),
                            ahora,
                        ],
                    )
                    .map_err(si_repetido(ErrorAlmacen::ClienteRepetido))?;
                if creados == 0 {
                    return Err(ErrorAlmacen::NoEncontrado);
                }
                Ok(id)
            },
            |tx, id| buscar_cliente(tx, empresa_id, id),
        )
    }

    pub fn cliente(&self, empresa_id: &str, cliente_id: &str) -> Result<Cliente, ErrorAlmacen> {
        buscar_cliente(&self.con(), empresa_id, cliente_id)
    }

    pub fn editar_cliente(
        &self,
        empresa_id: &str,
        cliente_id: &str,
        ficha: &Ficha,
        version: i64,
        ahora: i64,
    ) -> Result<Cliente, ErrorAlmacen> {
        self.escribir(|tx| {
            if buscar_cliente(tx, empresa_id, cliente_id)?.version != version {
                return Err(ErrorAlmacen::VersionDesactualizada);
            }
            tx.execute(
                "UPDATE clientes SET identificador = ?3, nombre = ?4, actividad = ?5,
                     direccion = ?6, localidad = ?7, correo = ?8, telefono = ?9,
                     nombre_busqueda = ?10, version = version + 1, actualizado_en = ?11
                 WHERE empresa_id = ?1 AND id = ?2",
                params![
                    empresa_id,
                    cliente_id,
                    ficha.identificador,
                    ficha.nombre,
                    ficha.actividad,
                    ficha.direccion,
                    ficha.localidad,
                    ficha.correo,
                    ficha.telefono,
                    para_buscar(&ficha.nombre),
                    ahora,
                ],
            )
            .map_err(si_repetido(ErrorAlmacen::ClienteRepetido))?;
            buscar_cliente(tx, empresa_id, cliente_id)
        })
    }

    /// Por nombre, sin mirar tildes ni mayúsculas. `pagina` parte en 1.
    pub fn clientes(
        &self,
        empresa_id: &str,
        buscar: &str,
        pagina: u32,
    ) -> Result<Pagina<Cliente>, ErrorAlmacen> {
        let busqueda = Busqueda::nueva(buscar);
        let datos = self
            .con()
            .prepare(&format!(
                "SELECT c.* FROM clientes c WHERE c.empresa_id = :empresa AND {COINCIDE}
                 ORDER BY c.nombre_busqueda, c.id LIMIT :limite OFFSET :desde"
            ))?
            .query_map(
                named_params! {
                    ":empresa": empresa_id,
                    ":nombre": busqueda.nombre,
                    ":identificador": busqueda.identificador,
                    ":limite": LIMITE,
                    ":desde": desde_fila(pagina),
                },
                leer_cliente,
            )?
            .collect::<Result<_, _>>()?;
        Ok(Pagina::cortar(datos))
    }
}

pub(crate) fn buscar_cliente(
    con: &Connection,
    empresa_id: &str,
    cliente_id: &str,
) -> Result<Cliente, ErrorAlmacen> {
    con.query_row(
        "SELECT * FROM clientes WHERE empresa_id = ?1 AND id = ?2",
        [empresa_id, cliente_id],
        leer_cliente,
    )
    .optional()?
    .ok_or(ErrorAlmacen::NoEncontrado)
}

fn leer_cliente(fila: &Row) -> rusqlite::Result<Cliente> {
    Ok(Cliente {
        id: fila.get("id")?,
        ficha: leer_ficha(fila)?,
        version: fila.get("version")?,
        creado_en: fila.get("creado_en")?,
        actualizado_en: fila.get("actualizado_en")?,
    })
}
