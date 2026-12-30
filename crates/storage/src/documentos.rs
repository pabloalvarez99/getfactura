//! Los documentos de prueba: emitir y leer. Contrato fiscal, secciones 3, 4 y 6.

use std::collections::{HashMap, HashSet};

use getfactura_domain::{ErrorValidacion, Ficha, Item};
use getfactura_fiscal::{
    AutoridadPublica, Caf, Certificado, Correccion, Emisor, FormaDePago, Montos, Pedido,
    Referencia, Tipo, firmar, preparar,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, named_params, params};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use time::{Date, OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use crate::archivo::al_azar;
use crate::borradores::leer_fecha;
use crate::empresas::{buscar_actividades, buscar_empresa};
use crate::folios::{azar, la_llave_no_abre, leer_tipo};
use crate::llaves::{Llave, Llavero, Lugar, descifrar};
use crate::testigo::Situacion;
use crate::{
    Almacen, Busqueda, Creado, ErrorAlmacen, LIMITE, Pagina, Pendiente, desde_fila, escribir_en,
    no_se_entiende, para_buscar, testigo,
};

/// Lo que se pide para emitir. Los datos de la empresa salen de la base.
#[derive(Debug, Clone, PartialEq)]
pub struct Emision {
    /// La elige quien pide. Con la misma sale siempre el mismo documento.
    pub clave: String,
    /// De todo lo pedido: la misma clave con otro pedido se rechaza.
    pub pedido_hash: [u8; 32],
    pub borrador_id: Option<String>,
    pub tipo: Tipo,
    pub fecha: Date,
    pub receptor: Option<Ficha>,
    pub forma_de_pago: Option<FormaDePago>,
    pub items: Vec<Item>,
    pub descuento_global: Option<Decimal>,
    /// Solo en notas.
    pub corrige: Option<Corrige>,
}

/// Qué hace una nota con otro documento de la misma empresa.
#[derive(Debug, Clone, PartialEq)]
pub struct Corrige {
    pub documento_id: String,
    pub correccion: Correccion,
    pub razon: String,
}

/// Un documento de prueba, firmado en este equipo y sin enviar.
#[derive(Debug, Clone, PartialEq)]
pub struct Documento {
    pub id: String,
    pub tipo: Tipo,
    pub folio: u32,
    pub fecha: Date,
    pub borrador_id: Option<String>,
    /// RUT y nombre. Una boleta puede no llevar.
    pub receptor: Option<(String, String)>,
    pub neto: i64,
    pub exento: i64,
    pub iva: i64,
    pub total: i64,
    pub anulado_por: Option<AnuladoPor>,
    pub creado_en: i64,
}

/// La nota que anuló un documento. Si ni la anularon ni la rebajaron, sigue valiendo entera y el
/// documento está anulado. Las dos a la vez nunca.
#[derive(Debug, Clone, PartialEq)]
pub struct AnuladoPor {
    pub tipo: Tipo,
    pub folio: u32,
    /// Si a esa nota la anuló otra, que sigue valiendo entera.
    pub anulada: bool,
    /// Si ya no conserva todo su monto: el documento se debe de nuevo por esa parte.
    pub rebajada: bool,
}

impl Almacen {
    /// El que ya se hizo con esa clave, para no pedir nada más. También en pausa.
    pub fn ya_emitido(
        &self,
        empresa_id: &str,
        emision: &Emision,
    ) -> Result<Option<Documento>, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = self.con();
        prueba.terminar(&con, &mut prueba.estado())?;
        con_esa_clave(&con, empresa_id, emision)
    }

    /// Valida, toma el folio, timbra, firma y guarda en una sola transacción: si algo falla o se
    /// corta, no quedó nada y el folio sigue libre. El testigo se escribe antes y después de
    /// confirmar, y el documento sale solo con los dos.
    pub fn emitir(
        &self,
        empresa_id: &str,
        emision: &Emision,
        ahora: OffsetDateTime,
    ) -> Result<Creado<Documento>, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let mut con = self.con();
        let mut estado = prueba.estado();
        prueba.terminar(&con, &mut estado)?;
        if let Some(valor) = con_esa_clave(&con, empresa_id, emision)? {
            return Ok(Creado {
                valor,
                repetido: true,
            });
        }
        if estado.pausa.is_none()
            && let Situacion::Pausa(motivo) = testigo::mirar(&con, &prueba.ruta)?
        {
            // Cambiaron la base o el testigo con el programa abierto.
            estado.pausa = Some(motivo);
        }
        if estado.pausa.is_some() {
            return Err(ErrorAlmacen::EnPausa);
        }
        let id = escribir_en(&mut con, |tx| {
            let id = guardar(tx, empresa_id, emision, &*prueba.llavero, ahora)?;
            let antes: [u8; 16] = tx.query_row("SELECT marca FROM base", [], |f| f.get(0))?;
            tx.execute("UPDATE base SET marca = ?1", [al_azar::<16>()?])?;
            testigo::preparar(tx, &prueba.ruta, antes)?;
            Ok(id)
        })?;
        estado.sin_terminar = Some(Pendiente::Documento(id.clone()));
        prueba.terminar(&con, &mut estado)?;
        Ok(Creado {
            valor: buscar_documento(&con, empresa_id, &id, None)?,
            repetido: false,
        })
    }

    pub fn documento(&self, empresa_id: &str, id: &str) -> Result<Documento, ErrorAlmacen> {
        let (con, oculto) = self.con_y_oculto();
        buscar_documento(&con, empresa_id, id, oculto.as_deref())
    }

    /// El XML firmado, igual que cuando se guardó.
    pub fn documento_xml(&self, empresa_id: &str, id: &str) -> Result<Vec<u8>, ErrorAlmacen> {
        let (con, oculto) = self.con_y_oculto();
        con.query_row(
            "SELECT xml FROM documentos WHERE empresa_id = ?1 AND id = ?2 AND id IS NOT ?3",
            params![empresa_id, id, oculto],
            |f| f.get(0),
        )
        .optional()?
        .ok_or(ErrorAlmacen::NoEncontrado)
    }

    /// Del último al primero. Se busca por cliente o por el folio exacto.
    pub fn documentos(
        &self,
        empresa_id: &str,
        tipo: Option<Tipo>,
        buscar: &str,
        pagina: u32,
    ) -> Result<Pagina<Documento>, ErrorAlmacen> {
        let Busqueda {
            nombre,
            identificador,
        } = Busqueda::nueva(buscar);
        let (con, oculto) = self.con_y_oculto();
        let filas = con
            .prepare(&format!(
                "{DOCUMENTO} AND d.empresa_id = :empresa AND (:tipo IS NULL OR d.tipo = :tipo)
                     AND (instr(d.receptor_busqueda, :nombre) > 0 OR (:identificador <> '' AND
                         (instr(lower(d.receptor_rut), :identificador) > 0
                          OR CAST(d.folio AS TEXT) = :identificador)))
                 ORDER BY d.rowid DESC LIMIT :limite OFFSET :desde"
            ))?
            .query_map(
                named_params! {
                    ":empresa": empresa_id,
                    ":oculto": oculto,
                    ":tipo": tipo.map(Tipo::codigo),
                    ":nombre": nombre,
                    ":identificador": identificador,
                    ":limite": LIMITE,
                    ":desde": desde_fila(pagina),
                },
                |f| Ok(leer_documento(&con, empresa_id, oculto.as_deref(), f)),
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Pagina::cortar(filas.into_iter().collect::<Result<_, _>>()?))
    }
}

/// Un documento `d`, y la nota que lo anuló. `:oculto` es el que falta terminar.
const DOCUMENTO: &str = "SELECT d.id, d.tipo, d.folio, d.fecha, d.borrador_id, d.receptor_rut,
         d.receptor_nombre, d.neto, d.exento, d.iva, d.total, d.creado_en,
         n.id AS nota_id, n.tipo AS nota_tipo, n.folio AS nota_folio
     FROM documentos d
     LEFT JOIN documento_referencias r ON r.corregido_id = d.id AND r.correccion = 1
         AND r.documento_id IS NOT :oculto
     LEFT JOIN documentos n ON n.id = r.documento_id
     WHERE d.id IS NOT :oculto";

fn leer_documento(
    con: &Connection,
    empresa_id: &str,
    oculto: Option<&str>,
    fila: &Row,
) -> Result<Documento, ErrorAlmacen> {
    let receptor: Option<String> = fila.get("receptor_rut")?;
    let nota: Option<String> = fila.get("nota_id")?;
    Ok(Documento {
        id: fila.get("id")?,
        tipo: leer_tipo(fila.get("tipo")?)?,
        folio: fila.get("folio")?,
        fecha: leer_fecha(&fila.get::<_, String>("fecha")?)?,
        borrador_id: fila.get("borrador_id")?,
        receptor: match receptor {
            Some(rut) => Some((rut, fila.get("receptor_nombre")?)),
            None => None,
        },
        neto: fila.get("neto")?,
        exento: fila.get("exento")?,
        iva: fila.get("iva")?,
        total: fila.get("total")?,
        anulado_por: match nota {
            Some(nota) => {
                let cadena = leer_cadena(con, empresa_id, &nota, oculto)?;
                let (anulada, rebajada) = como_quedo(&cadena);
                Some(AnuladoPor {
                    tipo: leer_tipo(fila.get("nota_tipo")?)?,
                    folio: fila.get("nota_folio")?,
                    anulada,
                    rebajada,
                })
            }
            None => None,
        },
        creado_en: fila.get("creado_en")?,
    })
}

fn buscar_documento(
    con: &Connection,
    empresa_id: &str,
    id: &str,
    oculto: Option<&str>,
) -> Result<Documento, ErrorAlmacen> {
    con.query_row(
        &format!("{DOCUMENTO} AND d.empresa_id = :empresa AND d.id = :id"),
        named_params! {":empresa": empresa_id, ":id": id, ":oculto": oculto},
        |f| Ok(leer_documento(con, empresa_id, oculto, f)),
    )
    .optional()?
    .ok_or(ErrorAlmacen::NoEncontrado)?
}

/// El documento que ya salió con esta clave.
fn buscar_clave(
    con: &Connection,
    empresa_id: &str,
    emision: &Emision,
) -> Result<Option<String>, ErrorAlmacen> {
    let anterior: Option<(String, [u8; 32])> = con
        .query_row(
            "SELECT id, pedido_hash FROM documentos WHERE empresa_id = ?1 AND clave = ?2",
            [empresa_id, &emision.clave],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?;
    match anterior {
        Some((_, hash)) if hash != emision.pedido_hash => Err(ErrorAlmacen::ClaveConOtroCuerpo),
        otro => Ok(otro.map(|(id, _)| id)),
    }
}

fn con_esa_clave(
    con: &Connection,
    empresa_id: &str,
    emision: &Emision,
) -> Result<Option<Documento>, ErrorAlmacen> {
    buscar_clave(con, empresa_id, emision)?
        .map(|id| buscar_documento(con, empresa_id, &id, None))
        .transpose()
}

/// Todo lo que pasa dentro de la transacción. Devuelve el id nuevo.
fn guardar(
    tx: &Transaction,
    empresa_id: &str,
    emision: &Emision,
    llavero: &dyn Llavero,
    ahora: OffsetDateTime,
) -> Result<String, ErrorAlmacen> {
    let emisor = Emisor {
        ficha: buscar_empresa(tx, empresa_id)?.ficha,
        actividades: buscar_actividades(tx, empresa_id)?,
    };
    let corregido = match &emision.corrige {
        Some(corrige) => Some((corrige, buscar_corregido(tx, empresa_id, corrige, emision)?)),
        None => None,
    };
    let preparado = preparar(Pedido {
        tipo: emision.tipo,
        fecha: emision.fecha,
        emisor,
        receptor: emision.receptor.clone(),
        forma_de_pago: emision.forma_de_pago,
        items: emision.items.clone(),
        descuento_global: emision.descuento_global,
        referencia: corregido.as_ref().map(|(corrige, corregido)| Referencia {
            tipo: corregido.documento.tipo,
            folio: corregido.documento.folio,
            fecha: corregido.documento.fecha,
            correccion: corrige.correccion,
            razon: corrige.razon.clone(),
            origen: corregido.origen,
        }),
    })
    .map_err(ErrorAlmacen::Invalido)?;
    let montos = EnPesos::desde(preparado.montos())?;
    if let Some((corrige, corregido)) = &corregido {
        revisar_montos(
            tx,
            empresa_id,
            corregido,
            corrige.correccion,
            emision.tipo,
            &montos,
        )?;
    }

    // Desde aquí ya está validado: se toma el folio.
    let rut = &preparado.pedido().emisor.ficha.identificador;
    let (caf_id, folio, cifrada, autoridad) = tomar_folio(tx, empresa_id, rut, emision.tipo)?;
    let llave = llavero.leer()?.ok_or_else(la_llave_no_abre)?;
    let lugar = Lugar::Folios {
        empresa: empresa_id,
        id: &caf_id,
    };
    let secreto = descifrar(&llave, lugar, &cifrada).ok_or_else(la_llave_no_abre)?;
    let caf = Caf::leer(&secreto, &AutoridadPublica::abrir(&autoridad)?)?;
    let certificado = abrir_certificado(tx, empresa_id, &llave)?;
    let hora = PrimitiveDateTime::new(ahora.date(), ahora.time());
    let firmado = firmar(&preparado, folio, &caf, &certificado, hora, &mut azar())?;

    let id = Uuid::new_v4().to_string();
    let receptor = preparado.pedido().receptor.as_ref();
    tx.execute(
        "INSERT INTO documentos (id, empresa_id, rut_emisor, tipo, folio, caf_id, fecha, estado,
             borrador_id, receptor_rut, receptor_nombre, receptor_busqueda, neto, exento, iva,
             total, clave, pedido_hash, xml, creado_en)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'firmado', ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
             ?16, ?17, ?18, ?19)",
        params![
            id,
            empresa_id,
            rut,
            emision.tipo.codigo(),
            folio,
            caf_id,
            emision.fecha.to_string(),
            emision.borrador_id,
            receptor.map(|ficha| &ficha.identificador),
            receptor.map(|ficha| &ficha.nombre),
            receptor.map_or(String::new(), |ficha| para_buscar(&ficha.nombre)),
            montos.neto,
            montos.exento,
            montos.iva,
            montos.total,
            emision.clave,
            emision.pedido_hash,
            firmado.xml,
            ahora.unix_timestamp(),
        ],
    )?;
    if let Some((corrige, corregido)) = &corregido {
        tx.execute(
            "INSERT INTO documento_referencias
                 (documento_id, empresa_id, corregido_id, correccion)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                id,
                empresa_id,
                corregido.documento.id,
                corrige.correccion as i64
            ],
        )?;
    }
    Ok(id)
}

/// El rango, el folio, el CAF cifrado y la autoridad que lo firmó.
type Tomado = (String, u32, Vec<u8>, Vec<u8>);

/// Los folios se usan de menor a mayor.
fn tomar_folio(
    tx: &Transaction,
    empresa_id: &str,
    rut: &str,
    tipo: Tipo,
) -> Result<Tomado, ErrorAlmacen> {
    let tomado: Tomado = tx
        .query_row(
            "SELECT c.id, c.siguiente, c.llave_cifrada, a.publica
             FROM cafs c JOIN autoridades_prueba a ON a.id = c.autoridad_id AND a.vigente = 1
             WHERE c.empresa_id = ?1 AND c.rut = ?2 AND c.tipo = ?3 AND c.siguiente <= c.hasta
                 AND c.llave_cifrada IS NOT NULL
             ORDER BY c.desde LIMIT 1",
            params![empresa_id, rut, tipo.codigo()],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)),
        )
        .optional()?
        .ok_or(ErrorAlmacen::SinFolios(tipo))?;
    tx.execute(
        "UPDATE cafs SET siguiente = siguiente + 1 WHERE id = ?1",
        [&tomado.0],
    )?;
    Ok(tomado)
}

pub(crate) fn abrir_certificado(
    tx: &Transaction,
    empresa_id: &str,
    llave: &Llave,
) -> Result<Certificado, ErrorAlmacen> {
    let (id, der, cifrada): (String, Vec<u8>, Vec<u8>) = tx.query_row(
        "SELECT id, der, llave_cifrada FROM certificados WHERE empresa_id = ?1 AND vigente = 1",
        [empresa_id],
        |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)),
    )?;
    let lugar = Lugar::Certificado {
        empresa: empresa_id,
        id: &id,
    };
    let secreto = descifrar(llave, lugar, &cifrada).ok_or_else(la_llave_no_abre)?;
    Ok(Certificado::abrir(&der, &secreto)?)
}

struct Corregido {
    documento: Documento,
    /// La factura o boleta del comienzo, si lo que se corrige es una nota.
    origen: Tipo,
    origen_id: String,
}

fn no_va(codigo: &'static str, mensaje: impl Into<String>) -> ErrorAlmacen {
    ErrorAlmacen::Invalido(ErrorValidacion {
        codigo,
        mensaje: mensaje.into(),
    })
}

fn buscar_corregido(
    tx: &Transaction,
    empresa_id: &str,
    corrige: &Corrige,
    emision: &Emision,
) -> Result<Corregido, ErrorAlmacen> {
    let documento = match buscar_documento(tx, empresa_id, &corrige.documento_id, None) {
        Err(ErrorAlmacen::NoEncontrado) => {
            return Err(no_va(
                "referencia",
                "El documento que se corrige no está en esta empresa.",
            ));
        }
        otro => otro?,
    };
    if let Some(nota) = &documento.anulado_por {
        let quien = format!("{} N° {}", nota.tipo.nombre(), nota.folio);
        let mensaje = match corrige.correccion {
            Correccion::Anula if nota.anulada || nota.rebajada => Some(format!(
                "La nota que lo anuló {}. Para rebajarlo, haz una {} por monto.",
                if nota.anulada {
                    "ya no vale"
                } else {
                    "después se rebajó"
                },
                la_que_rebaja(documento.tipo).nombre()
            )),
            Correccion::Anula => Some(format!("Ese documento ya está anulado por la {quien}.")),
            // Regla nuestra: no se cobra más sobre algo anulado.
            _ if emision.tipo == Tipo::NotaDebito && !nota.anulada && !nota.rebajada => Some(
                format!("Ese documento está anulado por la {quien}: no lleva una nota de débito."),
            ),
            _ => None,
        };
        if let Some(mensaje) = mensaje {
            return Err(no_va("referencia", mensaje));
        }
    }
    let mismo = documento.receptor.as_ref().map(|(rut, _)| rut);
    if emision.receptor.as_ref().map(|ficha| &ficha.identificador) != mismo {
        return Err(no_va(
            "cliente",
            "La nota lleva el mismo cliente del documento que corrige.",
        ));
    }
    let mut id = documento.id.clone();
    let mut origen = documento.tipo;
    while origen.es_nota() {
        let (corregido, tipo): (String, u32) = tx.query_row(
            "SELECT d.id, d.tipo FROM documento_referencias r
             JOIN documentos d ON d.id = r.corregido_id WHERE r.documento_id = ?1",
            [&id],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )?;
        (id, origen) = (corregido, leer_tipo(tipo)?);
    }
    Ok(Corregido {
        documento,
        origen,
        origen_id: id,
    })
}

/// Una nota de crédito se rebaja con una de débito; lo demás, con una de crédito.
fn la_que_rebaja(tipo: Tipo) -> Tipo {
    match tipo {
        Tipo::NotaCredito => Tipo::NotaDebito,
        _ => Tipo::NotaCredito,
    }
}

struct EnPesos {
    neto: i64,
    exento: i64,
    iva: i64,
    total: i64,
}

/// Lo afecto con su IVA, y lo exento. El neto y el IVA van juntos: entre ellos puede cambiar un peso
/// por el redondeo.
type Partes = [i64; 2];

impl EnPesos {
    fn partes(&self) -> Partes {
        [self.neto + self.iva, self.exento]
    }

    fn desde(montos: &Montos) -> Result<EnPesos, ErrorAlmacen> {
        let pesos = |monto: Decimal| {
            monto
                .to_i64()
                .filter(|pesos| Decimal::from(*pesos) == monto)
                .ok_or_else(|| no_se_entiende("monto"))
        };
        Ok(EnPesos {
            neto: pesos(montos.neto)?,
            exento: pesos(montos.exento)?,
            iva: pesos(montos.iva)?,
            total: pesos(montos.total)?,
        })
    }
}

/// Anular repite los montos, y con todas las notas de la cadena, también las de otras notas, ningún
/// documento queda rebajado en más de lo que cobró, ni en lo afecto ni en lo exento.
fn revisar_montos(
    tx: &Transaction,
    empresa_id: &str,
    corregido: &Corregido,
    correccion: Correccion,
    tipo: Tipo,
    montos: &EnPesos,
) -> Result<(), ErrorAlmacen> {
    let suyo = &corregido.documento;
    let iguales = (montos.neto, montos.exento, montos.iva, montos.total)
        == (suyo.neto, suyo.exento, suyo.iva, suyo.total);
    if correccion == Correccion::Anula && !iguales {
        return Err(ErrorAlmacen::MontoNoCalza(
            "Una nota que anula lleva los mismos montos del documento.".into(),
        ));
    }
    let mut cadena = leer_cadena(tx, empresa_id, &corregido.origen_id, None)?;
    let antes = lo_que_vale(&cadena);
    let mut con_nota = |partes| {
        cadena.push(EnCadena {
            id: String::new(),
            corregido_id: Some(suyo.id.clone()),
            anula: correccion == Correccion::Anula,
            tipo,
            folio: 0,
            partes,
        });
        let vale = lo_que_vale(&cadena);
        cadena.pop();
        vale
    };
    let despues = con_nota(montos.partes());
    let malo = antes.iter().zip(&despues).position(|(queda, quedaria)| {
        (0..2).any(|parte| quedaria[parte] < 0 && quedaria[parte] < queda[parte])
    });
    let Some(malo) = malo else {
        return Ok(());
    };
    // Lo más que puede llevar: lo que queda en cada documento que esta nota rebaja.
    let con_un_peso = con_nota([1, 1]);
    let cabe = [0, 1].map(|parte| {
        let rebajados = antes.iter().zip(&con_un_peso);
        let rebajados = rebajados.filter(|(queda, quedaria)| quedaria[parte] < queda[parte]);
        rebajados.map(|(queda, _)| queda[parte].max(0)).min()
    });
    let propuesta = proponer(tipo, cabe.map(Option::unwrap_or_default), corregido.origen);
    let documento = &cadena[malo];
    Err(ErrorAlmacen::MontoNoCalza(if documento.id != suyo.id {
        format!(
            "Con esa nota, la {} N° {} quedaría rebajada en más de lo que se cobró. {}",
            documento.tipo.nombre(),
            documento.folio,
            propuesta.unwrap_or_else(|| "Ya no se le puede rebajar nada.".into())
        )
    } else if let Some(propuesta) = propuesta {
        let queda = por_partes(antes[malo].map(|parte| parte.max(0)), " con IVA");
        format!("La nota supera lo que queda por corregir de ese documento: {queda}. {propuesta}")
    } else {
        "No queda nada por corregir de ese documento.".into()
    }))
}

/// La nota más grande que cabe, con los precios que hay que escribir. Nada, si no cabe ninguna.
fn proponer(tipo: Tipo, [afecto, exento]: Partes, origen: Tipo) -> Option<String> {
    // Las boletas y sus notas llevan precios con IVA. Lo demás, sin: se busca el neto más grande
    // que con su IVA no se pasa, y puede faltar un peso.
    let con_iva = |neto: i64| neto + (neto * 19 + 50) / 100;
    let (precio, llega, iva) = if origen == Tipo::Boleta {
        (afecto, afecto, " con IVA")
    } else {
        let mut neto = afecto * 100 / 119 + 1;
        while con_iva(neto) > afecto {
            neto -= 1;
        }
        (neto, con_iva(neto), " más IVA")
    };
    if llega + exento == 0 {
        return None;
    }
    let falta = if llega < afecto {
        " Lo que falta es por el redondeo del IVA, y va en otra nota."
    } else {
        ""
    };
    Some(format!(
        "Haz una {} por monto de {}: {}.{falta}",
        tipo.nombre(),
        en_pesos(llega + exento),
        por_partes([precio, exento], iva)
    ))
}

fn por_partes([afecto, exento]: Partes, iva: &str) -> String {
    match (afecto, exento) {
        (_, 0) => en_pesos(afecto) + iva,
        (0, _) => en_pesos(exento) + " exento",
        _ => format!("{}{iva} y {} exento", en_pesos(afecto), en_pesos(exento)),
    }
}

/// `$ 1.190`.
fn en_pesos(monto: i64) -> String {
    let cifras = monto.to_string();
    let mut texto = String::from("$ ");
    for (lugar, cifra) in cifras.char_indices() {
        if lugar > 0 && (cifras.len() - lugar).is_multiple_of(3) {
            texto.push('.');
        }
        texto.push(cifra);
    }
    texto
}

struct EnCadena {
    id: String,
    corregido_id: Option<String>,
    /// Si anula lo que corrige.
    anula: bool,
    tipo: Tipo,
    folio: u32,
    partes: Partes,
}

/// Un documento y todas sus notas, cada una después de lo que corrige. `oculto` es el que falta
/// terminar.
fn leer_cadena(
    con: &Connection,
    empresa_id: &str,
    primero: &str,
    oculto: Option<&str>,
) -> Result<Vec<EnCadena>, ErrorAlmacen> {
    let filas = con
        .prepare(
            "WITH RECURSIVE cadena (id, corregido_id, anula, nivel) AS (
                 SELECT ?2, NULL, 0, 0
                 UNION ALL
                 SELECT r.documento_id, r.corregido_id, r.correccion = 1, cadena.nivel + 1
                 FROM cadena JOIN documento_referencias r
                     ON r.empresa_id = ?1 AND r.corregido_id = cadena.id
                         AND r.documento_id IS NOT ?3)
             SELECT d.id, cadena.corregido_id, cadena.anula, d.tipo, d.folio, d.neto + d.iva, d.exento
             FROM cadena JOIN documentos d ON d.id = cadena.id ORDER BY cadena.nivel",
        )?
        .query_map(params![empresa_id, primero, oculto], |f| {
            let partes = [f.get(5)?, f.get(6)?];
            Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?, f.get(4)?, partes))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let en_cadena = |(id, corregido_id, anula, tipo, folio, partes)| {
        Ok(EnCadena {
            id,
            corregido_id,
            anula,
            tipo: leer_tipo(tipo)?,
            folio,
            partes,
        })
    };
    filas.into_iter().map(en_cadena).collect()
}

/// Lo que vale cada uno con sus notas. Una anulada vale cero, así que anular no es un caso aparte:
/// si la que anuló deja de valer, lo de más arriba vuelve solo.
fn lo_que_vale(cadena: &[EnCadena]) -> Vec<Partes> {
    let lugares: HashMap<&str, usize> = cadena
        .iter()
        .enumerate()
        .map(|(lugar, documento)| (documento.id.as_str(), lugar))
        .collect();
    let mut vale: Vec<Partes> = cadena.iter().map(|documento| documento.partes).collect();
    // De la última nota hacia arriba: cuando le toca a una, las suyas ya están contadas.
    for (lugar, nota) in cadena.iter().enumerate().rev() {
        let corregido = nota.corregido_id.as_deref().and_then(|id| lugares.get(id));
        if let Some(&corregido) = corregido {
            let rebaja = nota.tipo == la_que_rebaja(cadena[corregido].tipo);
            let montos = vale[lugar];
            for (vale, monto) in vale[corregido].iter_mut().zip(montos) {
                *vale += if rebaja { -monto } else { monto };
            }
        }
    }
    vale
}

/// Si el primero está anulado, y si no, si lo rebajaron. Anula solo una nota que vale entera: ni
/// anulada ni rebajada.
fn como_quedo(cadena: &[EnCadena]) -> (bool, bool) {
    let vale = lo_que_vale(cadena);
    let mut anulados = HashSet::new();
    let mut quedo = (false, false);
    for (documento, vale) in cadena.iter().zip(vale).rev() {
        let anulada = anulados.contains(documento.id.as_str());
        let rebajada = !anulada && (0..2).any(|parte| vale[parte] < documento.partes[parte]);
        if documento.anula && !anulada && !rebajada {
            anulados.extend(documento.corregido_id.as_deref());
        }
        quedo = (anulada, rebajada);
    }
    quedo
}

#[cfg(test)]
#[path = "pruebas_documentos.rs"]
mod pruebas;
