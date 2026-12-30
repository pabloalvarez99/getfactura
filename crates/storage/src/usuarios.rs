//! Cuentas y sesiones.

use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::{Almacen, ErrorAlmacen};

/// Va en `clave_hash` de la cuenta local. No es un hash: ninguna clave le corresponde.
pub(crate) const SIN_CLAVE: &str = "sin clave";

#[derive(Debug, Clone, PartialEq)]
pub struct Usuario {
    pub id: String,
    pub nombre: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoSesion {
    Pantalla,
    Api,
}

impl TipoSesion {
    pub fn como_texto(self) -> &'static str {
        match self {
            TipoSesion::Pantalla => "pantalla",
            TipoSesion::Api => "api",
        }
    }

    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "pantalla" => Some(TipoSesion::Pantalla),
            "api" => Some(TipoSesion::Api),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sesion {
    pub usuario: Usuario,
    pub tipo: TipoSesion,
    pub vence_en: i64,
}

impl Almacen {
    pub fn hay_usuarios(&self) -> Result<bool, ErrorAlmacen> {
        Ok(self
            .con()
            .query_row("SELECT EXISTS (SELECT 1 FROM usuarios)", [], |f| f.get(0))?)
    }

    /// Solo funciona una vez: con cualquier cuenta ya creada da `YaConfigurado`.
    pub fn crear_primer_usuario(
        &self,
        nombre: &str,
        clave_hash: &str,
        ahora: i64,
    ) -> Result<Usuario, ErrorAlmacen> {
        self.escribir(|tx| {
            let usuario = Usuario {
                id: Uuid::new_v4().to_string(),
                nombre: nombre.to_owned(),
            };
            let creados = tx.execute(
                "INSERT INTO usuarios (id, nombre, clave_hash, creado_en)
                 SELECT ?1, ?2, ?3, ?4 WHERE NOT EXISTS (SELECT 1 FROM usuarios)",
                params![usuario.id, usuario.nombre, clave_hash, ahora],
            )?;
            if creados == 0 {
                return Err(ErrorAlmacen::YaConfigurado);
            }
            Ok(usuario)
        })
    }

    /// La única cuenta de una base sin claves: la crea o devuelve la que hay. Con cualquier
    /// otra cuenta da `YaConfigurado`.
    pub fn cuenta_local(&self, ahora: i64) -> Result<Usuario, ErrorAlmacen> {
        self.escribir(|tx| {
            tx.execute(
                "INSERT INTO usuarios (id, nombre, clave_hash, creado_en)
                 SELECT ?1, 'local', ?2, ?3 WHERE NOT EXISTS (SELECT 1 FROM usuarios)",
                params![Uuid::new_v4().to_string(), SIN_CLAVE, ahora],
            )?;
            tx.query_row(
                "SELECT id, nombre FROM usuarios WHERE clave_hash = ?1
                 AND NOT EXISTS (SELECT 1 FROM usuarios WHERE clave_hash <> ?1)",
                [SIN_CLAVE],
                |f| {
                    Ok(Usuario {
                        id: f.get(0)?,
                        nombre: f.get(1)?,
                    })
                },
            )
            .optional()?
            .ok_or(ErrorAlmacen::YaConfigurado)
        })
    }

    /// Para entrar. La cuenta local no tiene clave: es como si no existiera.
    pub fn usuario_y_clave(&self, nombre: &str) -> Result<Option<(Usuario, String)>, ErrorAlmacen> {
        Ok(self
            .con()
            .query_row(
                "SELECT id, nombre, clave_hash FROM usuarios
                 WHERE nombre = ?1 AND clave_hash <> ?2",
                [nombre, SIN_CLAVE],
                |f| {
                    let usuario = Usuario {
                        id: f.get(0)?,
                        nombre: f.get(1)?,
                    };
                    Ok((usuario, f.get(2)?))
                },
            )
            .optional()?)
    }

    /// Cambia la clave y cierra todas las sesiones de ese usuario. La local sigue sin clave.
    pub fn cambiar_clave(&self, nombre: &str, clave_hash: &str) -> Result<(), ErrorAlmacen> {
        self.escribir(|tx| {
            let cambiados = tx.execute(
                "UPDATE usuarios SET clave_hash = ?2 WHERE nombre = ?1 AND clave_hash <> ?3",
                [nombre, clave_hash, SIN_CLAVE],
            )?;
            if cambiados == 0 {
                return Err(ErrorAlmacen::NoEncontrado);
            }
            tx.execute(
                "DELETE FROM sesiones
                 WHERE usuario_id = (SELECT id FROM usuarios WHERE nombre = ?1)",
                [nombre],
            )?;
            Ok(())
        })
    }

    pub fn crear_sesion(
        &self,
        usuario_id: &str,
        tipo: TipoSesion,
        token_hash: [u8; 32],
        ahora: i64,
        vence_en: i64,
    ) -> Result<(), ErrorAlmacen> {
        self.escribir(|tx| {
            let creadas = tx.execute(
                "INSERT INTO sesiones (token_hash, usuario_id, tipo, creada_en, vence_en)
                 SELECT ?1, id, ?3, ?4, ?5 FROM usuarios WHERE id = ?2",
                params![token_hash, usuario_id, tipo.como_texto(), ahora, vence_en],
            )?;
            if creadas == 0 {
                return Err(ErrorAlmacen::NoEncontrado);
            }
            Ok(())
        })
    }

    /// `None` si no existe o ya venció.
    pub fn sesion(&self, token_hash: [u8; 32], ahora: i64) -> Result<Option<Sesion>, ErrorAlmacen> {
        let fila = self
            .con()
            .query_row(
                "SELECT u.id, u.nombre, s.tipo, s.vence_en
                 FROM sesiones s JOIN usuarios u ON u.id = s.usuario_id
                 WHERE s.token_hash = ?1 AND s.vence_en > ?2",
                params![token_hash, ahora],
                |f| {
                    let usuario = Usuario {
                        id: f.get(0)?,
                        nombre: f.get(1)?,
                    };
                    Ok((usuario, f.get::<_, String>(2)?, f.get(3)?))
                },
            )
            .optional()?;
        let Some((usuario, tipo, vence_en)) = fila else {
            return Ok(None);
        };
        let tipo = TipoSesion::desde_texto(&tipo)
            .ok_or_else(|| ErrorAlmacen::Interno("tipo de sesión desconocido".into()))?;
        Ok(Some(Sesion {
            usuario,
            tipo,
            vence_en,
        }))
    }

    pub fn cerrar_sesion(&self, token_hash: [u8; 32]) -> Result<(), ErrorAlmacen> {
        self.escribir(|tx| {
            tx.execute("DELETE FROM sesiones WHERE token_hash = ?1", [token_hash])?;
            Ok(())
        })
    }
}
