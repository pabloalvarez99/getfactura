//! Cargar una planilla: revisarla, crear sus borradores y descartarlos. Contrato de la tanda B,
//! sección 2.
use getfactura_domain::Accion::Editar;
use getfactura_domain::Moneda;
use getfactura_domain::planilla::{EnFila, leer_planilla};
use getfactura_fiscal::desde_base64;
use getfactura_storage::{
    Carga, CargaAnterior, Creado, Descartados, PorCrear, Revision, Situacion,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::borradores::{ClienteResumido, ItemVisto, escribir_fecha, monto};
use crate::entrada::leer_json;
use crate::formas::instante;
use crate::{Acceso, Archivo, Clave, ErrorMotor, Motor, avisos};

/// Los errores que se muestran. De los demás se dice cuántos son.
const ERRORES: usize = 100;

/// Con `precio` al final, como aconseja el contrato, y la marca con que Excel reconoce las tildes.
fn ejemplo(uno: &str, otro: &str) -> String {
    format!(
        "\u{feff}documento;rut;fecha;descripcion;cantidad;exento;notas;precio\r\n\
         1;{uno};;Harina 25 kg;3;no;Entregar en la mañana;15.990\r\n\
         1;{uno};;Azúcar 1 kg;10;no;;1.190\r\n\
         2;{otro};;Arriendo de salón;1;sí;;120.000\r\n"
    )
}

/// Los del ejemplo cuando la empresa no tiene clientes.
const INVENTADOS: (&str, &str) = ("11111111-1", "22222222-2");

#[derive(Debug, Clone, PartialEq)]
pub struct PlanillaDeEjemplo {
    pub archivo: Archivo,
    /// Así como está da error: primero hay que crear un cliente.
    pub rut_inventados: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PorRevisar {
    archivo: String,
    repetir: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PorCargar {
    archivo: String,
    huella: String,
    repetir: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanillaRevisada {
    filas: usize,
    /// Cuántos se crearían, y lo que suman.
    borradores: usize,
    total: String,
    moneda: &'static str,
    documentos: Vec<DocumentoPorCrear>,
    cargas: Vec<CargaVista>,
    avisos: Vec<EnFilaVisto>,
    errores: Vec<EnFilaVisto>,
    mas_errores: usize,
    huella: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct DocumentoPorCrear {
    documento: String,
    /// Sus filas, contadas como en Excel.
    desde: u32,
    hasta: u32,
    cliente: ClienteResumido,
    fecha: Option<String>,
    notas: String,
    items: Vec<ItemVisto>,
    total: String,
    situacion: SituacionVista,
    se_crea: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
enum SituacionVista {
    Nuevo,
    YaCargado {
        planilla_id: String,
        creada_en: String,
        descartado: bool,
    },
    Parecido {
        planilla_id: String,
        creada_en: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct CargaVista {
    planilla_id: String,
    creada_en: String,
    borradores: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct EnFilaVisto {
    fila: Option<u32>,
    columna: Option<String>,
    /// Entero, con su fila y su columna.
    mensaje: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanillaCargada {
    planilla_id: String,
    borradores: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanillaDescartada {
    descartados: u32,
    dejados: u32,
}

impl From<EnFila> for EnFilaVisto {
    fn from(dicho: EnFila) -> Self {
        EnFilaVisto {
            mensaje: dicho.to_string(),
            fila: dicho.fila,
            columna: dicho.columna,
        }
    }
}

impl SituacionVista {
    fn nueva(situacion: Situacion) -> Result<SituacionVista, ErrorMotor> {
        Ok(match situacion {
            Situacion::Nuevo => SituacionVista::Nuevo,
            Situacion::YaCargado {
                planilla_id,
                creada_en,
                descartado,
            } => SituacionVista::YaCargado {
                planilla_id,
                creada_en: instante(creada_en)?,
                descartado,
            },
            Situacion::Parecido {
                planilla_id,
                creada_en,
            } => SituacionVista::Parecido {
                planilla_id,
                creada_en: instante(creada_en)?,
            },
        })
    }
}

impl DocumentoPorCrear {
    fn nuevo(documento: PorCrear, moneda: &Moneda) -> Result<DocumentoPorCrear, ErrorMotor> {
        let contenido = documento.contenido;
        Ok(DocumentoPorCrear {
            documento: documento.nombre,
            desde: documento.desde,
            hasta: documento.hasta,
            cliente: documento.cliente.into(),
            fecha: escribir_fecha(contenido.fecha)?,
            notas: contenido.notas,
            items: contenido.items.into_iter().map(ItemVisto::from).collect(),
            total: monto(documento.totales.total, moneda),
            situacion: SituacionVista::nueva(documento.situacion)?,
            se_crea: documento.se_crea,
        })
    }
}

impl PlanillaRevisada {
    fn nueva(revision: Revision, moneda: &Moneda) -> Result<PlanillaRevisada, ErrorMotor> {
        let documentos = revision.documentos.into_iter();
        let documentos: Result<_, _> = documentos
            .map(|documento| DocumentoPorCrear::nuevo(documento, moneda))
            .collect();
        let ver_carga = |carga: CargaAnterior| -> Result<CargaVista, ErrorMotor> {
            Ok(CargaVista {
                planilla_id: carga.planilla_id,
                creada_en: instante(carga.creada_en)?,
                borradores: carga.borradores,
            })
        };
        let cargas: Result<_, _> = revision.cargas.into_iter().map(ver_carga).collect();
        let mas_errores = revision.errores.len().saturating_sub(ERRORES);
        let errores = revision.errores.into_iter().take(ERRORES);
        Ok(PlanillaRevisada {
            filas: revision.filas,
            borradores: revision.se_crean,
            total: monto(revision.total, moneda),
            moneda: moneda.codigo,
            documentos: documentos?,
            cargas: cargas?,
            avisos: revision.avisos.into_iter().map(EnFilaVisto::from).collect(),
            errores: errores.map(EnFilaVisto::from).collect(),
            mas_errores,
            huella: revision.huella.map(escribir_huella),
        })
    }
}

fn escribir_huella(huella: [u8; 32]) -> String {
    huella.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 64 cifras hexadecimales.
fn leer_huella(texto: &str) -> Option<[u8; 32]> {
    let mut huella = [0; 32];
    if texto.len() != 64 || !texto.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    for (i, byte) in huella.iter_mut().enumerate() {
        *byte = u8::from_str_radix(texto.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(huella)
}

impl Motor {
    /// Para guardarla, llenarla y cargarla: la misma en todas las pantallas. Lleva los RUT de
    /// hasta dos clientes, para que al revisarla no dé error.
    pub fn planilla_de_ejemplo(&self, acceso: &Acceso) -> Result<PlanillaDeEjemplo, ErrorMotor> {
        acceso.exigir(Editar)?;
        let clientes = self.almacen.clientes(&acceso.empresa, "", 1)?.datos;
        let mut ruts = clientes.iter().map(|cliente| &*cliente.ficha.identificador);
        let uno = ruts.next();
        let (uno, otro) = uno.map_or(INVENTADOS, |uno| (uno, ruts.next().unwrap_or(uno)));
        Ok(PlanillaDeEjemplo {
            archivo: Archivo {
                nombre: "planilla-de-ejemplo.csv".into(),
                contenido: ejemplo(uno, otro).into(),
            },
            rut_inventados: clientes.is_empty(),
        })
    }

    /// No guarda nada. Los errores de la planilla son parte de la respuesta.
    pub fn revisar_planilla(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        ahora: OffsetDateTime,
    ) -> Result<PlanillaRevisada, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: PorRevisar = leer_json(cuerpo)?;
        let carga = self.carga(acceso, &datos.archivo, datos.repetir, ahora)?;
        let revision = self.almacen.revisar_planilla(&acceso.empresa, carga)?;
        PlanillaRevisada::nueva(revision, &self.perfil_de(acceso)?.moneda)
    }

    pub fn crear_de_planilla(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        clave: Clave,
        ahora: OffsetDateTime,
    ) -> Result<Creado<PlanillaCargada>, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: PorCargar = leer_json(cuerpo)?;
        let huella = leer_huella(&datos.huella).ok_or(avisos::DATOS_INVALIDOS)?;
        let repeticion = clave.repeticion(&acceso.usuario, cuerpo)?;
        let carga = self.carga(acceso, &datos.archivo, datos.repetir, ahora)?;
        let creada = self.almacen.crear_de_planilla(
            &acceso.empresa,
            carga,
            &huella,
            &repeticion,
            ahora.unix_timestamp(),
        )?;
        Ok(Creado {
            valor: PlanillaCargada {
                planilla_id: creada.valor.planilla_id,
                borradores: creada.valor.borradores,
            },
            repetido: creada.repetido,
        })
    }

    pub fn descartar_planilla(
        &self,
        acceso: &Acceso,
        planilla_id: &str,
        ahora: i64,
    ) -> Result<PlanillaDescartada, ErrorMotor> {
        acceso.exigir(Editar)?;
        let base = &self.almacen;
        let Descartados {
            descartados,
            dejados,
        } = base.descartar_planilla(&acceso.empresa, planilla_id, ahora)?;
        Ok(PlanillaDescartada {
            descartados,
            dejados,
        })
    }

    fn carga(
        &self,
        acceso: &Acceso,
        archivo: &str,
        repetir: bool,
        ahora: OffsetDateTime,
    ) -> Result<Carga, ErrorMotor> {
        let archivo = desde_base64(archivo).ok_or(avisos::DATOS_INVALIDOS)?;
        Ok(Carga {
            lectura: leer_planilla(self.perfil_de(acceso)?, &archivo),
            repetir,
            hoy: ahora.date(),
        })
    }
}
