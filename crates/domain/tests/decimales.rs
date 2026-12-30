#![allow(clippy::unwrap_used)]

mod comun;

use comun::{cl, d, inventado};
use getfactura_domain::{escribir_decimal, leer_decimal, redondear};
use rust_decimal::Decimal;

#[test]
fn lee_solo_la_forma_del_contrato() {
    for (texto, esperado) in [
        ("0", Decimal::ZERO),
        ("0.5", Decimal::new(5, 1)),
        ("3", Decimal::from(3)),
        ("1500.5", Decimal::new(15005, 1)),
        ("9999999999.9999", Decimal::new(99_999_999_999_999, 4)),
        ("-1.5", Decimal::new(-15, 1)),
    ] {
        assert_eq!(leer_decimal(texto), Some(esperado), "{texto:?}");
    }
    for texto in [
        "", " ", " 1", "1 ", "1 0", "1,5", "1e5", "1E5", "+1", ".5", "5.", ".", "-", "-.5", "--1",
        "1-", "1.2.3", "1_000", "1.5_0", "1\n", "0x1", "٣", "３", "NaN", "inf", "007", "00",
        "00.5", "-01", "-0", "-0.00",
    ] {
        assert_eq!(leer_decimal(texto), None, "{texto:?}");
    }
}

#[test]
fn conserva_los_decimales_escritos() {
    for (texto, decimales) in [("1", 0), ("100.0", 1), ("1.00000", 5), ("0.00000", 5)] {
        assert_eq!(leer_decimal(texto).unwrap().scale(), decimales, "{texto:?}");
    }
}

#[test]
fn lo_que_no_cabe_exacto_no_se_recorta() {
    assert_eq!(leer_decimal(&"9".repeat(40)), None);
    assert_eq!(leer_decimal("0.00000000000000000000000000001"), None);
    assert_eq!(leer_decimal("7922816251426433759354395033.55"), None);
}

#[test]
fn escribe_sin_ceros_sobrantes() {
    for (texto, esperado) in [
        ("3.0000", "3"),
        ("1500.50", "1500.5"),
        ("100", "100"),
        ("0.00", "0"),
        ("999999.9999", "999999.9999"),
    ] {
        assert_eq!(escribir_decimal(d(texto)), esperado, "{texto:?}");
    }
}

#[test]
fn la_mitad_se_aleja_del_cero() {
    for (valor, esperado) in [
        ("0.4999", "0"),
        ("0.5", "1"),
        ("1.5", "2"),
        ("2.5", "3"),
        ("-0.5", "-1"),
        ("-2.5", "-3"),
        ("2158.65", "2159"),
    ] {
        assert_eq!(redondear(d(valor), &cl().moneda), d(esperado), "{valor}");
    }
    let dos = inventado().moneda;
    for (valor, esperado) in [("1.005", "1.01"), ("1.0049", "1.00"), ("2.675", "2.68")] {
        assert_eq!(redondear(d(valor), &dos), d(esperado), "{valor}");
    }
    // El monto calculado lleva los decimales de la moneda.
    assert_eq!(redondear(d("6"), &dos).to_string(), "6.00");
    assert_eq!(redondear(d("6.0"), &cl().moneda).to_string(), "6");
}
