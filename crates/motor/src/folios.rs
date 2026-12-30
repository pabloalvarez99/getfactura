//! El certificado y los folios de prueba, y la pausa. Contrato fiscal, secciones 4 y 9.
use getfactura_domain::Accion::Administrar;
use getfactura_domain::{Rol, perfil};
use getfactura_storage::{Conocido, ErrorAlmacen, Pausa, Rango, UltimoFolio};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, UtcOffset};

use crate::borradores::invalido;
use crate::documentos::leer_tipo;
use crate::entrada::{Objeto, leer_json};
use crate::{Acceso, ErrorMotor, Motor};

// ---- Lo que llega ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PedidoDeFolios {
    tipo: u32,
    cuantos: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Respuestas {
    folios: Vec<Objeto<FolioDicho>>,
    /// Con `false` solo dice qué folios se saltarían.
    confirmar: bool,
}

/// El último que la persona dice que usó.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolioDicho {
    pub rut: String,
    pub tipo: u32,
    pub folio: u32,
}

// ---- Lo que sale ----

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoliosVistos {
    rangos: Vec<RangoVisto>,
    pausa: Option<PausaVista>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RangoVisto {
    tipo: u32,
    nombre: &'static str,
    desde: u32,
    hasta: u32,
    siguiente: u32,
    quedan: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PausaVista {
    pub mensaje: String,
    pub conocidos: Vec<FolioConocido>,
}

/// Para reanudar hay que decir este folio, u otro mayor.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FolioConocido {
    pub rut: String,
    pub tipo: u32,
    pub nombre: &'static str,
    pub folio: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reanudacion {
    pub reanudado: bool,
    pub se_saltan: Vec<Salto>,
}

/// Folios que ya no se van a usar aquí.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Salto {
    pub rut: String,
    pub tipo: u32,
    pub nombre: &'static str,
    pub desde: u32,
    pub hasta: u32,
}

impl From<Rango> for RangoVisto {
    fn from(rango: Rango) -> RangoVisto {
        RangoVisto {
            tipo: rango.tipo.codigo(),
            nombre: rango.tipo.nombre(),
            desde: rango.desde,
            hasta: rango.hasta,
            siguiente: rango.siguiente,
            quedan: (rango.hasta + 1).saturating_sub(rango.siguiente),
        }
    }
}

impl PausaVista {
    fn nueva(mensaje: String, conocidos: impl Iterator<Item = Conocido>) -> PausaVista {
        let conocidos = conocidos.map(|conocido| FolioConocido {
            tipo: conocido.ultimo.tipo.codigo(),
            nombre: conocido.ultimo.tipo.nombre(),
            folio: conocido.ultimo.folio,
            rut: conocido.ultimo.rut,
        });
        PausaVista {
            mensaje,
            conocidos: conocidos.collect(),
        }
    }
}

// ---- Lo que hace ----

impl Motor {
    /// La pausa es de toda la base, y de los folios se ven solo los que pidió esta empresa.
    pub fn folios(&self, acceso: &Acceso) -> Result<FoliosVistos, ErrorMotor> {
        let rangos = self.almacen.folios(&acceso.empresa)?;
        let pausa = self.almacen.pausa()?.map(|pausa| {
            let suyos = |c: &Conocido| c.empresa_id.as_ref() == Some(&acceso.empresa);
            PausaVista::nueva(pausa.mensaje, pausa.conocidos.into_iter().filter(suyos))
        });
        Ok(FoliosVistos {
            rangos: rangos.into_iter().map(RangoVisto::from).collect(),
            pausa,
        })
    }

    pub fn crear_certificado(
        &self,
        acceso: &Acceso,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorMotor> {
        acceso.exigir(Administrar)?;
        Ok(self.almacen.crear_certificado(&acceso.empresa, ahora)?)
    }

    /// `ahora` va con la hora del lugar: es la fecha de los folios.
    pub fn pedir_folios(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        ahora: OffsetDateTime,
    ) -> Result<RangoVisto, ErrorMotor> {
        acceso.exigir(Administrar)?;
        let pedido: PedidoDeFolios = leer_json(cuerpo)?;
        let tipo = leer_tipo(pedido.tipo)?;
        if !(1..=1000).contains(&pedido.cuantos) {
            return Err(invalido("folios", "Se piden de 1 a 1.000 folios por vez.").into());
        }
        let rango = self
            .almacen
            .pedir_folios(&acceso.empresa, tipo, pedido.cuantos, ahora)?;
        Ok(rango.into())
    }

    /// Solo quien es dueño de todas las empresas con folios: la pausa es de todas.
    pub fn reanudar(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        ahora: OffsetDateTime,
    ) -> Result<Reanudacion, ErrorMotor> {
        acceso.exigir(Administrar)?;
        let (dichos, confirmar) = leer_reanudacion(cuerpo)?;
        let pausa = self.en_pausa()?;
        let mut mias = self.almacen.empresas_de(&acceso.usuario)?;
        mias.retain(|(_, rol)| *rol == Rol::Dueno);
        let es_mia = |id: &String| mias.iter().any(|(empresa, _)| empresa.id == *id);
        let todas = |c: &Conocido| c.empresa_id.as_ref().is_some_and(es_mia);
        if !pausa.conocidos.iter().all(todas) {
            let mensaje = "Aquí hay folios que no son solo de tus empresas. Quien cuida este \
                           equipo puede cerrar getfactura y usar la orden: getfactura --prueba reanudar";
            return Err(("reanudar_en_el_equipo", mensaje).into());
        }
        let dichos = leer_dichos(dichos.into_iter())?;
        let ajeno = dichos.iter().find(|dicho| {
            let conocido = pausa.conocidos.iter().any(|c| c.ultimo.rut == dicho.rut);
            let propio = |(empresa, _): &(getfactura_storage::Empresa, Rol)| {
                empresa.ficha.identificador == dicho.rut
            };
            !conocido && !mias.iter().any(propio)
        });
        if let Some(ajeno) = ajeno {
            let mensaje = format!("El RUT {} no es de una empresa tuya.", ajeno.rut);
            return Err(invalido("folios", mensaje).into());
        }
        self.levantar(&pausa, &dichos, confirmar, ahora)
    }

    /// Los rangos de una empresa y, en pausa, los folios conocidos de todas: ver `pausa_del_equipo`.
    pub fn folios_del_equipo(&self, acceso: &Acceso) -> Result<FoliosVistos, ErrorMotor> {
        let pausa = self.almacen.pausa()?;
        let todos = |pausa: Pausa| PausaVista::nueva(pausa.mensaje, pausa.conocidos.into_iter());
        Ok(FoliosVistos {
            pausa: pausa.map(todos),
            ..self.folios(acceso)?
        })
    }

    /// Todos los folios conocidos, sin mirar de quién son: es para quien tiene el archivo de la
    /// base, nunca para una ruta.
    pub fn pausa_del_equipo(&self) -> Result<PausaVista, ErrorMotor> {
        let pausa = self.en_pausa()?;
        Ok(PausaVista::nueva(
            pausa.mensaje,
            pausa.conocidos.into_iter(),
        ))
    }

    /// Como `reanudar`, para quien tiene el archivo de la base. Nunca para una ruta.
    pub fn reanudar_en_el_equipo(
        &self,
        dichos: &[FolioDicho],
        confirmar: bool,
        ahora: OffsetDateTime,
    ) -> Result<Reanudacion, ErrorMotor> {
        let dichos = leer_dichos(dichos.iter().cloned())?;
        self.levantar(&self.en_pausa()?, &dichos, confirmar, ahora)
    }

    /// Sin el testigo no se sabe todo lo usado: no hay qué preguntar ni qué mostrar.
    fn en_pausa(&self) -> Result<Pausa, ErrorMotor> {
        let pausa = self.almacen.pausa()?;
        let mensaje = "No hay nada que reanudar: ya se pueden hacer documentos.";
        let pausa = pausa.ok_or_else(|| invalido("folios", mensaje))?;
        if pausa.testigo_no_se_lee {
            return Err(ErrorAlmacen::TestigoNoSeLee.into());
        }
        Ok(pausa)
    }

    /// El almacén no exige que se responda por los tipos que van en 0: se exige aquí.
    fn levantar(
        &self,
        pausa: &Pausa,
        dichos: &[UltimoFolio],
        confirmar: bool,
        ahora: OffsetDateTime,
    ) -> Result<Reanudacion, ErrorMotor> {
        let mut faltan = Vec::new();
        for Conocido { ultimo, .. } in &pausa.conocidos {
            let (rut, nombre, folio) = (&ultimo.rut, ultimo.tipo.nombre(), ultimo.folio);
            match dichos.iter().find(|dicho| es_del_mismo(dicho, ultimo)) {
                None => faltan.push(format!("{nombre} del RUT {rut}")),
                Some(dicho) if dicho.folio < folio => {
                    let mensaje = format!(
                        "El último folio de {nombre} del RUT {rut} tiene que ser {folio} o más."
                    );
                    return Err(invalido("folios", mensaje).into());
                }
                Some(_) => {}
            }
        }
        if !faltan.is_empty() {
            let faltan = faltan.join(", ");
            return Err(ErrorMotor {
                codigo: "folios_sin_responder",
                mensaje: format!(
                    "Falta decir el último folio de: {faltan}. Si no usaste ninguno, es 0."
                ),
                detalle: None,
            });
        }
        // Tiene 9 cifras, como en el almacén.
        if dichos.iter().any(|dicho| dicho.folio > 999_999_999) {
            return Err(invalido("folios", "Ese folio es demasiado grande. Revísalo.").into());
        }
        let mut se_saltan = Vec::new();
        for dicho in dichos {
            let desde = self.primero_libre(pausa, dicho)?;
            if dicho.folio >= desde {
                se_saltan.push(Salto {
                    rut: dicho.rut.clone(),
                    tipo: dicho.tipo.codigo(),
                    nombre: dicho.tipo.nombre(),
                    desde,
                    hasta: dicho.folio,
                });
            }
        }
        if confirmar {
            self.almacen.reanudar(dichos, ahora)?;
        }
        Ok(Reanudacion {
            reanudado: confirmar,
            se_saltan,
        })
    }

    /// El folio que se usaría ahora. De un RUT sin empresa se sabe solo el último usado.
    fn primero_libre(&self, pausa: &Pausa, dicho: &UltimoFolio) -> Result<u32, ErrorMotor> {
        let del_rut = |c: &&Conocido| c.ultimo.rut == dicho.rut;
        let empresa = pausa.conocidos.iter().find(del_rut);
        if let Some(empresa) = empresa.and_then(|c| c.empresa_id.as_ref()) {
            let mut rangos = self.almacen.folios(empresa)?;
            rangos.retain(|rango| rango.tipo == dicho.tipo);
            let libre = rangos.iter().find(|rango| rango.siguiente <= rango.hasta);
            if let Some(rango) = libre.or(rangos.last()) {
                return Ok(rango.siguiente);
            }
        }
        let conocido = pausa
            .conocidos
            .iter()
            .find(|c| es_del_mismo(&c.ultimo, dicho));
        Ok(conocido.map_or(0, |c| c.ultimo.folio) + 1)
    }
}

/// Los folios dichos y si se confirma, para `reanudar_en_el_equipo`. Es el mismo cuerpo que recibe
/// `reanudar`.
pub fn leer_reanudacion(cuerpo: &[u8]) -> Result<(Vec<FolioDicho>, bool), ErrorMotor> {
    let datos: Respuestas = leer_json(cuerpo)?;
    let dichos = datos.folios.into_iter().map(|Objeto(dicho)| dicho);
    Ok((dichos.collect(), datos.confirmar))
}

fn es_del_mismo(uno: &UltimoFolio, otro: &UltimoFolio) -> bool {
    (&uno.rut, uno.tipo) == (&otro.rut, otro.tipo)
}

fn leer_dichos(dichos: impl Iterator<Item = FolioDicho>) -> Result<Vec<UltimoFolio>, ErrorMotor> {
    let chile = perfil("CL")?;
    let mut leidos: Vec<UltimoFolio> = Vec::new();
    for dicho in dichos {
        let leido = UltimoFolio {
            rut: (chile.validar_identificador)(&dicho.rut)?,
            tipo: leer_tipo(dicho.tipo)?,
            folio: dicho.folio,
        };
        if leidos.iter().any(|otro| es_del_mismo(otro, &leido)) {
            let nombre = leido.tipo.nombre();
            let mensaje = format!("El último folio de {nombre} viene dos veces.");
            return Err(invalido("folios", mensaje).into());
        }
        leidos.push(leido);
    }
    Ok(leidos)
}

/// La fecha de un documento es la de Chile. Si el equipo tiene otra hora se dice, sin suponer.
pub fn aviso_de_huso(ahora: OffsetDateTime) -> Option<String> {
    let huso = ahora.offset();
    let de_chile = |horas| UtcOffset::from_hms(horas, 0, 0) == Ok(huso);
    if de_chile(-3) || de_chile(-4) {
        return None;
    }
    let signo = if huso.is_negative() { '-' } else { '+' };
    let (horas, minutos) = (huso.whole_hours().abs(), huso.minutes_past_hour().abs());
    Some(format!(
        "Este equipo usa la hora UTC{signo}{horas:02}:{minutos:02}, que no es la de Chile \
         continental: revisa su zona horaria."
    ))
}
