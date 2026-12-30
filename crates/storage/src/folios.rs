//! Los folios, y lo que hace falta para usarlos: la autoridad de prueba y el certificado.
//! Contrato fiscal, secciones 2, 4 y 5.

use getfactura_domain::Ficha;
use getfactura_fiscal::prueba::{self, Autoridad};
use getfactura_fiscal::{AutoridadPublica, Caf, Tipo, rand_core::CryptoRng};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::empresas::buscar_empresa;
use crate::llaves::{Llave, Llavero, Lugar, cifrar, descifrar, llave_o_nueva};
use crate::{Almacen, ErrorAlmacen, escribir_en, no_se_entiende};

/// Folios que se piden de una vez.
const POR_VEZ: u32 = 1000;

/// Un rango de folios de una empresa.
#[derive(Debug, Clone, PartialEq)]
pub struct Rango {
    pub tipo: Tipo,
    pub desde: u32,
    pub hasta: u32,
    /// El próximo que se usa. Es `hasta + 1` si ya no queda ninguno.
    pub siguiente: u32,
}

impl Almacen {
    /// Los rangos de una empresa, por tipo y de menor a mayor.
    pub fn folios(&self, empresa_id: &str) -> Result<Vec<Rango>, ErrorAlmacen> {
        let con = self.con();
        let filas: Vec<(u32, u32, u32, u32)> = con
            .prepare(
                "SELECT tipo, desde, hasta, siguiente FROM cafs WHERE empresa_id = ?1
                 ORDER BY tipo, desde",
            )?
            .query_map([empresa_id], |f| {
                Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?))
            })?
            .collect::<Result<_, _>>()?;
        filas
            .into_iter()
            .map(|(tipo, desde, hasta, siguiente)| {
                Ok(Rango {
                    tipo: leer_tipo(tipo)?,
                    desde,
                    hasta,
                    siguiente,
                })
            })
            .collect()
    }

    /// El certificado de prueba de una empresa, sin pedir folios. Si ya tiene uno, no crea otro.
    pub fn crear_certificado(
        &self,
        empresa_id: &str,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorAlmacen> {
        self.con_llave(empresa_id, ahora, |_, _, _| Ok(()))
    }

    /// Hace `tarea` en una transacción con lo que hace falta para firmar ya creado: la llave
    /// maestra, la autoridad de esta base y el certificado de la empresa.
    fn con_llave<T>(
        &self,
        empresa_id: &str,
        ahora: OffsetDateTime,
        tarea: impl FnOnce(&Transaction, &Ficha, &Firmantes) -> Result<T, ErrorAlmacen>,
    ) -> Result<T, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let mut con = self.con();
        let mut estado = prueba.estado();
        prueba.terminar(&con, &mut estado)?;
        if estado.pausa.is_some() {
            return Err(ErrorAlmacen::EnPausa);
        }
        escribir_en(&mut con, |tx| {
            let ficha = buscar_empresa(tx, empresa_id)?.ficha;
            // La llave queda en el disco antes que lo que cifra.
            let llave = match buscar_autoridad(tx)? {
                // Ya hay algo cifrado: otra no lo abriría.
                Some(_) => prueba.llavero.leer()?.ok_or_else(la_llave_no_abre)?,
                None => llave_o_nueva(&*prueba.llavero)?,
            };
            // La autoridad va siempre: por ella se sabe si la llave es la de esta base.
            let (autoridad_id, autoridad) = autoridad_vigente(tx, &llave, ahora)?;
            asegurar_certificado(tx, &llave, empresa_id, &ficha, ahora)?;
            let firmantes = Firmantes {
                llave,
                autoridad_id,
                autoridad,
            };
            tarea(tx, &ficha, &firmantes)
        })
    }

    /// La autoridad de prueba de esta base entrega los folios que siguen. La primera vez crea
    /// también la autoridad, el certificado de la empresa y, si no hay, la llave maestra.
    pub fn pedir_folios(
        &self,
        empresa_id: &str,
        tipo: Tipo,
        cuantos: u32,
        ahora: OffsetDateTime,
    ) -> Result<Rango, ErrorAlmacen> {
        if !(1..=POR_VEZ).contains(&cuantos) {
            return Err(ErrorAlmacen::NoSePuede(
                "Se piden de 1 a 1.000 folios por vez.".into(),
            ));
        }
        self.con_llave(empresa_id, ahora, |tx, ficha, firmantes| {
            let Firmantes {
                llave,
                autoridad_id,
                autoridad,
            } = firmantes;
            let rut = &ficha.identificador;
            let de_otra = tx
                .prepare("SELECT 1 FROM cafs WHERE rut = ?1 AND empresa_id <> ?2")?
                .exists([rut, empresa_id])?;
            if de_otra {
                return Err(ErrorAlmacen::FoliosDeOtraEmpresa);
            }

            let ultimo: u32 = tx.query_row(
                "SELECT max(coalesce((SELECT max(hasta) FROM cafs WHERE rut = ?1 AND tipo = ?2), 0),
                     coalesce((SELECT max(hasta) FROM folios_perdidos
                               WHERE rut = ?1 AND tipo = ?2), 0))",
                params![rut, tipo.codigo()],
                |f| f.get(0),
            )?;
            let hasta = ultimo
                .checked_add(cuantos)
                .ok_or_else(|| ErrorAlmacen::NoSePuede("No quedan folios por pedir.".into()))?;
            let desde = ultimo + 1;
            let fecha = ahora.date();
            let caf = prueba::caf(autoridad, ficha, tipo, desde, hasta, fecha, &mut azar())?;
            let leido = Caf::leer(caf.secreto(), &autoridad.publica())?;
            let id = Uuid::new_v4().to_string();
            let lugar = Lugar::Folios {
                empresa: empresa_id,
                id: &id,
            };
            tx.execute(
                "INSERT INTO cafs (id, empresa_id, rut, tipo, desde, hasta, siguiente, publico,
                     llave_cifrada, autoridad_id, creado_en)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    empresa_id,
                    rut,
                    tipo.codigo(),
                    desde,
                    hasta,
                    leido.publico(),
                    cifrar(llave, lugar, caf.secreto())?,
                    autoridad_id,
                    ahora.unix_timestamp(),
                ],
            )?;
            Ok(Rango {
                tipo,
                desde,
                hasta,
                siguiente: desde,
            })
        })
    }
}

struct Firmantes {
    llave: Llave,
    autoridad_id: String,
    autoridad: Autoridad,
}

/// La del sistema. Quien la usa ya sacó antes bytes de ella con `al_azar`, que sí avisa si falla.
pub(crate) fn azar() -> impl CryptoRng {
    getrandom::rand_core::UnwrapErr(getrandom::SysRng)
}

pub(crate) fn leer_tipo(codigo: u32) -> Result<Tipo, ErrorAlmacen> {
    Tipo::desde_codigo(codigo).ok_or_else(|| no_se_entiende("tipo de documento"))
}

pub(crate) fn la_llave_no_abre() -> ErrorAlmacen {
    ErrorAlmacen::LlaveNoSirve(
        "La llave de este equipo no abre los folios ni el certificado de esta base de prueba. Pon \
         la original y vuelve a intentarlo.",
    )
}

/// Id, parte pública y llave cifrada.
type FilaDeAutoridad = (String, Vec<u8>, Vec<u8>);

fn buscar_autoridad(con: &Connection) -> Result<Option<FilaDeAutoridad>, rusqlite::Error> {
    con.query_row(
        "SELECT id, publica, llave_cifrada FROM autoridades_prueba WHERE vigente = 1",
        [],
        |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
    )
    .optional()
}

/// Si la llave maestra abre lo que hay en esta base. Sin nada cifrado, sirve cualquiera, y también
/// que no haya. Es un error si no se puede leer.
pub(crate) fn la_llave_abre(con: &Connection, llavero: &dyn Llavero) -> Result<bool, ErrorAlmacen> {
    let Some((id, _, cifrada)) = buscar_autoridad(con)? else {
        return Ok(true);
    };
    Ok(llavero
        .leer()?
        .is_some_and(|llave| descifrar(&llave, Lugar::Autoridad { id: &id }, &cifrada).is_some()))
}

fn autoridad_vigente(
    tx: &Transaction,
    llave: &Llave,
    ahora: OffsetDateTime,
) -> Result<(String, Autoridad), ErrorAlmacen> {
    if let Some((id, publica, cifrada)) = buscar_autoridad(tx)? {
        let secreto = descifrar(llave, Lugar::Autoridad { id: &id }, &cifrada)
            .ok_or_else(la_llave_no_abre)?;
        let autoridad = Autoridad::abrir(&secreto)?;
        if autoridad.publica() != AutoridadPublica::abrir(&publica)? {
            return Err(no_se_entiende("autoridad de prueba"));
        }
        return Ok((id, autoridad));
    }
    let id = Uuid::new_v4().to_string();
    let autoridad = prueba::autoridad(&mut azar())?;
    let secreto = autoridad.llave_secreta()?;
    tx.execute(
        "INSERT INTO autoridades_prueba (id, publica, llave_cifrada, vigente, creada_en)
         VALUES (?1, ?2, ?3, 1, ?4)",
        params![
            id,
            autoridad.publica().guardar()?,
            cifrar(llave, Lugar::Autoridad { id: &id }, &secreto)?,
            ahora.unix_timestamp()
        ],
    )?;
    Ok((id, autoridad))
}

/// Uno por empresa, a nombre de ella.
pub(crate) fn asegurar_certificado(
    tx: &Transaction,
    llave: &Llave,
    empresa_id: &str,
    ficha: &Ficha,
    ahora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    let hay = tx
        .prepare("SELECT 1 FROM certificados WHERE empresa_id = ?1 AND vigente = 1")?
        .exists([empresa_id])?;
    if hay {
        return Ok(());
    }
    let id = Uuid::new_v4().to_string();
    let certificado = prueba::certificado(&ficha.nombre, &ficha.identificador, &mut azar())?;
    let lugar = Lugar::Certificado {
        empresa: empresa_id,
        id: &id,
    };
    tx.execute(
        "INSERT INTO certificados (id, empresa_id, der, llave_cifrada, vigente, creado_en)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)",
        params![
            id,
            empresa_id,
            certificado.der(),
            cifrar(llave, lugar, &certificado.llave_secreta()?)?,
            ahora.unix_timestamp()
        ],
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "pruebas_folios.rs"]
mod pruebas;
