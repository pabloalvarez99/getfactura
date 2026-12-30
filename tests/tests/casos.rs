//! Revisa que `casos/calculo.json` esté bien escrito y que sus cuentas cierren.
//! No prueba el producto: eso lo hacen `calculo.rs` y el recorrido.
use rust_decimal::Decimal;
use serde_json::Value;
use std::collections::HashSet;

fn monto(valor: &Value) -> Decimal {
    let texto = valor.as_str().expect("monto en texto");
    let leido: Decimal = texto.parse().expect("monto");
    assert_eq!(leido.to_string(), texto, "forma del monto");
    assert_eq!(leido.scale(), 0, "CLP no lleva decimales");
    leido
}

#[test]
fn los_casos_estan_completos_y_cierran() {
    let todo: Value = serde_json::from_str(include_str!("../casos/calculo.json")).expect("JSON");
    let contrato = include_str!("../../docs/contrato.md");
    let casos = todo["casos"].as_array().expect("casos");
    assert!(casos.len() >= 25, "faltan casos");
    let mut nombres = HashSet::new();
    for caso in casos {
        let nombre = caso["nombre"].as_str().expect("nombre");
        assert!(nombres.insert(nombre), "nombre repetido: {nombre}");
        assert!(
            caso["cuenta"].as_array().is_some_and(|c| !c.is_empty()),
            "sin cuenta: {nombre}"
        );
        let items = caso["entrada"]["items"].as_array().expect("items");
        let veces = caso["repetir"].as_u64().unwrap_or(1);
        assert!(veces == 1 || items.len() == 1, "repetir: {nombre}");
        if let Some(code) = caso["error"].as_str() {
            assert!(caso.get("totales").is_none(), "{nombre}");
            assert!(contrato.contains(&format!("`{code}`")), "code: {nombre}");
            continue;
        }
        let t = &caso["totales"];
        let lineas = t["lineas"].as_array().expect("lineas");
        assert_eq!(lineas.len(), items.len(), "{nombre}");
        let mut subtotal = Decimal::ZERO;
        for linea in lineas {
            let importe = monto(&linea["importe"]);
            assert_eq!(
                monto(&linea["bruto"]) - monto(&linea["descuento"]),
                importe,
                "{nombre}"
            );
            subtotal += importe * Decimal::from(veces);
        }
        let impuestos = t["impuestos"].as_array().expect("impuestos");
        let neto: Decimal = impuestos.iter().map(|i| monto(&i["base"])).sum();
        let impuesto: Decimal = impuestos.iter().map(|i| monto(&i["monto"])).sum();
        assert_eq!(monto(&t["subtotal"]), subtotal, "{nombre}");
        assert_eq!(monto(&t["neto"]), neto, "{nombre}");
        assert_eq!(
            subtotal - monto(&t["descuento_global"]),
            neto + monto(&t["exento"]),
            "{nombre}"
        );
        assert_eq!(
            monto(&t["total"]),
            neto + monto(&t["exento"]) + impuesto,
            "{nombre}"
        );
    }
}
