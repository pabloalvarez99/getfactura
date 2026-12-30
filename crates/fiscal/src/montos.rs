use getfactura_domain::{ErrorValidacion, Item, Linea, Perfil, calcular, redondear};
use rust_decimal::Decimal;

/// Montos en pesos, ya redondeados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Montos {
    pub lineas: Vec<Linea>,
    pub subtotal: Decimal,
    pub descuento_global: Decimal,
    pub neto: Decimal,
    pub exento: Decimal,
    pub iva: Decimal,
    pub total: Decimal,
    /// Las líneas y los descuentos incluyen el IVA.
    pub con_iva: bool,
}

/// Las fórmulas del contrato. Sin ítems afectos, el IVA queda en cero.
///
/// SIN CONFIRMAR: cómo redondea el SII el IVA. `calcular` aleja la mitad del cero; un ejemplo
/// del SII de 2003 corta (426.226 × 18 % = 76.720,68 y pone 76.720).
pub(crate) fn con_precios_netos(
    perfil: &Perfil,
    items: &[Item],
    descuento_global: Option<Decimal>,
) -> Result<Montos, ErrorValidacion> {
    let totales = calcular(perfil, items, descuento_global)?;
    Ok(Montos {
        iva: totales
            .impuestos
            .iter()
            .map(|impuesto| impuesto.monto)
            .sum(),
        lineas: totales.lineas,
        subtotal: totales.subtotal,
        descuento_global: totales.descuento_global,
        neto: totales.neto,
        exento: totales.exento,
        total: totales.total,
        con_iva: false,
    })
}

/// Boletas afectas y sus notas: el total es la suma de las líneas y el IVA se saca de adentro.
///
/// SIN CONFIRMAR: el formato dice que el IVA es la tasa por el neto. Aquí es lo que falta para
/// el total cobrado, y puede diferir en un peso.
pub(crate) fn con_iva_incluido(
    perfil: &Perfil,
    items: &[Item],
    descuento_global: Option<Decimal>,
) -> Result<Montos, ErrorValidacion> {
    let montos = con_precios_netos(perfil, items, descuento_global)?;
    let afecto = montos.neto;
    let neto = redondear(afecto / Decimal::new(119, 2), &perfil.moneda);
    Ok(Montos {
        neto,
        iva: afecto - neto,
        total: afecto + montos.exento,
        con_iva: true,
        ..montos
    })
}
