//! Empresas y quién puede entrar a cada una.

use getfactura_domain::{ErrorValidacion, Ficha, Rol};
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use crate::{
    Almacen, Creado, ErrorAlmacen, Repeticion, Usuario, leer_ficha, no_se_entiende, para_buscar,
    si_falta_referencia, si_repetido,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Empresa {
    pub id: String,
    pub pais: String,
    pub ficha: Ficha,
    pub version: i64,
    pub creado_en: i64,
    pub actualizado_en: i64,
}

impl Almacen {
    /// `None` si no es miembro o la empresa no existe: para quien pregunta es lo mismo.
    pub fn rol(&self, usuario_id: &str, empresa_id: &str) -> Result<Option<Rol>, ErrorAlmacen> {
        buscar_rol(&self.con(), usuario_id, empresa_id)
    }

    pub fn empresas_de(&self, usuario_id: &str) -> Result<Vec<(Empresa, Rol)>, ErrorAlmacen> {
        let con = self.con();
        let filas: Vec<(Empresa, String)> = con
            .prepare(
                "SELECT e.*, m.rol FROM empresas e JOIN miembros m ON m.empresa_id = e.id
                 WHERE m.usuario_id = ?1 ORDER BY e.id",
            )?
            .query_map([usuario_id], |f| Ok((leer_empresa(f)?, f.get("rol")?)))?
            .collect::<Result<_, _>>()?;
        let mut empresas = filas
            .into_iter()
            .map(|(empresa, rol)| Ok((empresa, leer_rol(&rol)?)))
            .collect::<Result<Vec<_>, ErrorAlmacen>>()?;
        empresas.sort_by_cached_key(|(empresa, _)| para_buscar(&empresa.ficha.nombre));
        Ok(empresas)
    }

    /// Quien la crea queda como dueño.
    pub fn crear_empresa(
        &self,
        pais: &str,
        ficha: &Ficha,
        repeticion: &Repeticion,
        ahora: i64,
    ) -> Result<Creado<Empresa>, ErrorAlmacen> {
        let usuario_id = &repeticion.usuario_id;
        self.crear_una_vez(
            repeticion,
            ahora,
            |tx| insertar_empresa(tx, pais, ficha, usuario_id, ahora),
            |tx, id| buscar_empresa_de(tx, usuario_id, id),
        )
    }

    pub fn empresa(&self, empresa_id: &str) -> Result<Empresa, ErrorAlmacen> {
        buscar_empresa(&self.con(), empresa_id)
    }

    pub fn editar_empresa(
        &self,
        empresa_id: &str,
        ficha: &Ficha,
        version: i64,
        ahora: i64,
    ) -> Result<Empresa, ErrorAlmacen> {
        self.escribir(|tx| {
            let vigente = buscar_empresa(tx, empresa_id)?;
            if vigente.version != version {
                return Err(ErrorAlmacen::VersionDesactualizada);
            }
            if vigente.ficha.identificador != ficha.identificador
                && tx
                    .prepare("SELECT 1 FROM cafs WHERE empresa_id = ?1")?
                    .exists([empresa_id])?
            {
                return Err(ErrorAlmacen::IdentificadorConFolios);
            }
            if vigente.ficha.identificador != ficha.identificador {
                // Lleva el RUT de antes, y con él no se firmó nada. Al hacer falta se crea otro.
                tx.execute(
                    "UPDATE certificados SET vigente = 0, llave_cifrada = NULL
                     WHERE empresa_id = ?1",
                    [empresa_id],
                )?;
            }
            tx.execute(
                "UPDATE empresas SET identificador = ?2, nombre = ?3, actividad = ?4,
                     direccion = ?5, localidad = ?6, correo = ?7, telefono = ?8,
                     version = version + 1, actualizado_en = ?9
                 WHERE id = ?1",
                params![
                    empresa_id,
                    ficha.identificador,
                    ficha.nombre,
                    ficha.actividad,
                    ficha.direccion,
                    ficha.localidad,
                    ficha.correo,
                    ficha.telefono,
                    ahora,
                ],
            )?;
            buscar_empresa(tx, empresa_id)
        })
    }

    /// Los códigos de actividad del SII, en su orden.
    pub fn actividades(&self, empresa_id: &str) -> Result<Vec<u32>, ErrorAlmacen> {
        let con = self.con();
        buscar_empresa(&con, empresa_id)?;
        buscar_actividades(&con, empresa_id)
    }

    /// De 1 a 4 códigos: reemplazan a los que había.
    pub fn guardar_actividades(
        &self,
        empresa_id: &str,
        codigos: &[u32],
    ) -> Result<(), ErrorAlmacen> {
        let sirven = codigos.iter().all(|c| (10_000..=999_999).contains(c));
        if !(1..=4).contains(&codigos.len()) || !sirven {
            return Err(ErrorAlmacen::Invalido(ErrorValidacion {
                codigo: "empresa.actividades",
                mensaje: "Pon de 1 a 4 códigos de actividad del SII, de 6 cifras.".into(),
            }));
        }
        self.escribir(|tx| {
            buscar_empresa(tx, empresa_id)?;
            tx.execute(
                "DELETE FROM empresa_actividades WHERE empresa_id = ?1",
                [empresa_id],
            )?;
            for (posicion, codigo) in (1..).zip(codigos) {
                tx.execute(
                    "INSERT INTO empresa_actividades (empresa_id, posicion, codigo)
                     VALUES (?1, ?2, ?3)",
                    params![empresa_id, posicion, codigo],
                )?;
            }
            Ok(())
        })
    }

    pub fn miembros(&self, empresa_id: &str) -> Result<Vec<(Usuario, Rol)>, ErrorAlmacen> {
        let con = self.con();
        let filas: Vec<(Usuario, String)> = con
            .prepare(
                "SELECT u.id, u.nombre, m.rol FROM miembros m JOIN usuarios u ON u.id = m.usuario_id
                 WHERE m.empresa_id = ?1 ORDER BY u.nombre",
            )?
            .query_map([empresa_id], |f| {
                let usuario = Usuario {
                    id: f.get(0)?,
                    nombre: f.get(1)?,
                };
                Ok((usuario, f.get(2)?))
            })?
            .collect::<Result<_, _>>()?;
        filas
            .into_iter()
            .map(|(usuario, rol)| Ok((usuario, leer_rol(&rol)?)))
            .collect()
    }

    /// Con `clave_hash` crea la cuenta; con `None` suma una que ya existe.
    pub fn agregar_miembro(
        &self,
        empresa_id: &str,
        nombre: &str,
        clave_hash: Option<&str>,
        rol: Rol,
        ahora: i64,
    ) -> Result<Usuario, ErrorAlmacen> {
        self.escribir(|tx| {
            let usuario = match clave_hash {
                Some(clave_hash) => {
                    let id = Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT INTO usuarios (id, nombre, clave_hash, creado_en)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![id, nombre, clave_hash, ahora],
                    )
                    .map_err(si_repetido(ErrorAlmacen::UsuarioOcupado))?;
                    Usuario {
                        id,
                        nombre: nombre.to_owned(),
                    }
                }
                None => tx
                    .query_row(
                        "SELECT id, nombre FROM usuarios WHERE nombre = ?1",
                        [nombre],
                        |f| {
                            Ok(Usuario {
                                id: f.get(0)?,
                                nombre: f.get(1)?,
                            })
                        },
                    )
                    .optional()?
                    .ok_or(ErrorAlmacen::UsuarioNoExiste)?,
            };
            if buscar_rol(tx, &usuario.id, empresa_id)?.is_some() {
                return Err(ErrorAlmacen::UsuarioOcupado);
            }
            agregar(tx, empresa_id, &usuario.id, rol)?;
            Ok(usuario)
        })
    }

    /// Quita el acceso, no la cuenta.
    pub fn quitar_miembro(&self, empresa_id: &str, usuario_id: &str) -> Result<(), ErrorAlmacen> {
        self.escribir(|tx| {
            let rol = buscar_rol(tx, usuario_id, empresa_id)?.ok_or(ErrorAlmacen::NoEncontrado)?;
            let duenos: i64 = tx.query_row(
                "SELECT count(*) FROM miembros WHERE empresa_id = ?1 AND rol = 'dueno'",
                [empresa_id],
                |f| f.get(0),
            )?;
            if rol == Rol::Dueno && duenos == 1 {
                return Err(ErrorAlmacen::UltimoDueno);
            }
            tx.execute(
                "DELETE FROM miembros WHERE empresa_id = ?1 AND usuario_id = ?2",
                [empresa_id, usuario_id],
            )?;
            Ok(())
        })
    }
}

/// Quien la crea queda como dueño. Devuelve su id.
pub(crate) fn insertar_empresa(
    con: &Connection,
    pais: &str,
    ficha: &Ficha,
    usuario_id: &str,
    ahora: i64,
) -> Result<String, ErrorAlmacen> {
    let id = Uuid::new_v4().to_string();
    con.execute(
        "INSERT INTO empresas (id, pais, identificador, nombre, actividad, direccion,
             localidad, correo, telefono, version, creado_en, actualizado_en)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?10)",
        params![
            id,
            pais,
            ficha.identificador,
            ficha.nombre,
            ficha.actividad,
            ficha.direccion,
            ficha.localidad,
            ficha.correo,
            ficha.telefono,
            ahora,
        ],
    )?;
    agregar(con, &id, usuario_id, Rol::Dueno)?;
    Ok(id)
}

/// Al repetir, pudo haber perdido el acceso.
pub(crate) fn buscar_empresa_de(
    con: &Connection,
    usuario_id: &str,
    empresa_id: &str,
) -> Result<Empresa, ErrorAlmacen> {
    buscar_rol(con, usuario_id, empresa_id)?.ok_or(ErrorAlmacen::NoEncontrado)?;
    buscar_empresa(con, empresa_id)
}

fn agregar(
    con: &Connection,
    empresa_id: &str,
    usuario_id: &str,
    rol: Rol,
) -> Result<(), ErrorAlmacen> {
    con.execute(
        "INSERT INTO miembros (empresa_id, usuario_id, rol) VALUES (?1, ?2, ?3)",
        [empresa_id, usuario_id, rol.como_texto()],
    )
    .map_err(si_falta_referencia(ErrorAlmacen::NoEncontrado))?;
    Ok(())
}

fn buscar_rol(
    con: &Connection,
    usuario_id: &str,
    empresa_id: &str,
) -> Result<Option<Rol>, ErrorAlmacen> {
    let rol: Option<String> = con
        .query_row(
            "SELECT rol FROM miembros WHERE empresa_id = ?1 AND usuario_id = ?2",
            [empresa_id, usuario_id],
            |f| f.get(0),
        )
        .optional()?;
    rol.map(|rol| leer_rol(&rol)).transpose()
}

fn leer_rol(texto: &str) -> Result<Rol, ErrorAlmacen> {
    Rol::desde_texto(texto).ok_or_else(|| no_se_entiende("rol"))
}

pub(crate) fn buscar_empresa(con: &Connection, empresa_id: &str) -> Result<Empresa, ErrorAlmacen> {
    con.query_row(
        "SELECT * FROM empresas WHERE id = ?1",
        [empresa_id],
        leer_empresa,
    )
    .optional()?
    .ok_or(ErrorAlmacen::NoEncontrado)
}

pub(crate) fn buscar_actividades(
    con: &Connection,
    empresa_id: &str,
) -> Result<Vec<u32>, ErrorAlmacen> {
    Ok(con
        .prepare("SELECT codigo FROM empresa_actividades WHERE empresa_id = ?1 ORDER BY posicion")?
        .query_map([empresa_id], |f| f.get(0))?
        .collect::<Result<_, _>>()?)
}

fn leer_empresa(fila: &Row) -> rusqlite::Result<Empresa> {
    Ok(Empresa {
        id: fila.get("id")?,
        pais: fila.get("pais")?,
        ficha: leer_ficha(fila)?,
        version: fila.get("version")?,
        creado_en: fila.get("creado_en")?,
        actualizado_en: fila.get("actualizado_en")?,
    })
}
