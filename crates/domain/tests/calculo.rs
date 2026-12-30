#![allow(clippy::unwrap_used)]

mod comun;

use comun::{cl, d, inventado, item};
use getfactura_domain::Descuento::{Monto, Porcentaje};
use getfactura_domain::*;
use rust_decimal::Decimal;

/// subtotal, descuento global, neto, exento, total.
fn resumen(t: &Totales) -> [String; 5] {
    [t.subtotal, t.descuento_global, t.neto, t.exento, t.total].map(escribir_decimal)
}

#[test]
fn ejemplo_a_mano_del_contrato() {
    let items = [
        item("3", "15990", Some(Porcentaje(d("10"))), "iva"),
        item("1", "20000", None, "exento"),
    ];
    let t = calcular(cl(), &items, Some(d("5"))).unwrap();
    let linea = |b, de, i| Linea {
        bruto: d(b),
        descuento: d(de),
        importe: d(i),
    };
    let esperado = Totales {
        lineas: vec![
            linea("47970", "4797", "43173"),
            linea("20000", "0", "20000"),
        ],
        subtotal: d("63173"),
        descuento_global: d("3159"),
        neto: d("41014"),
        exento: d("19000"),
        impuestos: vec![ImpuestoCalculado {
            codigo: "iva",
            nombre: "IVA 19 %",
            tasa: d("19"),
            base: d("41014"),
            monto: d("7793"),
        }],
        total: d("67807"),
    };
    assert_eq!(t, esperado);
}

#[test]
fn casos_simples() {
    let sin_items = calcular(cl(), &[], Some(d("5"))).unwrap();
    assert_eq!(resumen(&sin_items), ["0", "0", "0", "0", "0"]);
    assert!(sin_items.lineas.is_empty() && sin_items.impuestos.is_empty());

    let exento = calcular(cl(), &[item("2", "500", None, "exento")], None).unwrap();
    assert_eq!(resumen(&exento), ["1000", "0", "0", "1000", "1000"]);
    assert!(exento.impuestos.is_empty());

    let iva = calcular(cl(), &[item("2", "500", None, "iva")], None).unwrap();
    assert_eq!(resumen(&iva), ["1000", "0", "1000", "0", "1190"]);

    let regalo = [item("2", "500", Some(Porcentaje(d("100"))), "iva")];
    let regalo = calcular(cl(), &regalo, None).unwrap();
    assert_eq!(resumen(&regalo), ["0", "0", "0", "0", "0"]);
    assert_eq!(regalo.lineas[0].descuento, d("1000"));

    let mezcla = [
        item("2", "500", None, "iva"),
        item("1", "300", None, "exento"),
    ];
    let todo = calcular(cl(), &mezcla, Some(d("100"))).unwrap();
    assert_eq!(resumen(&todo), ["1300", "1300", "0", "0", "0"]);

    let monto = [item("1", "1000", Some(Monto(d("1000"))), "iva")];
    assert_eq!(
        resumen(&calcular(cl(), &monto, None).unwrap()),
        ["0", "0", "0", "0", "0"]
    );
}

#[test]
fn el_impuesto_va_por_grupo_y_no_por_linea() {
    // Por línea sería R(0,57) × 3 = 3. Por grupo es R(1,71) = 2.
    let t = calcular(cl(), &vec![item("1", "3", None, "iva"); 3], None).unwrap();
    assert_eq!(t.impuestos[0].monto, d("2"));
}

#[test]
fn otra_moneda_con_dos_tasas() {
    // 59,97 + 10 % (6,00) y R(0,335) = 0,34 + 5,5 % (0,02).
    let items = [
        item("1", "0.335", None, "reducido"),
        item("3", "19.99", None, "general"),
    ];
    let t = calcular(&inventado(), &items, None).unwrap();
    assert_eq!(resumen(&t), ["60.31", "0", "60.31", "0", "66.33"]);
    let impuestos: Vec<_> = t
        .impuestos
        .iter()
        .map(|i| (i.codigo, i.base.to_string(), i.monto.to_string()))
        .collect();
    let par = |c, b: &str, m: &str| (c, b.to_string(), m.to_string());
    assert_eq!(
        impuestos,
        [
            par("general", "59.97", "6.00"),
            par("reducido", "0.34", "0.02")
        ]
    );
}

#[test]
fn maximos_por_cien_items_sin_perder_exactitud() {
    let items = vec![item("999999.9999", "9999999999.9999", None, "iva"); 100];
    let t = calcular(cl(), &items, None).unwrap();
    assert_eq!(t.lineas[0].bruto, d("9999999998999900"));
    assert_eq!(t.neto, d("999999999899990000"));
    assert_eq!(t.impuestos[0].monto, d("189999999980998100"));
    assert_eq!(t.total, d("1189999999880988100"));

    let items = vec![
        item(
            "999999.9999",
            "9999999999.9999",
            Some(Porcentaje(d("0.01"))),
            "libre"
        );
        100
    ];
    let t = calcular(&inventado(), &items, Some(d("0.01"))).unwrap();
    assert_eq!(t.lineas[0].descuento, d("999999999899.99"));
    assert_eq!(t.lineas[0].importe, d("9998999999000000.01"));
    assert_eq!(t.subtotal, d("999899999900000001.00"));
    assert_eq!(t.descuento_global, d("99989999990000"));
    assert_eq!(t.total, d("999800009900010001"));
}

#[test]
fn valida_antes_de_calcular() {
    let codigo = |items: &[Item], global| calcular(cl(), items, global).unwrap_err().codigo;
    assert_eq!(
        codigo(&[item("0", "1", None, "iva")], None),
        "cantidad_invalida"
    );
    assert_eq!(
        codigo(&[item("1", "1", None, "otro")], None),
        "impuesto_invalido"
    );
    // En el ejemplo de «calculo», los ítems van antes que el descuento global.
    assert_eq!(
        codigo(&[item("0", "1", None, "iva")], Some(d("0"))),
        "cantidad_invalida"
    );
    assert_eq!(codigo(&[], Some(d("101"))), "descuento_global_invalido");
    assert_eq!(
        codigo(&vec![item("1", "1", None, "iva"); 101], None),
        "demasiados_items"
    );
}

/// Azar con semilla fija (xorshift), para que la prueba dé siempre lo mismo.
struct Azar(u64);
impl Azar {
    fn hasta(&mut self, tope: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % (tope + 1)
    }
}

/// División entera con la mitad hacia arriba (solo positivos).
fn dividir(a: i128, b: i128) -> i128 {
    (a + b / 2) / b
}

/// Repite la cuenta con enteros, sin usar el código que se prueba.
#[test]
fn muchas_combinaciones_contra_una_cuenta_con_enteros() {
    let mut azar = Azar(20_261_223);
    let otro = inventado();
    for vuelta in 0..5_000 {
        let perfil = if vuelta % 2 == 0 { cl() } else { &otro };
        let decimales = perfil.moneda.decimales;
        let escala = 10_i128.pow(decimales);
        let mut items = Vec::new();
        let mut importes = Vec::new(); // (impuesto, importe)
        for _ in 0..azar.hasta(8) {
            let cantidad = 1 + azar.hasta(500_000) as i128; // diezmilésimas
            let precio = azar.hasta(900_000_000) as i128;
            let bruto = dividir(cantidad * precio * escala, 100_000_000);
            let (descuento, rebaja) = match azar.hasta(2) {
                1 => {
                    let p = 1 + azar.hasta(9_999) as i128;
                    let valor = Decimal::from_i128_with_scale(p, 2);
                    (Some(Porcentaje(valor)), dividir(bruto * p, 10_000))
                }
                2 if bruto > 0 => {
                    let m = 1 + azar.hasta(bruto as u64 - 1) as i128;
                    (Some(Monto(Decimal::from_i128_with_scale(m, decimales))), m)
                }
                _ => (None, 0),
            };
            let regla = azar.hasta(perfil.impuestos.len() as u64 - 1) as usize;
            items.push(Item {
                descripcion: "Producto".to_string(),
                cantidad: Decimal::from_i128_with_scale(cantidad, 4),
                precio_unitario: Decimal::from_i128_with_scale(precio, 4),
                descuento,
                impuesto: perfil.impuestos[regla].codigo.to_string(),
            });
            importes.push((regla, bruto - rebaja));
        }
        let global = azar.hasta(1) as i128 * (1 + azar.hasta(9_999) as i128);
        let descuento_global = (global > 0).then(|| Decimal::from_i128_with_scale(global, 2));

        let (mut subtotal, mut rebajas, mut neto, mut exento, mut impuestos) = (0, 0, 0, 0, 0);
        for (n, regla) in perfil.impuestos.iter().enumerate() {
            let suma: i128 = importes
                .iter()
                .filter(|(r, _)| *r == n)
                .map(|(_, i)| i)
                .sum();
            let rebaja = dividir(suma * global, 10_000);
            subtotal += suma;
            rebajas += rebaja;
            match regla.tasa {
                Some(tasa) => {
                    let decimos = (tasa * Decimal::TEN).mantissa()
                        / 10_i128.pow((tasa * Decimal::TEN).scale());
                    neto += suma - rebaja;
                    impuestos += dividir((suma - rebaja) * decimos, 1_000);
                }
                None => exento += suma - rebaja,
            }
        }

        let t = calcular(perfil, &items, descuento_global).unwrap();
        let monto = |n| Decimal::from_i128_with_scale(n, decimales);
        assert_eq!(t.subtotal, monto(subtotal), "vuelta {vuelta}");
        assert_eq!(t.descuento_global, monto(rebajas), "vuelta {vuelta}");
        assert_eq!(t.neto, monto(neto), "vuelta {vuelta}");
        assert_eq!(t.exento, monto(exento), "vuelta {vuelta}");
        assert_eq!(t.total, monto(neto + exento + impuestos), "vuelta {vuelta}");

        let suma: Decimal = t.impuestos.iter().map(|i| i.monto).sum();
        assert_eq!(t.subtotal - t.descuento_global, t.neto + t.exento);
        assert_eq!(t.total, t.neto + t.exento + suma);
        assert_eq!(t.subtotal, t.lineas.iter().map(|l| l.importe).sum());
        assert_eq!(t.total.scale(), decimales);
    }
}
