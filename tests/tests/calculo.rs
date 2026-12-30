//! Los casos hechos a mano contra `getfactura_domain::calcular`.
use getfactura_domain::{Descuento, Item, calcular, leer_decimal, perfil};
use rust_decimal::Decimal;
use serde_json::{Value, json};

fn decimal(valor: &Value) -> Decimal {
    let texto = valor.as_str().expect("texto");
    leer_decimal(texto).unwrap_or_else(|| panic!("no se leyó {texto}"))
}

fn item(valor: &Value) -> Item {
    let descuento = &valor["descuento"];
    Item {
        descripcion: valor["descripcion"].as_str().expect("texto").into(),
        cantidad: decimal(&valor["cantidad"]),
        precio_unitario: decimal(&valor["precio_unitario"]),
        descuento: match descuento["tipo"].as_str() {
            None => None,
            Some("porcentaje") => Some(Descuento::Porcentaje(decimal(&descuento["valor"]))),
            Some(_) => Some(Descuento::Monto(decimal(&descuento["valor"]))),
        },
        impuesto: valor["impuesto"].as_str().expect("texto").into(),
    }
}

fn repetido<T: Clone>(lista: Vec<T>, caso: &Value) -> Vec<T> {
    match caso["repetir"].as_u64() {
        Some(veces) => vec![lista[0].clone(); veces as usize],
        None => lista,
    }
}

#[test]
fn casos_a_mano() {
    let todo: Value = serde_json::from_str(include_str!("../casos/calculo.json")).expect("JSON");
    let cl = perfil("CL").expect("perfil");
    for caso in todo["casos"].as_array().expect("casos") {
        let nombre = &caso["nombre"];
        let entrada = &caso["entrada"];
        let items = entrada["items"].as_array().expect("items");
        let items = repetido(items.iter().map(item).collect(), caso);
        let global = &entrada["descuento_global"];
        let global = (!global.is_null()).then(|| decimal(global));
        let resultado = calcular(cl, &items, global);
        if let Some(code) = caso["error"].as_str() {
            let error = resultado
                .err()
                .unwrap_or_else(|| panic!("aceptó: {nombre}"));
            assert_eq!(error.codigo, code, "{nombre}");
            let incluye = caso["mensaje_incluye"].as_str().unwrap_or_default();
            assert!(
                error.mensaje.contains(incluye),
                "{nombre}: {}",
                error.mensaje
            );
            continue;
        }
        let t = resultado.unwrap_or_else(|e| panic!("{nombre}: {}", e.mensaje));
        let lineas: Vec<_> = t
            .lineas
            .iter()
            .map(|l| json!({"bruto":l.bruto.to_string(),"descuento":l.descuento.to_string(),"importe":l.importe.to_string()}))
            .collect();
        let impuestos: Vec<_> = t
            .impuestos
            .iter()
            .map(|i| json!({"codigo":i.codigo,"nombre":i.nombre,"tasa":i.tasa.to_string(),"base":i.base.to_string(),"monto":i.monto.to_string()}))
            .collect();
        let obtenido = json!({"moneda":"CLP","lineas":lineas,"subtotal":t.subtotal.to_string(),
            "descuento_global":t.descuento_global.to_string(),"neto":t.neto.to_string(),
            "exento":t.exento.to_string(),"impuestos":impuestos,"total":t.total.to_string()});
        let mut esperado = caso["totales"].clone();
        let lineas = esperado["lineas"].as_array().expect("lineas").clone();
        esperado["lineas"] = json!(repetido(lineas, caso));
        assert_eq!(obtenido, esperado, "{nombre}");
    }
}
