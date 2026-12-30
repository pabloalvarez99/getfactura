//! Cargar una planilla ya leída: lo que se crearía, crearlo todo o nada, y descartarlo.
//! Contrato de la tanda B, sección 2.

use std::collections::HashMap;

use getfactura_domain::planilla::{DocumentoLeido, EnFila, Lectura};
use getfactura_domain::{Contenido, Item, Totales, calcular, perfil};
use rusqlite::{Connection, OptionalExtension, params};
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};
use time::{Date, Month};
use uuid::Uuid;

use crate::borradores::insertar_borrador;
use crate::clientes::buscar_cliente;
use crate::empresas::buscar_empresa;
use crate::{Almacen, Cliente, Creado, ErrorAlmacen, Repeticion};

/// Lo que se carga: la planilla leída, si se eligió repetir lo ya cargado, y el día de hoy.
#[derive(Debug, Clone, PartialEq)]
pub struct Carga {
    pub lectura: Lectura,
    pub repetir: bool,
    pub hoy: Date,
}

/// Lo que se ve antes de crear.
#[derive(Debug, Clone, PartialEq)]
pub struct Revision {
    pub filas: usize,
    /// Vacío si hay errores.
    pub documentos: Vec<PorCrear>,
    /// Cuántos borradores se crearían, y lo que suman.
    pub se_crean: usize,
    pub total: Decimal,
    /// Las que ya trajeron alguno de estos, o uno parecido. La última primero.
    pub cargas: Vec<CargaAnterior>,
    pub avisos: Vec<EnFila>,
    pub errores: Vec<EnFila>,
    /// `None` si hay errores.
    pub huella: Option<[u8; 32]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PorCrear {
    pub nombre: String,
    pub desde: u32,
    pub hasta: u32,
    pub cliente: Cliente,
    /// Con la fecha ya resuelta.
    pub contenido: Contenido,
    pub totales: Totales,
    pub situacion: Situacion,
    pub se_crea: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Situacion {
    Nuevo,
    /// Una venta igual, de otra carga. Cada una de antes calza con una sola de ahora: si vienen
    /// más, las que sobran son nuevas.
    YaCargado {
        planilla_id: String,
        creada_en: i64,
        /// El borrador que se creó esa vez está descartado.
        descartado: bool,
    },
    /// Mismo cliente y mismo nombre, con otros datos. Se crea.
    Parecido {
        planilla_id: String,
        creada_en: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CargaAnterior {
    pub planilla_id: String,
    pub creada_en: i64,
    /// Cuántos creó.
    pub borradores: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanillaCreada {
    pub planilla_id: String,
    /// En el orden de la planilla.
    pub borradores: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Descartados {
    pub descartados: u32,
    /// Los que alguien ya cambió, o que ya tienen un documento.
    pub dejados: u32,
}

impl Almacen {
    /// No guarda nada.
    pub fn revisar_planilla(
        &self,
        empresa_id: &str,
        carga: Carga,
    ) -> Result<Revision, ErrorAlmacen> {
        Ok(armar(&self.con(), empresa_id, carga)?.0)
    }

    /// Todo o nada. `huella` es la de la revisión que la persona vio: si hoy saldría otra cosa,
    /// no se crea.
    pub fn crear_de_planilla(
        &self,
        empresa_id: &str,
        carga: Carga,
        huella: &[u8; 32],
        repeticion: &Repeticion,
        ahora: i64,
    ) -> Result<Creado<PlanillaCreada>, ErrorAlmacen> {
        self.crear_una_vez(
            repeticion,
            ahora,
            |tx| {
                let (revision, leidos) = armar(tx, empresa_id, carga)?;
                if let Some(error) = revision.errores.first() {
                    return Err(ErrorAlmacen::PlanillaInvalida(error.to_string()));
                }
                if revision.huella.as_ref() != Some(huella) {
                    return Err(ErrorAlmacen::PlanillaCambio);
                }
                if revision.se_crean == 0 {
                    return Err(ErrorAlmacen::PlanillaRepetida);
                }
                let planilla_id = Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO planillas (id, empresa_id, usuario_id, creada_en)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![planilla_id, empresa_id, repeticion.usuario_id, ahora],
                )?;
                let mut anotar = tx.prepare(
                    "INSERT INTO planilla_borradores
                         (borrador_id, empresa_id, planilla_id, version, documento, huella)
                     SELECT id, empresa_id, ?2, version, ?3, ?4 FROM borradores WHERE id = ?1",
                )?;
                let todos = revision.documentos.iter().zip(leidos);
                for (documento, leido) in todos.filter(|(documento, _)| documento.se_crea) {
                    let id = insertar_borrador(tx, empresa_id, &documento.contenido, ahora)?;
                    anotar.execute(params![id, planilla_id, documento.nombre, leido])?;
                }
                Ok(planilla_id)
            },
            |tx, planilla_id| {
                let borradores = tx
                    .prepare(
                        "SELECT borrador_id FROM planilla_borradores
                         WHERE planilla_id = ?1 ORDER BY rowid",
                    )?
                    .query_map([planilla_id], |f| f.get(0))?
                    .collect::<Result<_, _>>()?;
                Ok(PlanillaCreada {
                    planilla_id: planilla_id.to_string(),
                    borradores,
                })
            },
        )
    }

    /// Solo los que siguen como se crearon y sin ningún documento. Repetirla no cambia nada.
    pub fn descartar_planilla(
        &self,
        empresa_id: &str,
        planilla_id: &str,
        ahora: i64,
    ) -> Result<Descartados, ErrorAlmacen> {
        self.escribir(|tx| {
            let esta = tx
                .prepare("SELECT 1 FROM planillas WHERE empresa_id = ?1 AND id = ?2")?
                .exists([empresa_id, planilla_id])?;
            if !esta {
                return Err(ErrorAlmacen::NoEncontrado);
            }
            tx.execute(
                "UPDATE borradores SET estado = 'descartado', version = version + 1,
                     actualizado_en = ?2
                 WHERE estado = 'borrador'
                   AND (id, version) IN (SELECT borrador_id, version FROM planilla_borradores
                       WHERE planilla_id = ?1)
                   AND id NOT IN (SELECT borrador_id FROM documentos
                       WHERE borrador_id IS NOT NULL)",
                params![planilla_id, ahora],
            )?;
            // `changes()` son los que cambió la orden de arriba.
            let hecho = tx.query_row(
                "SELECT changes(), count(*) FROM planilla_borradores pb JOIN borradores b
                     ON b.id = pb.borrador_id
                 WHERE pb.planilla_id = ?1 AND b.estado <> 'descartado'",
                [planilla_id],
                |f| {
                    Ok(Descartados {
                        descartados: f.get(0)?,
                        dejados: f.get(1)?,
                    })
                },
            )?;
            Ok(hecho)
        })
    }
}

/// Lo que saldría hoy, y la huella de lo leído de cada documento.
fn armar(
    con: &Connection,
    empresa_id: &str,
    carga: Carga,
) -> Result<(Revision, Vec<[u8; 32]>), ErrorAlmacen> {
    let empresa = buscar_empresa(con, empresa_id)?;
    let perfil = perfil(&empresa.pais).map_err(ErrorAlmacen::Invalido)?;
    let mut lectura = carga.lectura;
    let clientes = buscar_clientes(con, empresa_id, &mut lectura)?;
    let mut revision = Revision {
        filas: lectura.filas,
        documentos: Vec::new(),
        se_crean: 0,
        total: Decimal::ZERO,
        cargas: Vec::new(),
        avisos: lectura.avisos,
        errores: lectura.errores,
        huella: None,
    };
    if !revision.errores.is_empty() {
        return Ok((revision, Vec::new()));
    }
    let huellas: Vec<_> = lectura.documentos.iter().map(huella_de_lo_leido).collect();
    let mut anteriores = Anteriores::nuevas(con, empresa_id);
    let ya_cargados = anteriores.contar(&lectura.documentos, &huellas)?;
    let avisos = avisar_iguales(&lectura.documentos, &huellas, &ya_cargados, carga.repetir);
    revision.avisos.extend(avisos);
    let lejanas = lectura.documentos.iter().filter_map(|documento| {
        let lejana = a_mas_de_un_año(documento.fecha?, carga.hoy);
        lejana.then(|| EnFila {
            fila: documento.fila_fecha,
            columna: Some("fecha".into()),
            mensaje: "está a más de un año de hoy. Revisa el año.".into(),
        })
    });
    revision.avisos.extend(lejanas);
    revision.avisos.sort_by_key(|aviso| aviso.fila);
    let mut todo = Huella::default();
    todo.texto(empresa_id);
    todo.texto(if carga.repetir { "todos" } else { "nuevos" });
    for (leido, ya_cargado) in lectura.documentos.into_iter().zip(ya_cargados) {
        let cliente = clientes
            .get(&leido.rut)
            .ok_or(ErrorAlmacen::ClienteInvalido)?;
        let situacion = match ya_cargado {
            Some(ya) => ya,
            None => anteriores.parecido(&leido.nombre, &cliente.id)?,
        };
        let documento = PorCrear {
            se_crea: carga.repetir || !matches!(situacion, Situacion::YaCargado { .. }),
            situacion,
            totales: calcular(perfil, &leido.items, None).map_err(ErrorAlmacen::Invalido)?,
            contenido: Contenido {
                cliente_id: Some(cliente.id.clone()),
                fecha: Some(leido.fecha.unwrap_or(carga.hoy)),
                notas: leido.notas,
                descuento_global: None,
                items: leido.items,
            },
            cliente: cliente.clone(),
            nombre: leido.nombre,
            desde: leido.desde,
            hasta: leido.hasta,
        };
        if documento.se_crea {
            revision.se_crean += 1;
            revision.total += documento.totales.total;
        }
        todo.por_crear(&documento);
        revision.documentos.push(documento);
    }
    revision.cargas = anteriores.cargas()?;
    revision.huella = Some(todo.terminar());
    Ok((revision, huellas))
}

/// Por RUT. Un RUT de nadie queda como error, en su fila.
fn buscar_clientes(
    con: &Connection,
    empresa_id: &str,
    lectura: &mut Lectura,
) -> Result<HashMap<String, Cliente>, ErrorAlmacen> {
    let mut clientes = HashMap::new();
    let mut buscar =
        con.prepare("SELECT id FROM clientes WHERE empresa_id = ?1 AND identificador = ?2")?;
    for documento in &lectura.documentos {
        if clientes.contains_key(&documento.rut) {
            continue;
        }
        let id: Option<String> = buscar
            .query_row([empresa_id, &documento.rut], |f| f.get(0))
            .optional()?;
        match id {
            Some(id) => {
                let cliente = buscar_cliente(con, empresa_id, &id)?;
                clientes.insert(documento.rut.clone(), cliente);
            }
            None => lectura.errores.push(EnFila {
                fila: Some(documento.fila_rut),
                columna: Some("rut".into()),
                mensaje: "no hay un cliente con ese RUT. Créalo primero.".into(),
            }),
        }
    }
    lectura.errores.sort_by_key(|error| error.fila);
    Ok(clientes)
}

fn a_mas_de_un_año(una: Date, otra: Date) -> bool {
    let (antes, despues) = (una.min(otra), una.max(otra));
    let año = antes.year() + 1;
    // El 29 de febrero cumple el 1 de marzo. Después del 9999 no hay nada.
    let cumple = antes
        .replace_year(año)
        .or_else(|_| Date::from_calendar_date(año, Month::March, 1))
        .unwrap_or(Date::MAX);
    despues > cumple
}

/// Dónde está cada grupo de documentos que dicen lo mismo, en el orden de la planilla.
fn grupos(huellas: &[[u8; 32]]) -> HashMap<[u8; 32], Vec<usize>> {
    let mut grupos: HashMap<_, Vec<usize>> = HashMap::new();
    for (lugar, huella) in huellas.iter().enumerate() {
        grupos.entry(*huella).or_default().push(lugar);
    }
    grupos
}

/// Dos ventas iguales se crean las dos, y se dice: puede ser la misma, escrita dos veces.
fn avisar_iguales(
    documentos: &[DocumentoLeido],
    huellas: &[[u8; 32]],
    ya_cargados: &[Option<Situacion>],
    repetir: bool,
) -> Vec<EnFila> {
    let mut avisos = Vec::new();
    for lugares in grupos(huellas).into_values() {
        // Si no se crea ninguno, no hay nada que decidir.
        if !repetir && lugares.iter().all(|i| ya_cargados[*i].is_some()) {
            continue;
        }
        let primero = &documentos[lugares[0]];
        let filas = if primero.desde == primero.hasta {
            format!("la fila {}", primero.desde)
        } else {
            format!("las filas {} a {}", primero.desde, primero.hasta)
        };
        avisos.extend(lugares[1..].iter().map(|i| EnFila {
            fila: Some(documentos[*i].desde),
            columna: Some("documento".into()),
            mensaje: format!(
                "dice lo mismo que el de {filas}. Si son dos ventas, está bien. Si es la misma, \
                 quita una."
            ),
        }));
    }
    avisos
}

/// Un borrador que salió de otra carga.
struct Anterior {
    nombre: String,
    planilla_id: String,
    creada_en: i64,
    descartado: bool,
}

/// Lo que ya se cargó en esta empresa.
struct Anteriores<'c> {
    con: &'c Connection,
    empresa_id: &'c str,
    /// Las planillas que salieron en cada pregunta.
    tocadas: HashMap<String, i64>,
}

impl<'c> Anteriores<'c> {
    fn nuevas(con: &'c Connection, empresa_id: &'c str) -> Self {
        Anteriores {
            con,
            empresa_id,
            tocadas: HashMap::new(),
        }
    }

    /// Los que ya se cargaron. Se cuentan: dos ventas iguales de ahora necesitan dos de antes.
    /// Primero calzan las del mismo nombre, para que la nueva sea la que se agregó.
    fn contar(
        &mut self,
        documentos: &[DocumentoLeido],
        huellas: &[[u8; 32]],
    ) -> Result<Vec<Option<Situacion>>, ErrorAlmacen> {
        let mut calzan: Vec<Option<Situacion>> = vec![None; documentos.len()];
        for (huella, lugares) in grupos(huellas) {
            let mut quedan = self.iguales(&huella)?;
            for por_nombre in [true, false] {
                for i in &lugares {
                    let nombre = &documentos[*i].nombre;
                    let cual = quedan
                        .iter()
                        .position(|anterior| !por_nombre || anterior.nombre == *nombre);
                    if calzan[*i].is_none()
                        && let Some(cual) = cual
                    {
                        let anterior = quedan.remove(cual);
                        calzan[*i] = Some(Situacion::YaCargado {
                            planilla_id: anterior.planilla_id,
                            creada_en: anterior.creada_en,
                            descartado: anterior.descartado,
                        });
                    }
                }
            }
        }
        Ok(calzan)
    }

    /// Los que no están descartados primero, y de ellos el último.
    fn iguales(&mut self, huella: &[u8; 32]) -> Result<Vec<Anterior>, ErrorAlmacen> {
        let iguales: Vec<Anterior> = self
            .con
            .prepare_cached(
                "SELECT pb.documento, p.id, p.creada_en, b.estado = 'descartado' AS descartado
                 FROM planilla_borradores pb
                 JOIN planillas p ON p.id = pb.planilla_id
                 JOIN borradores b ON b.id = pb.borrador_id
                 WHERE pb.empresa_id = ?1 AND pb.huella = ?2
                 ORDER BY descartado, pb.rowid DESC",
            )?
            .query_map(params![self.empresa_id, huella], |f| {
                Ok(Anterior {
                    nombre: f.get(0)?,
                    planilla_id: f.get(1)?,
                    creada_en: f.get(2)?,
                    descartado: f.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let planillas = iguales.iter().map(|a| (a.planilla_id.clone(), a.creada_en));
        self.tocadas.extend(planillas);
        Ok(iguales)
    }

    /// Se pregunta cuando ya se sabe que no hay uno igual.
    fn parecido(&mut self, nombre: &str, cliente_id: &str) -> Result<Situacion, ErrorAlmacen> {
        let filas: Vec<(String, i64)> = self
            .con
            .prepare_cached(
                "SELECT p.id, p.creada_en
                 FROM planilla_borradores pb
                 JOIN planillas p ON p.id = pb.planilla_id
                 JOIN borradores b ON b.id = pb.borrador_id
                 WHERE pb.empresa_id = ?1 AND pb.documento = ?2 AND b.cliente_id = ?3
                 ORDER BY p.rowid DESC",
            )?
            .query_map([self.empresa_id, nombre, cliente_id], |f| {
                Ok((f.get(0)?, f.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        let ultima = filas.first().cloned();
        self.tocadas.extend(filas);
        Ok(match ultima {
            Some((planilla_id, creada_en)) => Situacion::Parecido {
                planilla_id,
                creada_en,
            },
            None => Situacion::Nuevo,
        })
    }

    fn cargas(self) -> Result<Vec<CargaAnterior>, ErrorAlmacen> {
        let mut contar = self
            .con
            .prepare("SELECT count(*) FROM planilla_borradores WHERE planilla_id = ?1")?;
        let mut cargas = self
            .tocadas
            .into_iter()
            .map(|(planilla_id, creada_en)| {
                Ok(CargaAnterior {
                    borradores: contar.query_row([&planilla_id], |f| f.get(0))?,
                    planilla_id,
                    creada_en,
                })
            })
            .collect::<Result<Vec<_>, ErrorAlmacen>>()?;
        cargas.sort_by(|a, b| (b.creada_en, &b.planilla_id).cmp(&(a.creada_en, &a.planilla_id)));
        Ok(cargas)
    }
}

/// SHA-256 de varios datos, cada uno con su largo: así dos listas distintas nunca se juntan igual.
#[derive(Default)]
struct Huella(Sha256);

impl Huella {
    fn texto(&mut self, texto: &str) {
        self.0.update((texto.len() as u64).to_be_bytes());
        self.0.update(texto);
    }

    fn numero(&mut self, valor: impl ToString) {
        self.texto(&valor.to_string());
    }

    /// Por su valor: `1,5` y `1,50` son lo mismo.
    fn items(&mut self, items: &[Item]) {
        self.numero(items.len());
        for item in items {
            self.texto(&item.descripcion);
            self.numero(item.cantidad.normalize());
            self.numero(item.precio_unitario.normalize());
            self.texto(&item.impuesto);
        }
    }

    fn por_crear(&mut self, documento: &PorCrear) {
        let PorCrear {
            nombre,
            cliente,
            contenido,
            totales,
            situacion,
            // Sale de la situación y de si se eligió repetir.
            se_crea: _,
            desde: _,
            hasta: _,
        } = documento;
        self.texto(nombre);
        self.texto(&cliente.id);
        self.numero(cliente.version);
        let ficha = &cliente.ficha;
        for dato in [
            &ficha.identificador,
            &ficha.nombre,
            &ficha.actividad,
            &ficha.direccion,
            &ficha.localidad,
            &ficha.correo,
            &ficha.telefono,
        ] {
            self.texto(dato);
        }
        self.texto(&contenido.fecha.map_or(String::new(), |f| f.to_string()));
        self.texto(&contenido.notas);
        self.items(&contenido.items);
        for monto in [totales.neto, totales.exento, totales.total] {
            self.numero(monto);
        }
        self.texto(match situacion {
            Situacion::Nuevo => "nuevo",
            Situacion::YaCargado { .. } => "ya cargado",
            Situacion::Parecido { .. } => "parecido",
        });
    }

    fn terminar(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

/// Solo lo que dice la planilla, sin el nombre del documento. Una fecha vacía queda vacía: mañana
/// la misma planilla sigue siendo la misma.
fn huella_de_lo_leido(leido: &DocumentoLeido) -> [u8; 32] {
    let mut huella = Huella::default();
    huella.texto(&leido.rut);
    huella.texto(&leido.fecha.map_or(String::new(), |f| f.to_string()));
    huella.texto(&leido.notas);
    huella.items(&leido.items);
    huella.terminar()
}

#[cfg(test)]
#[path = "pruebas_planillas.rs"]
mod pruebas;
