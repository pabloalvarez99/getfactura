use rust_decimal::{Decimal, RoundingStrategy};

use crate::Moneda;

/// Lee `-?dígitos[.dígitos]`, solo ASCII, sin ceros a la izquierda ni `-0`.
/// Conserva los decimales como vienen escritos: `1.00` tiene 2.
/// `None` si tiene otra forma o no cabe exacto.
pub fn leer_decimal(texto: &str) -> Option<Decimal> {
    let numero = texto.strip_prefix('-').unwrap_or(texto);
    let (entero, fraccion) = numero.split_once('.').unwrap_or((numero, "0"));
    let son_digitos = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let cero_a_la_izquierda = entero.len() > 1 && entero.starts_with('0');
    if !son_digitos(entero) || !son_digitos(fraccion) || cero_a_la_izquierda {
        return None;
    }
    let valor = Decimal::from_str_exact(texto).ok()?;
    let menos_cero = texto.starts_with('-') && valor.is_zero();
    (!menos_cero).then_some(valor)
}

/// Escribe sin ceros sobrantes: `"3"`, `"1500.5"`.
pub fn escribir_decimal(valor: Decimal) -> String {
    valor.normalize().to_string()
}

/// La única regla de redondeo: a los decimales de la moneda, y la mitad se aleja del cero.
pub fn redondear(valor: Decimal, moneda: &Moneda) -> Decimal {
    let mut monto =
        valor.round_dp_with_strategy(moneda.decimales, RoundingStrategy::MidpointAwayFromZero);
    monto.rescale(moneda.decimales); // solo completa con ceros: 6 → 6.00
    monto
}
