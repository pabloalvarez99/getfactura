use getfactura_domain::{Contenido, Descuento, ErrorValidacion, Ficha, Perfil, perfil};
use rust_decimal::Decimal;
use time::macros::date;

use crate::montos::{con_iva_incluido, con_precios_netos};
use crate::texto::{error, revisar_texto};
use crate::{Correccion, Emisor, Montos, Pedido, Referencia, Tipo};

/// Pedido revisado, con sus montos. Solo `preparar` lo crea.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preparado {
    pub(crate) pedido: Pedido,
    pub(crate) montos: Montos,
}

impl Preparado {
    pub fn pedido(&self) -> &Pedido {
        &self.pedido
    }

    pub fn montos(&self) -> &Montos {
        &self.montos
    }
}

/// Todo lo que se puede revisar sin folio. Devuelve los montos ya calculados.
/// El código del error es el campo.
pub fn preparar(mut pedido: Pedido) -> Result<Preparado, ErrorValidacion> {
    let perfil = perfil("CL")?;
    if pedido.fecha < date!(2003 - 04 - 01) || pedido.fecha > date!(2050 - 12 - 31) {
        return Err(error(
            "fecha",
            "La fecha debe estar entre el 01-04-2003 y el 31-12-2050.",
        ));
    }
    revisar_referencia(&mut pedido)?;
    revisar_forma_de_pago(&pedido)?;
    let origen = match &pedido.referencia {
        Some(referencia) => referencia.origen,
        None => pedido.tipo,
    };
    pedido.emisor = revisar_emisor(perfil, pedido.emisor, pedido.tipo)?;
    pedido.receptor = match pedido.receptor {
        Some(ficha) => Some(revisar_receptor(perfil, ficha, pedido.tipo)?),
        None if origen.es_boleta() => None,
        None => return Err(error("cliente", "Falta elegir el cliente.")),
    };
    let montos = revisar_items(perfil, &mut pedido, origen)?;
    Ok(Preparado { pedido, montos })
}

fn revisar_forma_de_pago(pedido: &Pedido) -> Result<(), ErrorValidacion> {
    let es_factura = matches!(pedido.tipo, Tipo::Factura | Tipo::FacturaExenta);
    match (es_factura, pedido.forma_de_pago) {
        (true, None) => Err(error(
            "forma_de_pago",
            "Falta la forma de pago: contado o crédito.",
        )),
        (false, Some(_)) => Err(error(
            "forma_de_pago",
            "La forma de pago solo va en facturas.",
        )),
        _ => Ok(()),
    }
}

fn revisar_referencia(pedido: &mut Pedido) -> Result<(), ErrorValidacion> {
    let error = |mensaje: &str| Err(error("referencia", mensaje));
    let (tipo, fecha) = (pedido.tipo, pedido.fecha);
    let Some(referencia) = &mut pedido.referencia else {
        return if tipo.es_nota() {
            error("Falta el documento que corrige la nota.")
        } else {
            Ok(())
        };
    };
    if !tipo.es_nota() {
        return error("El documento que se corrige solo va en notas.");
    }
    if referencia.folio == 0 {
        return error("Falta el folio del documento que se corrige.");
    }
    if referencia.fecha > fecha {
        return error("La fecha del documento que se corrige no puede ser posterior a la nota.");
    }
    if referencia.origen.es_nota()
        || (!referencia.tipo.es_nota() && referencia.tipo != referencia.origen)
    {
        return error("La factura o boleta del comienzo no calza con el documento que se corrige.");
    }
    if let Some(problema) = correccion_que_no_va(tipo, referencia) {
        return error(problema);
    }
    referencia.razon = referencia.razon.trim().to_string();
    revisar_texto(&referencia.razon, 90)
        .or_else(|problema| error(&format!("La razón de la nota {problema}.")))
}

/// Los casos que da el formato 2.5 del SII para `CodRef`.
fn correccion_que_no_va(tipo: Tipo, referencia: &Referencia) -> Option<&'static str> {
    match (tipo, referencia.correccion, referencia.tipo) {
        (Tipo::NotaDebito, Correccion::Texto, _) => {
            Some("Un texto se corrige con una nota de crédito.")
        }
        (Tipo::NotaDebito, Correccion::Anula, corregido) if corregido != Tipo::NotaCredito => {
            Some("Una nota de débito solo puede anular una nota de crédito.")
        }
        (Tipo::NotaCredito, Correccion::Anula, Tipo::NotaCredito) => {
            Some("Una nota de crédito se anula con una nota de débito.")
        }
        _ => None,
    }
}

/// Dónde va el error de cada dato de una ficha.
struct Campos {
    quien: &'static str,
    identificador: &'static str,
    nombre: &'static str,
    actividad: &'static str,
    direccion: &'static str,
    localidad: &'static str,
    correo: &'static str,
    telefono: &'static str,
}

const EMPRESA: Campos = Campos {
    quien: "Empresa",
    identificador: "empresa.identificador",
    nombre: "empresa.nombre",
    actividad: "empresa.actividad",
    direccion: "empresa.direccion",
    localidad: "empresa.localidad",
    correo: "empresa.correo",
    telefono: "empresa.telefono",
};

const CLIENTE: Campos = Campos {
    quien: "Cliente",
    identificador: "cliente.identificador",
    nombre: "cliente.nombre",
    actividad: "cliente.actividad",
    direccion: "cliente.direccion",
    localidad: "cliente.localidad",
    correo: "cliente.correo",
    telefono: "cliente.telefono",
};

impl Campos {
    /// Lo que ya revisa domain, y el mínimo del RUT.
    fn limpiar(&self, perfil: &Perfil, ficha: Ficha) -> Result<Ficha, ErrorValidacion> {
        let ficha = ficha.validar(perfil).map_err(|falla| {
            let campo = match falla.codigo {
                "nombre_invalido" => self.nombre,
                "actividad_invalida" => self.actividad,
                "direccion_invalida" => self.direccion,
                "localidad_invalida" => self.localidad,
                "correo_invalido" => self.correo,
                "telefono_invalido" => self.telefono,
                _ => self.identificador,
            };
            error(campo, format!("{}: {}", self.quien, falla.mensaje))
        })?;
        if ficha.identificador.len() < "100000-0".len() {
            let mensaje = format!("{}: el RUT debe ser desde 100.000.", self.quien);
            return Err(error(self.identificador, mensaje));
        }
        Ok(ficha)
    }

    /// `nombre` va con artículo: «el giro».
    fn revisar(
        &self,
        campo: &'static str,
        nombre: &str,
        texto: &str,
        maximo: usize,
        obligatorio: bool,
    ) -> Result<(), ErrorValidacion> {
        if obligatorio && texto.is_empty() {
            return Err(error(campo, format!("{}: Falta {nombre}.", self.quien)));
        }
        revisar_texto(texto, maximo)
            .map_err(|problema| error(campo, format!("{}: {nombre} {problema}.", self.quien)))
    }
}

/// Los largos son del formato 2.5; el de la dirección es más corto que el del esquema (70).
fn revisar_emisor(perfil: &Perfil, emisor: Emisor, tipo: Tipo) -> Result<Emisor, ErrorValidacion> {
    let ficha = EMPRESA.limpiar(perfil, emisor.ficha)?;
    let exige = !tipo.es_boleta();
    let revisar = |campo, nombre, texto: &str, maximo, obligatorio| {
        EMPRESA.revisar(campo, nombre, texto, maximo, obligatorio)
    };
    revisar(EMPRESA.nombre, "la razón social", &ficha.nombre, 100, true)?;
    revisar(EMPRESA.actividad, "el giro", &ficha.actividad, 80, exige)?;
    revisar(
        EMPRESA.direccion,
        "la dirección",
        &ficha.direccion,
        60,
        exige,
    )?;
    revisar(EMPRESA.localidad, "la comuna", &ficha.localidad, 20, exige)?;
    if exige {
        // La boleta no lleva estos tres datos.
        revisar(EMPRESA.correo, "el correo", &ficha.correo, 80, false)?;
        revisar(EMPRESA.telefono, "el teléfono", &ficha.telefono, 20, false)?;
        revisar_actividades(&emisor.actividades)?;
    }
    Ok(Emisor { ficha, ..emisor })
}

fn revisar_actividades(actividades: &[u32]) -> Result<(), ErrorValidacion> {
    if !(1..=4).contains(&actividades.len()) {
        return Err(error(
            "empresa.actividades",
            "Empresa: pon de 1 a 4 códigos de actividad económica.",
        ));
    }
    // Los códigos que empiezan con 0, como 011101, llegan con cinco cifras.
    if actividades
        .iter()
        .any(|codigo| !(10_000..=999_999).contains(codigo))
    {
        return Err(error(
            "empresa.actividades",
            "Empresa: el código de actividad económica tiene 6 cifras.",
        ));
    }
    Ok(())
}

fn revisar_receptor(perfil: &Perfil, ficha: Ficha, tipo: Tipo) -> Result<Ficha, ErrorValidacion> {
    let ficha = CLIENTE.limpiar(perfil, ficha)?;
    let exige = matches!(tipo, Tipo::Factura | Tipo::FacturaExenta);
    let revisar = |campo, nombre, texto: &str, maximo, obligatorio| {
        CLIENTE.revisar(campo, nombre, texto, maximo, obligatorio)
    };
    revisar(CLIENTE.nombre, "la razón social", &ficha.nombre, 100, true)?;
    if !tipo.es_boleta() {
        // La boleta no lleva el giro del cliente.
        revisar(CLIENTE.actividad, "el giro", &ficha.actividad, 40, exige)?;
    }
    revisar(
        CLIENTE.direccion,
        "la dirección",
        &ficha.direccion,
        70,
        exige,
    )?;
    revisar(CLIENTE.localidad, "la comuna", &ficha.localidad, 20, exige)?;
    revisar(CLIENTE.correo, "el correo", &ficha.correo, 80, false)?;
    Ok(ficha)
}

/// `origen` es la factura o boleta de la que salen los precios.
fn revisar_items(
    perfil: &Perfil,
    pedido: &mut Pedido,
    origen: Tipo,
) -> Result<Montos, ErrorValidacion> {
    if pedido.items.is_empty() {
        return Err(error("items", "Falta agregar al menos un ítem."));
    }
    if !pedido.tipo.es_boleta() && pedido.items.len() > 60 {
        return Err(error("items", "El documento puede tener hasta 60 ítems."));
    }
    let contenido = Contenido {
        cliente_id: None,
        fecha: None,
        notas: String::new(),
        descuento_global: pedido.descuento_global,
        items: std::mem::take(&mut pedido.items),
    };
    pedido.items = contenido.validar(perfil)?.items;

    let calcular = if origen == Tipo::Boleta {
        con_iva_incluido
    } else {
        con_precios_netos
    };
    let montos = calcular(perfil, &pedido.items, pedido.descuento_global)?;
    for (posicion, (item, linea)) in (1..).zip(pedido.items.iter().zip(&montos.lineas)) {
        let error = |problema: &str| error("items", format!("Ítem {posicion}: {problema}."));
        revisar_texto(&item.descripcion, 200)
            .map_err(|problema| error(&format!("la descripción {problema}")))?;
        let con_porcentaje = matches!(item.descuento, Some(Descuento::Porcentaje(_)));
        if con_porcentaje && linea.descuento.is_zero() {
            return Err(error("el descuento no alcanza a un peso"));
        }
    }

    revisar_impuestos(pedido, origen)?;
    let solo_texto = pedido
        .referencia
        .as_ref()
        .is_some_and(|referencia| referencia.correccion == Correccion::Texto);
    if solo_texto && montos.lineas.iter().any(|linea| !linea.importe.is_zero()) {
        return Err(error(
            "items",
            "Una nota que corrige un texto lleva sus ítems en cero.",
        ));
    }
    if pedido.tipo == Tipo::Boleta && montos.neto <= Decimal::ZERO {
        return Err(error(
            "items",
            "El neto de la boleta debe ser mayor que cero.",
        ));
    }
    Ok(montos)
}

/// El tipo se elige; no se adivina.
fn revisar_impuestos(pedido: &Pedido, origen: Tipo) -> Result<(), ErrorValidacion> {
    let hay_afectos = pedido.items.iter().any(|item| item.impuesto != "exento");
    let origen_exento = matches!(origen, Tipo::FacturaExenta | Tipo::BoletaExenta);
    if pedido.tipo.es_nota() {
        if origen_exento && hay_afectos {
            let mensaje =
                "El documento que se corrige es exento: todos los ítems deben ser exentos.";
            return Err(error("items", mensaje));
        }
        return Ok(());
    }
    if origen_exento != hay_afectos {
        return Ok(());
    }
    let (que, corresponde) = match pedido.tipo {
        Tipo::Factura => ("Todos los ítems son exentos", Tipo::FacturaExenta),
        Tipo::Boleta => ("Todos los ítems son exentos", Tipo::BoletaExenta),
        Tipo::FacturaExenta => ("Hay ítems con IVA", Tipo::Factura),
        _ => ("Hay ítems con IVA", Tipo::Boleta),
    };
    Err(error(
        "tipo",
        format!("{que}: corresponde una {}.", corresponde.nombre()),
    ))
}
