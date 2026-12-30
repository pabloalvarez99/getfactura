//! El neto de un precio que se acordó con impuesto incluido.
use rust_decimal::Decimal;

use crate::calculo::{PRECIO_TOPE, aplicar_porcentaje, problema_de_decimales};
use crate::{ErrorValidacion, Moneda, Perfil, redondear};

/// Un precio neto y el total que da, solo y con cantidad 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionDePrecio {
    pub precio: Decimal,
    pub total: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetoDePrecio {
    pub exacto: Option<OpcionDePrecio>,
    /// Si no hay exacto, los dos totales vecinos, primero el menor. Solo los que existen.
    pub cercanos: Vec<OpcionDePrecio>,
}

/// Busca el neto que da `con_impuesto` con el impuesto general del país.
pub fn quitar_impuesto(
    perfil: &Perfil,
    con_impuesto: Decimal,
) -> Result<NetoDePrecio, ErrorValidacion> {
    let error = |problema: &str| {
        ErrorValidacion::nuevo("precio_invalido", format!("El precio {problema}."))
    };
    let moneda = &perfil.moneda;
    if con_impuesto <= Decimal::ZERO {
        return Err(error("debe ser mayor que cero"));
    }
    if let Some(problema) = problema_de_decimales(con_impuesto, moneda.decimales) {
        return Err(error(&problema));
    }
    let tasa = perfil.impuestos.iter().find_map(|regla| regla.tasa);
    buscar(moneda, tasa.unwrap_or_default(), con_impuesto)
        .ok_or_else(|| error("es demasiado grande"))
}

/// `None` si el neto pasa del precio más alto que acepta un ítem.
fn buscar(moneda: &Moneda, tasa: Decimal, buscado: Decimal) -> Option<NetoDePrecio> {
    let paso = Decimal::new(1, moneda.decimales);
    let tope = Decimal::from(PRECIO_TOPE);
    let opcion = |precio: Decimal| {
        let impuesto = aplicar_porcentaje(precio, tasa, moneda)?;
        Some(OpcionDePrecio {
            precio,
            total: precio.checked_add(impuesto)?,
        })
    };
    // Un neto más alto siempre da un total más alto. La división solo dice dónde empezar, en
    // ese neto o en el siguiente: lo que vale es la cuenta de siempre, hacia adelante.
    let cerca = buscado / (Decimal::ONE + tasa / Decimal::ONE_HUNDRED);
    let mut menor = opcion(redondear(cerca, moneda).min(tope))?;
    if menor.total > buscado {
        menor = opcion(menor.precio - paso)?;
    }
    if menor.precio >= tope {
        return None;
    }
    if menor.total == buscado {
        return Some(NetoDePrecio {
            exacto: Some(menor),
            cercanos: Vec::new(),
        });
    }
    let mayor = opcion(menor.precio + paso)?;
    let existe = |opcion: &OpcionDePrecio| opcion.precio > Decimal::ZERO && opcion.precio < tope;
    Some(NetoDePrecio {
        exacto: None,
        cercanos: [menor, mayor].into_iter().filter(existe).collect(),
    })
}
