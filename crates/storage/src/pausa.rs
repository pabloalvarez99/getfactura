//! La pausa: cuando la base puede no tener los últimos documentos, se ve todo y no se emite.
//! Contrato fiscal, secciones 4 y 5.

use std::path::Path;

use getfactura_domain::{ErrorValidacion, perfil};
use rusqlite::{Connection, Transaction, params};
use time::OffsetDateTime;

use crate::archivo::{al_azar, exigir_sana};
use crate::envios::cambiar_por_copia;
use crate::folios::{la_llave_abre, leer_tipo};
use crate::testigo::{self, Motivo, UltimoFolio};
use crate::{Almacen, ErrorAlmacen};

/// Tiene 9 cifras: con más, es un error al escribir.
const MAYOR_FOLIO: u32 = 999_999_999;

#[derive(Debug, Clone, PartialEq)]
pub struct Pausa {
    /// Para la persona.
    pub mensaje: String,
    /// Lo que se sabe: para reanudar hay que decir estos folios, u otros mayores. Trae datos de
    /// todas las empresas: a cada persona se le muestra solo lo de las suyas.
    pub conocidos: Vec<Conocido>,
    /// Puede faltar algo en `conocidos`, y `reanudar` da `TestigoNoSeLee`.
    pub testigo_no_se_lee: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conocido {
    /// La que pidió estos folios. `None` si no se sabe: que otra tenga el mismo RUT no los hace
    /// suyos.
    pub empresa_id: Option<String>,
    /// Con folio 0, los pidió y aquí no se ha usado ninguno: en otra copia pudo ser que sí.
    pub ultimo: UltimoFolio,
}

impl Almacen {
    /// `None` si se puede emitir.
    pub fn pausa(&self) -> Result<Option<Pausa>, ErrorAlmacen> {
        let Some(prueba) = &self.prueba else {
            return Ok(None);
        };
        let con = self.con();
        let Some(motivo) = prueba.estado().pausa else {
            return Ok(None);
        };
        let mut mensaje = "Esta copia puede no tener tus últimos documentos. Dinos el último \
                           folio que usaste de cada tipo."
            .to_string();
        if matches!(
            motivo,
            Motivo::SinTestigo | Motivo::OtroArchivo | Motivo::OtroEquipo
        ) {
            mensaje += " No sigas si la otra copia todavía se usa: repetirían folios.";
        }
        if !matches!(la_llave_abre(&con, &*prueba.llavero), Ok(true)) {
            mensaje += " Además, la llave de este equipo no abre lo que había: si la tienes en \
                        otro lugar, ponla y abre de nuevo. Si sigues sin ella, los folios sin \
                        usar se pierden y se piden otros.";
        }
        let testigo_no_se_lee = testigo::no_deja_leer(&prueba.ruta);
        if testigo_no_se_lee {
            mensaje = format!("{mensaje} {}", ErrorAlmacen::TestigoNoSeLee);
        }
        Ok(Some(Pausa {
            mensaje,
            conocidos: con_su_empresa(&con, &prueba.ruta)?,
            testigo_no_se_lee,
        }))
    }

    /// Vuelve a emitir, después de los folios que la persona dice que usó. Lo que se salta queda
    /// en `folios_perdidos`.
    pub fn reanudar(
        &self,
        usados: &[UltimoFolio],
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorAlmacen> {
        let prueba = self.prueba()?;
        let mut con = self.con();
        let mut estado = prueba.estado();
        let Some(motivo) = estado.pausa else {
            return Err(folio_que_no_va(
                "No hay nada que reanudar: ya se pueden hacer documentos.".into(),
            ));
        };
        // Escrito de otra forma no saltaría los folios de nadie.
        let chile = perfil("CL").map_err(ErrorAlmacen::Invalido)?;
        for usado in usados {
            if (chile.validar_identificador)(&usado.rut).as_ref() != Ok(&usado.rut) {
                return Err(folio_que_no_va(
                    "El RUT va sin puntos y con su dígito, como 11111111-1.".into(),
                ));
            }
        }
        exigir_sana(&con)?;
        if testigo::no_deja_leer(&prueba.ruta) {
            return Err(ErrorAlmacen::TestigoNoSeLee);
        }
        for conocido in testigo::conocidos(&con, &prueba.ruta)? {
            let dicho = usados.iter().any(|u| {
                (&u.rut, u.tipo) == (&conocido.rut, conocido.tipo) && u.folio >= conocido.folio
            });
            if !dicho {
                return Err(folio_que_no_va(format!(
                    "El último folio de {} del RUT {} tiene que ser {} o más.",
                    conocido.tipo.nombre().to_lowercase(),
                    conocido.rut,
                    conocido.folio
                )));
            }
        }
        if usados.iter().any(|u| u.folio > MAYOR_FOLIO) {
            return Err(folio_que_no_va(
                "Ese folio es demasiado grande. Revísalo.".into(),
            ));
        }
        // Si no se puede leer la llave, no se sabe si sirve: no se pierde nada por eso.
        let abre = la_llave_abre(&con, &*prueba.llavero)?;

        let tx = con.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (hora, ahora) = (ahora, ahora.unix_timestamp());
        for usado in usados {
            saltar(&tx, usado, motivo, ahora)?;
        }
        if !abre {
            soltar_llaves(&tx, ahora)?;
        }
        let anotada: bool = tx.query_row("SELECT copia_anotada FROM base", [], |f| f.get(0))?;
        if motivo.es_copia() && !anotada {
            cambiar_por_copia(&tx, hora)?;
        }
        tx.execute(
            "UPDATE base SET marca = ?1, pausa = 0, copia_anotada = 0",
            [al_azar::<16>()?],
        )?;
        tx.commit()?;
        // Sin «preparando»: si se corta aquí, el testigo no calza y vuelve a la pausa.
        testigo::terminar(&con, &prueba.ruta)
            .map_err(|error| ErrorAlmacen::SinTerminar(error.detalle()))?;
        estado.pausa = None;
        Ok(())
    }
}

/// Todo lo que se sabe usado, y lo que se pidió y no se ha usado, con quién lo pidió.
fn con_su_empresa(con: &Connection, ruta: &Path) -> Result<Vec<Conocido>, ErrorAlmacen> {
    // Cada RUT tiene folios de una sola empresa.
    let pedidos: Vec<(String, u32, String)> = con
        .prepare("SELECT DISTINCT rut, tipo, empresa_id FROM cafs")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut ultimos = testigo::conocidos(con, ruta)?;
    for (rut, tipo, _) in &pedidos {
        let tipo = leer_tipo(*tipo)?;
        if !ultimos.iter().any(|u| (&u.rut, u.tipo) == (rut, tipo)) {
            ultimos.push(UltimoFolio {
                rut: rut.clone(),
                tipo,
                folio: 0,
            });
        }
    }
    ultimos.sort_by(|a, b| (&a.rut, a.tipo.codigo()).cmp(&(&b.rut, b.tipo.codigo())));
    let ajenos = testigo::ruts_de_otra_base(con, ruta)?;
    let conocido = |ultimo: UltimoFolio| {
        let suya = pedidos.iter().find(|(rut, ..)| *rut == ultimo.rut);
        Conocido {
            empresa_id: suya
                .filter(|_| !ajenos.contains(&ultimo.rut))
                .map(|(.., empresa)| empresa.clone()),
            ultimo,
        }
    };
    Ok(ultimos.into_iter().map(conocido).collect())
}

fn folio_que_no_va(mensaje: String) -> ErrorAlmacen {
    ErrorAlmacen::Invalido(ErrorValidacion {
        codigo: "folios",
        mensaje,
    })
}

/// Deja como perdido todo lo que no se usó hasta `usado`, y lo que sigue parte después.
fn saltar(
    tx: &Transaction,
    usado: &UltimoFolio,
    motivo: Motivo,
    ahora: i64,
) -> Result<(), ErrorAlmacen> {
    let (rut, tipo) = (&usado.rut, usado.tipo.codigo());
    let rangos: Vec<(String, u32, u32)> = tx
        .prepare(
            "SELECT id, siguiente, min(hasta, ?3) FROM cafs
             WHERE rut = ?1 AND tipo = ?2 AND siguiente <= min(hasta, ?3)",
        )?
        .query_map(params![rut, tipo, usado.folio], |f| {
            Ok((f.get(0)?, f.get(1)?, f.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    for (caf, desde, hasta) in rangos {
        perder(tx, rut, tipo, (desde, hasta), motivo, ahora)?;
        tx.execute(
            "UPDATE cafs SET siguiente = ?2 WHERE id = ?1",
            params![caf, hasta + 1],
        )?;
    }
    let tope: u32 = tx.query_row(
        "SELECT coalesce(max(hasta), 0) FROM (
             SELECT hasta FROM cafs WHERE rut = ?1 AND tipo = ?2
             UNION ALL SELECT hasta FROM folios_perdidos WHERE rut = ?1 AND tipo = ?2)",
        params![rut, tipo],
        |f| f.get(0),
    )?;
    if usado.folio > tope {
        perder(tx, rut, tipo, (tope + 1, usado.folio), motivo, ahora)?;
    }
    Ok(())
}

fn perder(
    con: &Connection,
    rut: &str,
    tipo: u32,
    (desde, hasta): (u32, u32),
    motivo: Motivo,
    ahora: i64,
) -> Result<(), ErrorAlmacen> {
    con.execute(
        "INSERT INTO folios_perdidos (rut, tipo, desde, hasta, motivo, creado_en)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![rut, tipo, desde, hasta, motivo.como_texto(), ahora],
    )?;
    Ok(())
}

/// Nadie puede abrirlas ya. La autoridad queda, sin su llave, para revisar los documentos de antes.
/// Al pedir folios se crean otras.
fn soltar_llaves(tx: &Transaction, ahora: i64) -> Result<(), ErrorAlmacen> {
    let sobran: Vec<(String, u32, u32, u32)> = tx
        .prepare("SELECT rut, tipo, siguiente, hasta FROM cafs WHERE siguiente <= hasta")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)))?
        .collect::<Result<_, _>>()?;
    for (rut, tipo, desde, hasta) in sobran {
        perder(tx, &rut, tipo, (desde, hasta), Motivo::SinLlave, ahora)?;
    }
    tx.execute_batch(
        "UPDATE cafs SET siguiente = hasta + 1, llave_cifrada = NULL;
         UPDATE certificados SET vigente = 0, llave_cifrada = NULL;
         UPDATE autoridades_prueba SET vigente = 0, llave_cifrada = NULL;",
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "pruebas_pausa.rs"]
mod pruebas;
#[cfg(test)]
#[path = "pruebas_modelo.rs"]
mod pruebas_modelo;
