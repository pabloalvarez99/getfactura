//! El `<Documento>`: los campos y su orden son los de `DTE_v10.xsd` y `EnvioBOLETA_v11.xsd`.

use getfactura_domain::{Descuento, Ficha, escribir_decimal};
use rust_decimal::Decimal;

use crate::xml::escapar;
use crate::{Pedido, Preparado, Tipo};

pub(crate) const MARCA_EMISOR: &str = "DOCUMENTO DE PRUEBA - ";
pub(crate) const MARCA_ITEM: &str = "PRUEBA SIN VALIDEZ - ";

/// Etiquetas con un salto de línea al final de cada una, como pide el SII.
#[derive(Default)]
struct Escritor(String);

impl Escritor {
    fn abrir(&mut self, etiqueta: &str) {
        self.0.push_str(&format!("<{etiqueta}>\n"));
    }

    fn cerrar(&mut self, etiqueta: &str) {
        self.0.push_str(&format!("</{etiqueta}>\n"));
    }

    fn dato(&mut self, etiqueta: &str, valor: impl ToString) {
        let valor = escapar(&valor.to_string());
        self.0
            .push_str(&format!("<{etiqueta}>{valor}</{etiqueta}>\n"));
    }

    /// Un dato vacío no se escribe.
    fn si_hay(&mut self, etiqueta: &str, valor: &str) {
        if !valor.is_empty() {
            self.dato(etiqueta, valor);
        }
    }
}

/// Quién recibe, ya resuelto.
pub(crate) struct Receptor<'a> {
    pub rut: &'a str,
    pub nombre: &'a str,
    ficha: Option<&'a Ficha>,
}

/// Una boleta sin cliente lleva el RUT genérico; su nota, además, un nombre.
///
/// SIN CONFIRMAR: que el SII quiera así la nota, y qué nombre va en el timbre.
pub(crate) fn receptor(pedido: &Pedido) -> Receptor<'_> {
    match &pedido.receptor {
        Some(ficha) => Receptor {
            rut: &ficha.identificador,
            nombre: &ficha.nombre,
            ficha: Some(ficha),
        },
        None => Receptor {
            rut: "66666666-6",
            nombre: "Consumidor final",
            ficha: None,
        },
    }
}

/// La razón social con la marca. Es lo único que se corta.
fn emisor_marcado(pedido: &Pedido) -> String {
    let nombre = &pedido.emisor.ficha.nombre;
    MARCA_EMISOR
        .chars()
        .chain(nombre.chars())
        .take(100)
        .collect()
}

/// Nombre de hasta 80 letras y lo que sigue, para la descripción adicional.
/// El primer ítem lleva la marca.
pub(crate) fn nombre_de_item(posicion: usize, descripcion: &str) -> (String, String) {
    let marca = if posicion == 0 { MARCA_ITEM } else { "" };
    let mut letras = marca.chars().chain(descripcion.chars());
    let nombre = letras.by_ref().take(80).collect();
    (nombre, letras.collect())
}

/// `timbre` y `ahora` cierran el documento. El resultado va sin espacios de nombres.
pub(crate) fn armar(
    preparado: &Preparado,
    folio: u32,
    receptor: &Receptor<'_>,
    timbre: &str,
    ahora: &str,
) -> String {
    let pedido = &preparado.pedido;
    let mut xml = Escritor::default();
    xml.abrir(&format!(
        "Documento ID=\"F{folio}T{}\"",
        pedido.tipo.codigo()
    ));
    xml.abrir("Encabezado");
    identificacion(&mut xml, preparado, folio);
    emisor(&mut xml, pedido);
    cliente(&mut xml, pedido.tipo, receptor);
    totales(&mut xml, preparado);
    xml.cerrar("Encabezado");
    detalle(&mut xml, preparado);
    descuento_global(&mut xml, pedido);
    if let Some(referencia) = &pedido.referencia {
        xml.abrir("Referencia");
        xml.dato("NroLinRef", 1);
        xml.dato("TpoDocRef", referencia.tipo.codigo());
        xml.dato("FolioRef", referencia.folio);
        xml.dato("FchRef", referencia.fecha);
        xml.dato("CodRef", referencia.correccion as u32);
        xml.si_hay("RazonRef", &referencia.razon);
        xml.cerrar("Referencia");
    }
    xml.0.push_str(timbre);
    xml.0.push('\n');
    xml.dato("TmstFirma", ahora);
    xml.0.push_str("</Documento>");
    xml.0
}

fn identificacion(xml: &mut Escritor, preparado: &Preparado, folio: u32) {
    let pedido = &preparado.pedido;
    xml.abrir("IdDoc");
    xml.dato("TipoDTE", pedido.tipo.codigo());
    xml.dato("Folio", folio);
    xml.dato("FchEmis", pedido.fecha);
    if pedido.tipo.es_boleta() {
        // Ventas y servicios.
        xml.dato("IndServicio", 3);
    } else if preparado.montos.con_iva {
        xml.dato("MntBruto", 1);
    }
    if let Some(forma) = pedido.forma_de_pago {
        xml.dato("FmaPago", forma as u32);
    }
    xml.cerrar("IdDoc");
}

fn emisor(xml: &mut Escritor, pedido: &Pedido) {
    let ficha = &pedido.emisor.ficha;
    let nombre = emisor_marcado(pedido);
    xml.abrir("Emisor");
    xml.dato("RUTEmisor", &ficha.identificador);
    if pedido.tipo.es_boleta() {
        xml.dato("RznSocEmisor", nombre);
        xml.si_hay("GiroEmisor", &ficha.actividad);
    } else {
        xml.dato("RznSoc", nombre);
        xml.dato("GiroEmis", &ficha.actividad);
        xml.si_hay("Telefono", &ficha.telefono);
        xml.si_hay("CorreoEmisor", &ficha.correo);
        for actividad in &pedido.emisor.actividades {
            xml.dato("Acteco", format!("{actividad:06}"));
        }
    }
    xml.si_hay("DirOrigen", &ficha.direccion);
    xml.si_hay("CmnaOrigen", &ficha.localidad);
    xml.cerrar("Emisor");
}

fn cliente(xml: &mut Escritor, tipo: Tipo, receptor: &Receptor<'_>) {
    xml.abrir("Receptor");
    xml.dato("RUTRecep", receptor.rut);
    if receptor.ficha.is_some() || !tipo.es_boleta() {
        xml.dato("RznSocRecep", receptor.nombre);
    }
    if let Some(ficha) = receptor.ficha {
        if !tipo.es_boleta() {
            xml.si_hay("GiroRecep", &ficha.actividad);
        }
        xml.si_hay("CorreoRecep", &ficha.correo);
        xml.si_hay("DirRecep", &ficha.direccion);
        xml.si_hay("CmnaRecep", &ficha.localidad);
    }
    xml.cerrar("Receptor");
}

/// Si el documento tiene ítems afectos y exentos.
fn grupos(pedido: &Pedido) -> (bool, bool) {
    let exento = |item: &getfactura_domain::Item| item.impuesto == "exento";
    (
        !pedido.items.iter().all(exento),
        pedido.items.iter().any(exento),
    )
}

fn totales(xml: &mut Escritor, preparado: &Preparado) {
    let montos = &preparado.montos;
    let (afecto, exento) = grupos(&preparado.pedido);
    xml.abrir("Totales");
    if afecto {
        xml.dato("MntNeto", montos.neto);
    }
    if exento {
        xml.dato("MntExe", montos.exento);
    }
    if afecto {
        if !preparado.pedido.tipo.es_boleta() {
            xml.dato("TasaIVA", 19);
        }
        xml.dato("IVA", montos.iva);
    }
    xml.dato("MntTotal", montos.total);
    xml.cerrar("Totales");
}

fn detalle(xml: &mut Escritor, preparado: &Preparado) {
    let pedido = &preparado.pedido;
    for (posicion, (item, linea)) in pedido
        .items
        .iter()
        .zip(&preparado.montos.lineas)
        .enumerate()
    {
        xml.abrir("Detalle");
        xml.dato("NroLinDet", posicion + 1);
        // El formato dice que no se usa si la factura es toda exenta.
        if item.impuesto == "exento" && pedido.tipo != Tipo::FacturaExenta {
            xml.dato("IndExe", 1);
        }
        let (nombre, sigue) = nombre_de_item(posicion, &item.descripcion);
        xml.dato("NmbItem", nombre);
        xml.si_hay("DscItem", &sigue);
        xml.dato("QtyItem", escribir_decimal(item.cantidad));
        // El esquema no admite un precio de cero: se omite.
        if item.precio_unitario > Decimal::ZERO {
            xml.dato("PrcItem", escribir_decimal(item.precio_unitario));
        }
        if let Some(descuento) = item.descuento {
            if let Descuento::Porcentaje(porcentaje) = descuento {
                xml.dato("DescuentoPct", escribir_decimal(porcentaje));
            }
            xml.dato("DescuentoMonto", linea.descuento);
        }
        xml.dato("MontoItem", linea.importe);
        xml.cerrar("Detalle");
    }
}

/// Una línea para lo afecto y otra para lo exento.
fn descuento_global(xml: &mut Escritor, pedido: &Pedido) {
    let Some(porcentaje) = pedido.descuento_global else {
        return;
    };
    let (afecto, exento) = grupos(pedido);
    let lineas = [(afecto, false), (exento, true)];
    let presentes = lineas.into_iter().filter(|(hay, _)| *hay);
    for (numero, (_, es_exenta)) in (1..).zip(presentes) {
        xml.abrir("DscRcgGlobal");
        xml.dato("NroLinDR", numero);
        xml.dato("TpoMov", "D");
        xml.dato("TpoValor", "%");
        xml.dato("ValorDR", escribir_decimal(porcentaje));
        if es_exenta {
            xml.dato("IndExeDR", 1);
        }
        xml.cerrar("DscRcgGlobal");
    }
}
