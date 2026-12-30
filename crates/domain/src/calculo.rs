use rust_decimal::Decimal;

use crate::texto::limpiar_texto;
use crate::{Descuento, ErrorValidacion, Item, Moneda, Perfil, redondear};

/// Un precio unitario siempre es menor que esto.
pub(crate) const PRECIO_TOPE: u64 = 10_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linea {
    pub bruto: Decimal,
    pub descuento: Decimal,
    pub importe: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpuestoCalculado {
    pub codigo: &'static str,
    pub nombre: &'static str,
    pub tasa: Decimal,
    pub base: Decimal,
    pub monto: Decimal,
}

/// Montos ya redondeados, con los decimales de la moneda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totales {
    pub lineas: Vec<Linea>,
    pub subtotal: Decimal,
    pub descuento_global: Decimal,
    pub neto: Decimal,
    pub exento: Decimal,
    /// Solo las reglas usadas, en el orden del perfil.
    pub impuestos: Vec<ImpuestoCalculado>,
    pub total: Decimal,
}

/// Revisa los datos y calcula, en el orden de la sección 2 del contrato.
pub fn calcular(
    perfil: &Perfil,
    items: &[Item],
    descuento_global: Option<Decimal>,
) -> Result<Totales, ErrorValidacion> {
    revisar_items(perfil, items)?;
    revisar_descuento_global(descuento_global)?;
    sumar(perfil, items, descuento_global).ok_or_else(|| {
        ErrorValidacion::nuevo("datos_invalidos", "Los montos son demasiado grandes.")
    })
}

/// `None` si un monto no cabe. Con los límites del contrato no ocurre.
fn sumar(perfil: &Perfil, items: &[Item], descuento_global: Option<Decimal>) -> Option<Totales> {
    let moneda = &perfil.moneda;
    let cero = redondear(Decimal::ZERO, moneda);
    let lineas = items
        .iter()
        .map(|item| calcular_linea(item, moneda))
        .collect::<Option<Vec<_>>>()?;
    let mut totales = Totales {
        lineas: Vec::new(),
        subtotal: cero,
        descuento_global: cero,
        neto: cero,
        exento: cero,
        impuestos: Vec::new(),
        total: cero,
    };
    for regla in perfil.impuestos {
        let mut importes = items
            .iter()
            .zip(&lineas)
            .filter(|(item, _)| item.impuesto == regla.codigo)
            .map(|(_, linea)| linea.importe)
            .peekable();
        if importes.peek().is_none() {
            continue;
        }
        let subtotal = importes.try_fold(cero, |suma, importe| suma.checked_add(importe))?;
        let descuento = match descuento_global {
            Some(porcentaje) => aplicar_porcentaje(subtotal, porcentaje, moneda)?,
            None => cero,
        };
        let base = subtotal.checked_sub(descuento)?;
        totales.subtotal = totales.subtotal.checked_add(subtotal)?;
        totales.descuento_global = totales.descuento_global.checked_add(descuento)?;
        totales.total = totales.total.checked_add(base)?;
        match regla.tasa {
            Some(tasa) => {
                let monto = aplicar_porcentaje(base, tasa, moneda)?;
                totales.neto = totales.neto.checked_add(base)?;
                totales.total = totales.total.checked_add(monto)?;
                totales.impuestos.push(ImpuestoCalculado {
                    codigo: regla.codigo,
                    nombre: regla.nombre,
                    tasa,
                    base,
                    monto,
                });
            }
            None => totales.exento = totales.exento.checked_add(base)?,
        }
    }
    totales.lineas = lineas;
    Some(totales)
}

fn calcular_linea(item: &Item, moneda: &Moneda) -> Option<Linea> {
    let bruto = calcular_bruto(item, moneda)?;
    let descuento = match item.descuento {
        Some(Descuento::Porcentaje(porcentaje)) => aplicar_porcentaje(bruto, porcentaje, moneda)?,
        Some(Descuento::Monto(monto)) => redondear(monto, moneda),
        None => redondear(Decimal::ZERO, moneda),
    };
    Some(Linea {
        bruto,
        descuento,
        importe: bruto.checked_sub(descuento)?,
    })
}

fn calcular_bruto(item: &Item, moneda: &Moneda) -> Option<Decimal> {
    let bruto = item.cantidad.checked_mul(item.precio_unitario)?;
    Some(redondear(bruto, moneda))
}

pub(crate) fn aplicar_porcentaje(
    monto: Decimal,
    porcentaje: Decimal,
    moneda: &Moneda,
) -> Option<Decimal> {
    let parte = monto
        .checked_mul(porcentaje)?
        .checked_div(Decimal::ONE_HUNDRED)?;
    Some(redondear(parte, moneda))
}

pub(crate) fn revisar_descuento_global(descuento: Option<Decimal>) -> Result<(), ErrorValidacion> {
    match descuento.and_then(problema_de_porcentaje) {
        Some(problema) => Err(ErrorValidacion::nuevo(
            "descuento_global_invalido",
            format!("El descuento global {problema}."),
        )),
        None => Ok(()),
    }
}

pub(crate) fn revisar_items(perfil: &Perfil, items: &[Item]) -> Result<(), ErrorValidacion> {
    if items.len() > 100 {
        return Err(ErrorValidacion::nuevo(
            "demasiados_items",
            "Un borrador puede tener hasta 100 ítems.",
        ));
    }
    for (posicion, item) in (1..).zip(items) {
        revisar_item(perfil, posicion, item)?;
    }
    Ok(())
}

fn revisar_item(perfil: &Perfil, posicion: usize, item: &Item) -> Result<(), ErrorValidacion> {
    let error = |codigo: &'static str, problema: &str| {
        ErrorValidacion::nuevo(codigo, format!("Ítem {posicion}: {problema}."))
    };

    let descripcion = limpiar_texto(&item.descripcion, 200)
        .map_err(|p| error("descripcion_invalida", &format!("la descripción {p}")))?;
    if descripcion.is_empty() {
        return Err(error("descripcion_invalida", "falta la descripción"));
    }

    let cantidad = item.cantidad;
    if cantidad <= Decimal::ZERO {
        return Err(error(
            "cantidad_invalida",
            "la cantidad debe ser mayor que cero",
        ));
    }
    if cantidad >= Decimal::from(1_000_000) {
        return Err(error(
            "cantidad_invalida",
            "la cantidad debe ser menor que un millón",
        ));
    }
    if cantidad.scale() > 4 {
        return Err(error(
            "cantidad_invalida",
            "la cantidad puede tener hasta 4 decimales",
        ));
    }

    let precio = item.precio_unitario;
    if precio < Decimal::ZERO {
        return Err(error(
            "precio_invalido",
            "el precio no puede ser menor que cero",
        ));
    }
    if precio >= Decimal::from(PRECIO_TOPE) {
        return Err(error(
            "precio_invalido",
            "el precio debe ser menor que 10 mil millones",
        ));
    }
    if precio.scale() > 4 {
        return Err(error(
            "precio_invalido",
            "el precio puede tener hasta 4 decimales",
        ));
    }

    let problema = match item.descuento {
        Some(Descuento::Porcentaje(porcentaje)) => problema_de_porcentaje(porcentaje),
        Some(Descuento::Monto(monto)) => {
            let bruto = calcular_bruto(item, &perfil.moneda)
                .ok_or_else(|| error("datos_invalidos", "el monto es demasiado grande"))?;
            problema_de_monto(monto, bruto, perfil.moneda.decimales)
        }
        None => None,
    };
    if let Some(problema) = problema {
        return Err(error(
            "descuento_invalido",
            &format!("el descuento {problema}"),
        ));
    }

    if !perfil
        .impuestos
        .iter()
        .any(|regla| regla.codigo == item.impuesto)
    {
        return Err(error("impuesto_invalido", "elige un impuesto de la lista"));
    }
    Ok(())
}

/// Completa la frase «el descuento …».
fn problema_de_porcentaje(valor: Decimal) -> Option<String> {
    if valor <= Decimal::ZERO {
        Some("debe ser mayor que cero".to_string())
    } else if valor > Decimal::ONE_HUNDRED {
        Some("no puede pasar de 100 %".to_string())
    } else if valor.scale() > 2 {
        Some("puede tener hasta 2 decimales".to_string())
    } else {
        None
    }
}

/// Completa la frase «el descuento …».
fn problema_de_monto(valor: Decimal, bruto: Decimal, decimales: u32) -> Option<String> {
    if valor <= Decimal::ZERO {
        Some("debe ser mayor que cero".to_string())
    } else if valor > bruto {
        Some("no puede ser mayor que el valor del ítem".to_string())
    } else {
        problema_de_decimales(valor, decimales)
    }
}

/// Completa la frase «el descuento …» o «el precio …».
pub(crate) fn problema_de_decimales(valor: Decimal, decimales: u32) -> Option<String> {
    if valor.scale() <= decimales {
        None
    } else if decimales == 0 {
        Some("no puede tener decimales".to_string())
    } else {
        Some(format!("puede tener hasta {decimales} decimales"))
    }
}
