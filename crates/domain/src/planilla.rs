//! Leer una planilla guardada como CSV: de los bytes a los borradores que saldrían, o a todos sus
//! errores con fila y columna. Contrato de la tanda B, sección 2.

mod celdas;
mod valores;

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use rust_decimal::Decimal;
use time::Date;

use crate::calculo::revisar_items;
use crate::texto::{limpiar_notas, limpiar_texto, quitar_invisibles};
use crate::{Item, Perfil};
use celdas::{Fila, Filas};
use valores::{
    a_la_vista, es_error_de_planilla, es_numero_cortado, leer_fecha, leer_numero, quitar_tildes,
    sin_tildes,
};

pub const BYTES: usize = 2 * 1024 * 1024;
pub const FILAS: usize = 5000;
pub const BORRADORES: usize = 500;

/// Todo lo que dice la planilla. Con errores no se crea nada.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lectura {
    /// Las que traen algo, sin la de los títulos.
    pub filas: usize,
    /// Los que tienen un RUT que se entiende, también si hay errores en otra parte.
    pub documentos: Vec<DocumentoLeido>,
    pub avisos: Vec<EnFila>,
    /// Los del archivo primero, y después por fila.
    pub errores: Vec<EnFila>,
}

/// Las filas seguidas que llevan el mismo nombre.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentoLeido {
    pub nombre: String,
    /// La primera y la última, contadas como en Excel: la de los títulos es la 1.
    pub desde: u32,
    pub hasta: u32,
    /// Ya revisado, en la forma en que se guarda, y la fila que lo trae.
    pub rut: String,
    pub fila_rut: u32,
    /// `None` es hoy.
    pub fecha: Option<Date>,
    pub fila_fecha: Option<u32>,
    pub notas: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnFila {
    /// `None` si es de todo el archivo.
    pub fila: Option<u32>,
    pub columna: Option<String>,
    pub mensaje: String,
}

const COLUMNAS: [&str; 8] = [
    "documento",
    "rut",
    "descripcion",
    "precio",
    "cantidad",
    "exento",
    "fecha",
    "notas",
];
/// Las primeras de `COLUMNAS`.
const OBLIGATORIAS: usize = 4;

/// «Fila 7, precio: escribe 1500 o 1,5.»
impl fmt::Display for EnFila {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.fila, &self.columna) {
            (Some(fila), Some(columna)) => write!(f, "Fila {fila}, {columna}: ")?,
            (Some(fila), None) => write!(f, "Fila {fila}: ")?,
            (None, _) => {}
        }
        f.write_str(&self.mensaje)
    }
}

pub fn leer_planilla(perfil: &Perfil, archivo: &[u8]) -> Lectura {
    leer(perfil, archivo).unwrap_or_else(|errores| Lectura {
        errores,
        ..Lectura::default()
    })
}

/// `Err` es lo que detiene: sin eso arreglado, lo demás no se puede leer.
fn leer(perfil: &Perfil, archivo: &[u8]) -> Result<Lectura, Vec<EnFila>> {
    if archivo.len() > BYTES {
        return Err(del_archivo("El archivo pasa de 2 MB. Divídelo en dos."));
    }
    let texto = std::str::from_utf8(archivo).map_err(|_| {
        del_archivo("No se puede leer el archivo. Guárdalo como CSV UTF-8, desde Excel.")
    })?;
    let texto = texto.strip_prefix('\u{FEFF}').unwrap_or(texto);
    if texto.is_empty() {
        return Err(del_archivo("El archivo está vacío."));
    }
    let separador = buscar_separador(texto)?;
    let mut filas = Filas::nuevas(texto, separador);
    let titulos = leer_titulos(filas.next())?;
    let mut lector = Lector::nuevo(perfil, separador, titulos);
    for fila in filas {
        if fila.mala.is_none() && fila.celdas.iter().all(|c| quitar_invisibles(c).is_empty()) {
            continue;
        }
        lector.filas += 1;
        if lector.filas > FILAS {
            return Err(del_archivo(
                "La planilla pasa de 5.000 filas. Divídela en dos.",
            ));
        }
        lector.fila(fila);
        if lector.grupos.len() > BORRADORES {
            let mensaje = "La planilla pasa de 500 borradores. Divídela en dos.";
            return Err(del_archivo(mensaje));
        }
    }
    if lector.filas == 0 {
        return Err(del_archivo(
            "La planilla no trae ninguna fila bajo los títulos.",
        ));
    }
    Ok(lector.terminar())
}

fn del_archivo(mensaje: &str) -> Vec<EnFila> {
    vec![EnFila {
        fila: None,
        columna: None,
        mensaje: mensaje.into(),
    }]
}

/// El único con el que aparecen las obligatorias. Si a uno solo le faltan pocas, se sigue con él
/// para decir cuáles.
fn buscar_separador(texto: &str) -> Result<char, Vec<EnFila>> {
    let cuantas = [';', ',', '\t'].map(|separador| {
        let primera = Filas::nuevas(texto, separador).next();
        let celdas = primera.map(|fila| fila.celdas).unwrap_or_default();
        let titulos: Vec<_> = celdas.iter().map(|celda| titulo(celda)).collect();
        let estan = COLUMNAS[..OBLIGATORIAS]
            .iter()
            .filter(|c| titulos.iter().any(|t| t == *c));
        (estan.count(), separador)
    });
    let mejor = cuantas.iter().map(|(n, _)| *n).max().unwrap_or(0);
    let mut mejores = cuantas.iter().filter(|(n, _)| *n == mejor);
    match (mejores.next(), mejores.next()) {
        (Some((_, separador)), None) => Ok(*separador),
        _ if mejor == OBLIGATORIAS => Err(del_archivo(
            "No se sabe cuál es el separador de la planilla: usa solo punto y coma.",
        )),
        _ => Err(del_archivo(&format!(
            "La primera fila debe traer los títulos. Valen: {}.",
            COLUMNAS.join(", ")
        ))),
    }
}

fn titulo(celda: &str) -> String {
    sin_tildes(&quitar_invisibles(celda))
}

fn leer_titulos(fila: Option<Fila>) -> Result<Vec<String>, Vec<EnFila>> {
    let Some(fila) = fila else {
        return Err(del_archivo("El archivo está vacío."));
    };
    let error = |columna: &str, mensaje: String| EnFila {
        fila: Some(1),
        columna: (!columna.is_empty()).then(|| columna.to_string()),
        mensaje,
    };
    if let Some((_, problema)) = fila.mala {
        return Err(vec![error("", problema.into())]);
    }
    let titulos: Vec<String> = fila.celdas.iter().map(|celda| titulo(celda)).collect();
    let mut errores = Vec::new();
    for falta in &COLUMNAS[..OBLIGATORIAS] {
        if !titulos.iter().any(|t| t == falta) {
            let mensaje = format!("falta esta columna. Valen: {}.", COLUMNAS.join(", "));
            errores.push(error(falta, mensaje));
        }
    }
    let mut vistos = HashMap::new();
    for titulo in titulos.iter().filter(|t| !t.is_empty()) {
        let veces = vistos.entry(titulo).or_insert(0);
        *veces += 1;
        if *veces == 2 {
            errores.push(error(titulo, "esta columna está dos veces.".into()));
        }
    }
    if errores.is_empty() {
        Ok(titulos)
    } else {
        Err(errores)
    }
}

/// Un documento mientras se juntan sus filas.
struct Grupo {
    nombre: String,
    desde: u32,
    hasta: u32,
    rut: Option<(u32, String)>,
    fecha: Option<(u32, Date)>,
    notas: Option<(u32, String)>,
    items: Vec<Item>,
    filas: usize,
    /// Ya se dijo qué tiene su nombre o su RUT: no se dice además que falta el RUT.
    con_error: bool,
}

struct Lector<'p> {
    perfil: &'p Perfil,
    separador: char,
    titulos: Vec<String>,
    /// Dónde está cada una de `COLUMNAS`.
    lugares: [Option<usize>; COLUMNAS.len()],
    /// Las que no valen y ya se dijeron.
    sobran: Vec<usize>,
    filas: usize,
    grupos: Vec<Grupo>,
    /// Cada nombre como se ve → el escrito y la primera fila que lo trae.
    nombres: HashMap<String, (String, u32)>,
    /// Lo mismo, sin tildes → la primera fila.
    sin_tildes: HashMap<String, u32>,
    avisos: Vec<EnFila>,
    /// Con el lugar de su columna, para ordenarlos.
    errores: Vec<(usize, EnFila)>,
}

impl<'p> Lector<'p> {
    fn nuevo(perfil: &'p Perfil, separador: char, titulos: Vec<String>) -> Self {
        Lector {
            perfil,
            separador,
            lugares: COLUMNAS.map(|columna| titulos.iter().position(|t| t == columna)),
            titulos,
            sobran: Vec::new(),
            filas: 0,
            grupos: Vec::new(),
            nombres: HashMap::new(),
            sin_tildes: HashMap::new(),
            avisos: Vec::new(),
            errores: Vec::new(),
        }
    }

    fn error_en(&mut self, fila: u32, lugar: Option<usize>, mensaje: impl Into<String>) {
        let columna = lugar.and_then(|i| self.titulos.get(i)).cloned();
        let error = EnFila {
            fila: Some(fila),
            columna: columna.filter(|titulo| !titulo.is_empty()),
            mensaje: mensaje.into(),
        };
        self.errores.push((lugar.unwrap_or(0), error));
    }

    fn error(&mut self, fila: u32, columna: &str, mensaje: impl Into<String>) {
        let lugar = self.titulos.iter().position(|t| t == columna);
        self.error_en(fila, lugar, mensaje);
    }

    fn fila(&mut self, fila: Fila) {
        let numero = fila.numero;
        if let Some((lugar, problema)) = fila.mala {
            return self.error_en(numero, Some(lugar), problema);
        }
        let (trae, espera) = (fila.celdas.len(), self.titulos.len());
        if trae != espera {
            let mensaje = format!(
                "trae {trae} celdas y los títulos son {espera}. Puede ser una coma de decimales: \
                 deja precio como última columna y guarda otra vez."
            );
            return self.error_en(numero, None, mensaje);
        }
        // Una celda con error queda en `None`, y ya no se lee.
        let mut celdas: Vec<Option<Cow<str>>> = Vec::with_capacity(espera);
        for (lugar, celda) in fila.celdas.into_iter().enumerate() {
            let vista = quitar_invisibles(&celda);
            let vale = COLUMNAS.contains(&self.titulos[lugar].as_str());
            if vale && es_error_de_planilla(&vista) {
                let mensaje =
                    "hay un error de la planilla en esta celda. Corrígelo y guarda otra vez.";
                self.error_en(numero, Some(lugar), mensaje);
                celdas.push(None);
                continue;
            }
            if !vale && !vista.is_empty() && !self.sobran.contains(&lugar) {
                self.sobran.push(lugar);
                let que = if self.titulos[lugar].is_empty() {
                    "hay un dato en una columna sin título"
                } else {
                    "esta columna no se usa"
                };
                let mensaje = format!("{que}. Valen: {}.", COLUMNAS.join(", "));
                self.error_en(numero, Some(lugar), mensaje);
            }
            celdas.push(Some(vista.into()));
        }
        // Una columna que no está es como una vacía.
        let [
            documento,
            rut,
            descripcion,
            precio,
            cantidad,
            exento,
            fecha,
            notas,
        ] = self.lugares.map(|lugar| match lugar {
            Some(lugar) => celdas[lugar].take(),
            None => Some("".into()),
        });
        let item = self.item(numero, [descripcion, precio, cantidad, exento]);
        let grupo = self.grupo(numero, documento);
        // Se revisa aunque el documento no sirva, para decir todos los errores de una vez.
        let hubo_rut = rut.as_deref() != Some("");
        let (rut, fecha, notas) = self.del_documento(numero, rut, fecha, notas);
        let Some(grupo) = grupo else { return };
        let actual = &mut self.grupos[grupo];
        actual.hasta = numero;
        actual.filas += 1;
        actual.con_error |= hubo_rut && rut.is_none();
        actual.items.extend(item);
        let sobra = actual.filas == 101;
        let distintos = [
            ("rut", juntar(&mut actual.rut, numero, rut)),
            ("fecha", juntar(&mut actual.fecha, numero, fecha)),
            ("notas", juntar(&mut actual.notas, numero, notas)),
        ];
        for (columna, otra) in distintos {
            if let Some(otra) = otra {
                let mensaje = format!("es distinto al de la fila {otra}, del mismo documento.");
                self.error(numero, columna, mensaje);
            }
        }
        if sobra {
            let mensaje = "un documento puede tener hasta 100 ítems.";
            self.error(numero, "documento", mensaje);
        }
    }

    /// En qué documento va la fila. `None` si su nombre no sirve.
    fn grupo(&mut self, fila: u32, celda: Option<Cow<str>>) -> Option<usize> {
        let nombre = celda?;
        let problema = if nombre.is_empty() {
            Some("falta: ponle el mismo a todas las filas de un borrador.".to_string())
        } else if es_numero_cortado(&nombre) {
            Some(
                "Excel cortó este número con E+. Dale formato de texto y escríbelo de nuevo."
                    .into(),
            )
        } else {
            limpiar_texto(&nombre, 200).err()
        };
        if let Some(problema) = problema {
            self.error(fila, "documento", problema);
            return None;
        }
        if self.grupos.last().is_some_and(|g| g.nombre == nombre) {
            return Some(self.grupos.len() - 1);
        }
        let visto = a_la_vista(&nombre);
        let mut con_error = false;
        match self.nombres.get(&visto).cloned() {
            None => {
                let pelado = quitar_tildes(&visto);
                self.nombres.insert(visto, (nombre.to_string(), fila));
                let antes = *self.sin_tildes.entry(pelado).or_insert(fila);
                if antes != fila {
                    let mensaje = format!(
                        "se diferencia del de la fila {antes} solo en una tilde. Si es el mismo, \
                         escríbelo igual."
                    );
                    self.avisos.push(EnFila {
                        fila: Some(fila),
                        columna: Some("documento".into()),
                        mensaje,
                    });
                }
            }
            Some((otro, antes)) => {
                con_error = true;
                let mensaje = if otro == nombre {
                    format!(
                        "ya apareció en la fila {antes}. Las filas de un documento van seguidas; si \
                         es otro, ponle otro nombre."
                    )
                } else {
                    format!(
                        "es casi igual al de la fila {antes}. Si es el mismo, escríbelo igual; si \
                         no, ponle otro nombre."
                    )
                };
                self.error(fila, "documento", mensaje);
            }
        }
        self.grupos.push(Grupo {
            nombre: nombre.into_owned(),
            desde: fila,
            hasta: fila,
            rut: None,
            fecha: None,
            notas: None,
            items: Vec::new(),
            filas: 0,
            con_error,
        });
        Some(self.grupos.len() - 1)
    }

    /// Lo que es de todo el documento. Lo vacío y lo malo quedan en `None`.
    fn del_documento(
        &mut self,
        fila: u32,
        rut: Option<Cow<str>>,
        fecha: Option<Cow<str>>,
        notas: Option<Cow<str>>,
    ) -> (Option<String>, Option<Date>, Option<String>) {
        let rut = con_algo(rut).and_then(|celda| {
            (self.perfil.validar_identificador)(&celda)
                .map_err(|error| self.error(fila, "rut", error.mensaje))
                .ok()
        });
        let fecha = con_algo(fecha).and_then(|celda| {
            let fecha = leer_fecha(&celda);
            if fecha.is_none() {
                let mensaje = "escribe una fecha que exista, con el día primero: 24-12-2026.";
                self.error(fila, "fecha", mensaje);
            }
            fecha
        });
        let notas = con_algo(notas).and_then(|celda| {
            limpiar_notas(&celda, 1000)
                .map_err(|problema| self.error(fila, "notas", problema))
                .ok()
        });
        if notas
            .as_ref()
            .is_some_and(|n| self.parece_comilla_suelta(n))
        {
            self.avisos.push(EnFila {
                fila: Some(fila),
                columna: Some("notas".into()),
                mensaje: "esta nota trae un salto de línea y un separador. Si no la escribiste \
                          así, puede ser una comilla suelta."
                    .into(),
            });
        }
        (rut, fecha, notas)
    }

    fn parece_comilla_suelta(&self, texto: &str) -> bool {
        texto.contains('\n') && texto.contains(self.separador)
    }

    /// `None` si algo está malo.
    fn item(&mut self, fila: u32, celdas: [Option<Cow<str>>; 4]) -> Option<Item> {
        let [descripcion, precio, cantidad, exento] = celdas;
        let descripcion = descripcion.and_then(|celda| {
            if self.parece_comilla_suelta(&celda) {
                let mensaje = "hay una comilla suelta, o un salto de línea. Guárdala otra vez desde \
                               Excel, o quítalo.";
                self.error(fila, "descripcion", mensaje);
                return None;
            }
            self.vale(fila, "descripcion", celda.into_owned(), |item, texto| {
                item.descripcion = texto;
            })
        });
        let precio = self
            .numero(fila, "precio", precio, None)
            .and_then(|n| self.vale(fila, "precio", n, |item, n| item.precio_unitario = n));
        let cantidad = self
            .numero(fila, "cantidad", cantidad, Some(Decimal::ONE))
            .and_then(|n| self.vale(fila, "cantidad", n, |item, n| item.cantidad = n));
        let exento = exento.and_then(|celda| match sin_tildes(&celda).as_str() {
            "si" => Some(true),
            "no" | "" => Some(false),
            _ => {
                self.error(fila, "exento", "escribe sí o no.");
                None
            }
        });
        let (con, sin) = self.impuestos();
        Some(Item {
            descripcion: descripcion?,
            cantidad: cantidad?,
            precio_unitario: precio?,
            descuento: None,
            impuesto: if exento? { sin } else { con },
        })
    }

    fn numero(
        &mut self,
        fila: u32,
        columna: &str,
        celda: Option<Cow<str>>,
        vacia: Option<Decimal>,
    ) -> Option<Decimal> {
        let celda = celda?;
        if celda.is_empty() {
            if vacia.is_none() {
                self.error(fila, columna, "falta.");
            }
            return vacia;
        }
        leer_numero(&celda)
            .map_err(|mensaje| self.error(fila, columna, mensaje))
            .ok()
    }

    /// Los límites de siempre, dato por dato: se prueba en un ítem que en lo demás está bueno.
    fn vale<T: Clone>(
        &mut self,
        fila: u32,
        columna: &str,
        valor: T,
        poner: fn(&mut Item, T),
    ) -> Option<T> {
        let mut item = Item {
            descripcion: "x".into(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::ONE,
            descuento: None,
            impuesto: self.impuestos().0,
        };
        poner(&mut item, valor.clone());
        match revisar_items(self.perfil, &[item]) {
            Ok(()) => Some(valor),
            Err(error) => {
                let mensaje = error.mensaje;
                let mensaje = mensaje.strip_prefix("Ítem 1: ").unwrap_or(&mensaje);
                self.error(fila, columna, mensaje);
                None
            }
        }
    }

    /// El general y el exento.
    fn impuestos(&self) -> (String, String) {
        let codigo = |con_tasa: bool| {
            let mut reglas = self.perfil.impuestos.iter();
            let regla = reglas.find(|regla| regla.tasa.is_some() == con_tasa);
            regla.map_or(String::new(), |regla| regla.codigo.to_string())
        };
        (codigo(true), codigo(false))
    }

    fn terminar(mut self) -> Lectura {
        let mut documentos = Vec::new();
        for grupo in std::mem::take(&mut self.grupos) {
            let Some((fila_rut, rut)) = grupo.rut else {
                if !grupo.con_error {
                    self.error(grupo.desde, "rut", "falta el RUT del cliente.");
                }
                continue;
            };
            documentos.push(DocumentoLeido {
                nombre: grupo.nombre,
                desde: grupo.desde,
                hasta: grupo.hasta,
                rut,
                fila_rut,
                fila_fecha: grupo.fecha.map(|(fila, _)| fila),
                fecha: grupo.fecha.map(|(_, fecha)| fecha),
                notas: grupo.notas.map(|(_, notas)| notas).unwrap_or_default(),
                items: grupo.items,
            });
        }
        self.errores
            .sort_by_key(|(lugar, error)| (error.fila, *lugar));
        Lectura {
            filas: self.filas,
            documentos,
            avisos: self.avisos,
            errores: self.errores.into_iter().map(|(_, error)| error).collect(),
        }
    }
}

fn con_algo(celda: Option<Cow<str>>) -> Option<Cow<str>> {
    celda.filter(|celda| !celda.is_empty())
}

/// Guarda el primero. Devuelve su fila si este es distinto.
fn juntar<T: PartialEq>(
    guardado: &mut Option<(u32, T)>,
    fila: u32,
    valor: Option<T>,
) -> Option<u32> {
    let valor = valor?;
    match guardado {
        Some((antes, otro)) => (*otro != valor).then_some(*antes),
        None => {
            *guardado = Some((fila, valor));
            None
        }
    }
}
