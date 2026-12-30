#![allow(clippy::unwrap_used)]

mod comun;

use comun::{cl, contenido, d, ficha, inventado, item};
use getfactura_domain::*;
use time::macros::date;

fn error(items: Vec<Item>) -> (&'static str, String) {
    let e = contenido(items).validar(cl()).unwrap_err();
    (e.codigo, e.mensaje)
}

/// Prueba el ítem en segundo lugar: todo error suyo debe empezar con «Ítem 2: ».
fn codigo(i: Item) -> Option<&'static str> {
    let items = vec![item("1", "1", None, "iva"), i];
    let e = contenido(items).validar(cl()).err()?;
    assert!(e.mensaje.starts_with("Ítem 2: "), "{}", e.mensaje);
    Some(e.codigo)
}

#[test]
fn limpia_los_textos() {
    let mut c = contenido(vec![item("1", "1", None, "iva")]);
    c.notas = "  una\nnota \n".to_string();
    c.items[0].descripcion = " Harina 25 kg ".to_string();
    let c = c.validar(cl()).unwrap();
    assert_eq!(c.notas, "una\nnota");
    assert_eq!(c.items[0].descripcion, "Harina 25 kg");
}

#[test]
fn mensaje_para_el_comerciante() {
    let items = vec![item("1", "1", None, "iva"), item("0", "1", None, "iva")];
    let esperado = "Ítem 2: la cantidad debe ser mayor que cero.".to_string();
    assert_eq!(error(items), ("cantidad_invalida", esperado));
}

#[test]
fn limites_de_cantidad_y_precio() {
    for v in ["0.0001", "1", "999999.9999"] {
        assert_eq!(codigo(item(v, "1", None, "iva")), None, "{v}");
    }
    for v in ["0", "-1", "0.00001", "1.00000", "999999.99991", "1000000"] {
        assert_eq!(
            codigo(item(v, "1", None, "iva")),
            Some("cantidad_invalida"),
            "{v}"
        );
    }
    for v in ["0", "0.0001", "9999999999.9999"] {
        assert_eq!(codigo(item("1", v, None, "iva")), None, "{v}");
    }
    for v in [
        "-0.0001",
        "0.00001",
        "0.00000",
        "9999999999.99991",
        "10000000000",
    ] {
        assert_eq!(
            codigo(item("1", v, None, "iva")),
            Some("precio_invalido"),
            "{v}"
        );
    }
}

#[test]
fn limites_de_descuento() {
    use Descuento::{Monto, Porcentaje};
    let con = |desc| codigo(item("1", "1000", Some(desc), "iva"));
    for v in ["0.01", "99.99", "100"] {
        assert_eq!(con(Porcentaje(d(v))), None, "{v} %");
    }
    for v in ["0", "-1", "0.001", "5.000", "100.01"] {
        assert_eq!(con(Porcentaje(d(v))), Some("descuento_invalido"), "{v} %");
    }
    for v in ["1", "1000"] {
        assert_eq!(con(Monto(d(v))), None, "{v}");
    }
    for v in ["0", "-1", "0.5", "100.0", "1001"] {
        assert_eq!(con(Monto(d(v))), Some("descuento_invalido"), "{v}");
    }
    // El tope del monto es el bruto ya redondeado, y los decimales los pone la moneda.
    assert_eq!(codigo(item("0.5", "1", Some(Monto(d("1"))), "iva")), None);
    let dos = |v| {
        let i = item("1", "10", Some(Monto(d(v))), "general");
        contenido(vec![i]).validar(&inventado()).is_ok()
    };
    assert!(dos("0.01") && dos("10") && !dos("0.001") && !dos("10.01"));
}

#[test]
fn limites_de_descuento_global() {
    let con = |v| {
        let mut c = contenido(vec![]);
        c.descuento_global = Some(d(v));
        c.validar(cl()).err().map(|e| e.codigo)
    };
    for v in ["0.01", "100"] {
        assert_eq!(con(v), None, "{v}");
    }
    for v in ["0", "-1", "0.001", "5.000", "100.01"] {
        assert_eq!(con(v), Some("descuento_global_invalido"), "{v}");
    }
}

#[test]
fn limites_de_textos_e_items() {
    let desc = |t: &str| {
        let mut i = item("1", "1", None, "iva");
        i.descripcion = t.to_string();
        codigo(i)
    };
    assert_eq!(desc("ñ"), None);
    assert_eq!(desc(&"ñ".repeat(200)), None);
    for malo in ["", "  ", "a\nb", &"ñ".repeat(201)] {
        assert_eq!(desc(malo), Some("descripcion_invalida"), "{malo:?}");
    }

    let notas = |t: &str| {
        let mut c = contenido(vec![]);
        c.notas = t.to_string();
        c.validar(cl()).err().map(|e| e.codigo)
    };
    assert_eq!(notas(""), None);
    assert_eq!(notas("a\nb"), None);
    assert_eq!(notas(&"ñ".repeat(1000)), None);
    for malo in ["a\tb", "a\r\nb", "a\u{7f}b", &"ñ".repeat(1001)] {
        assert_eq!(notas(malo), Some("notas_invalidas"), "{malo:?}");
    }

    assert!(contenido(vec![]).validar(cl()).is_ok());
    assert!(
        contenido(vec![item("1", "1", None, "iva"); 100])
            .validar(cl())
            .is_ok()
    );
    assert_eq!(
        error(vec![item("1", "1", None, "iva"); 101]).0,
        "demasiados_items"
    );
}

#[test]
fn impuesto_debe_ser_del_perfil() {
    assert_eq!(codigo(item("1", "1", None, "exento")), None);
    for malo in ["", "IVA", "general"] {
        assert_eq!(
            codigo(item("1", "1", None, malo)),
            Some("impuesto_invalido"),
            "{malo:?}"
        );
    }
}

#[test]
fn informa_el_primer_error() {
    let mut malo = item("0", "-1", Some(Descuento::Porcentaje(d("0"))), "otro");
    malo.descripcion = String::new();
    let mut c = contenido(vec![malo; 101]);
    c.notas = "\u{1}a".to_string();
    c.descuento_global = Some(d("0"));
    let ver = |c: &Contenido| c.clone().validar(cl()).unwrap_err().codigo;

    assert_eq!(ver(&c), "notas_invalidas");
    c.notas.clear();
    assert_eq!(ver(&c), "descuento_global_invalido");
    c.descuento_global = None;
    assert_eq!(ver(&c), "demasiados_items");
    c.items.truncate(1);
    assert_eq!(ver(&c), "descripcion_invalida");
    c.items[0].descripcion = "a".to_string();
    assert_eq!(ver(&c), "cantidad_invalida");
    c.items[0].cantidad = d("1");
    assert_eq!(ver(&c), "precio_invalido");
    c.items[0].precio_unitario = d("1");
    assert_eq!(ver(&c), "descuento_invalido");
    c.items[0].descuento = None;
    assert_eq!(ver(&c), "impuesto_invalido");
    c.items[0].impuesto = "iva".to_string();
    assert!(c.validar(cl()).is_ok());
}

#[test]
fn cada_faltante_por_separado_y_todos_juntos() {
    let mut completo = contenido(vec![item("1", "1", None, "iva")]);
    completo.fecha = Some(date!(2026 - 12 - 23));
    let campos = |empresa: &Ficha, cliente: Option<&Ficha>, c: &Contenido| -> Vec<&'static str> {
        let lista = faltantes(cl(), empresa, cliente, c);
        assert!(lista.iter().all(|f| !f.mensaje.is_empty()));
        lista.iter().map(|f| f.campo).collect()
    };
    let llena = ficha();
    assert!(campos(&llena, Some(&llena), &completo).is_empty());
    assert_eq!(campos(&llena, None, &completo), ["cliente"]);
    assert_eq!(
        faltantes(cl(), &llena, None, &completo)[0].mensaje,
        "Falta elegir el cliente."
    );

    let mut c = completo.clone();
    c.fecha = None;
    assert_eq!(campos(&llena, Some(&llena), &c), ["fecha"]);
    let mut c = completo.clone();
    c.items.clear();
    assert_eq!(campos(&llena, Some(&llena), &c), ["items"]);

    type Campo = fn(&mut Ficha) -> &mut String;
    let datos: [(Campo, &str, &str); 3] = [
        (
            |f| &mut f.actividad,
            "empresa.actividad",
            "cliente.actividad",
        ),
        (
            |f| &mut f.direccion,
            "empresa.direccion",
            "cliente.direccion",
        ),
        (
            |f| &mut f.localidad,
            "empresa.localidad",
            "cliente.localidad",
        ),
    ];
    let mut vacia = ficha();
    for (campo, de_empresa, de_cliente) in datos {
        let mut f = ficha();
        campo(&mut f).clear();
        campo(&mut vacia).clear();
        assert_eq!(campos(&f, Some(&llena), &completo), [de_empresa]);
        assert_eq!(campos(&llena, Some(&f), &completo), [de_cliente]);
    }

    let nada = contenido(vec![]);
    let empresa = [
        "empresa.actividad",
        "empresa.direccion",
        "empresa.localidad",
    ];
    let cliente = [
        "cliente.actividad",
        "cliente.direccion",
        "cliente.localidad",
    ];
    let sin_cliente = [&["cliente", "fecha", "items"][..], &empresa].concat();
    let con_cliente = [&["fecha", "items"][..], &empresa, &cliente].concat();
    assert_eq!(campos(&vacia, None, &nada), sin_cliente);
    assert_eq!(campos(&vacia, Some(&vacia), &nada), con_cliente);
}

#[test]
fn los_faltantes_usan_los_nombres_del_pais() {
    let mut vacia = ficha();
    vacia.actividad.clear();
    vacia.direccion.clear();
    vacia.localidad.clear();
    let mensajes = |perfil: &Perfil| -> Vec<String> {
        let lista = faltantes(perfil, &vacia, Some(&vacia), &contenido(vec![]));
        lista.into_iter().skip(2).map(|f| f.mensaje).collect()
    };
    assert_eq!(
        mensajes(cl()),
        [
            "Falta el giro de la empresa.",
            "Falta la dirección de la empresa.",
            "Falta la comuna de la empresa.",
            "Falta el giro del cliente.",
            "Falta la dirección del cliente.",
            "Falta la comuna del cliente.",
        ]
    );
    let otro = mensajes(&inventado());
    assert_eq!(otro[0], "Falta la rama de la empresa.");
    assert_eq!(otro[5], "Falta el distrito del cliente.");
}

#[test]
fn quita_lo_invisible_de_items_y_notas() {
    let mut c = contenido(vec![item("1", "1", None, "iva")]);
    c.notas = "\u{feff} una\u{202e}\nnota\u{200b} ".to_string();
    c.items[0].descripcion = format!("\u{200b} {}\u{ad} ", "ñ\u{200b}".repeat(200));
    let c = c.validar(cl()).unwrap();
    assert_eq!(c.notas, "una\nnota");
    assert_eq!(c.items[0].descripcion, "ñ".repeat(200));

    let mut invisible = item("1", "1", None, "iva");
    for texto in ["\u{200b}", "\u{200d}", " \u{200d}\u{feff} \u{200d} "] {
        invisible.descripcion = texto.to_string();
        let esperado = "Ítem 1: falta la descripción.".to_string();
        let obtenido = error(vec![invisible.clone()]);
        assert_eq!(obtenido, ("descripcion_invalida", esperado), "{texto:?}");
        let mut c = contenido(vec![]);
        c.notas = texto.to_string();
        assert_eq!(c.validar(cl()).unwrap().notas, "", "{texto:?}");
    }
}
