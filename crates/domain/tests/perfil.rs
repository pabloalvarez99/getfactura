#![allow(clippy::unwrap_used)]

mod comun;

use comun::{cl, d};
use getfactura_domain::perfil;

#[test]
fn perfil_de_chile() {
    let p = cl();
    assert_eq!(
        (p.pais, p.moneda.codigo, p.moneda.decimales),
        ("CL", "CLP", 0)
    );
    let reglas: Vec<_> = p
        .impuestos
        .iter()
        .map(|r| (r.codigo, r.nombre, r.tasa))
        .collect();
    assert_eq!(
        reglas,
        [
            ("iva", "IVA 19 %", Some(d("19"))),
            ("exento", "Exento", None)
        ]
    );
}

#[test]
fn otro_pais_no_se_soporta() {
    for pais in ["", "cl", "CL ", "AR"] {
        assert_eq!(
            perfil(pais).unwrap_err().codigo,
            "pais_no_soportado",
            "{pais:?}"
        );
    }
}

#[test]
fn rut_valido_queda_en_la_forma_guardada() {
    // Dígitos calculados a mano con módulo 11: 9 a 1, K, y los casos 0 y 2.
    for (texto, guardado) in [
        ("14-0", "14-0"),
        ("5-1", "5-1"),
        ("13-2", "13-2"),
        ("4-3", "4-3"),
        ("9-4", "9-4"),
        ("3-5", "3-5"),
        ("8-6", "8-6"),
        ("2-7", "2-7"),
        ("7-8", "7-8"),
        ("1-9", "1-9"),
        ("6-K", "6-K"),
        ("6-k", "6-K"),
        ("11111111-1", "11111111-1"),
        ("11.111.111-1", "11111111-1"),
        ("1.111.111-4", "1111111-4"),
    ] {
        assert_eq!(
            (cl().validar_identificador)(texto).as_deref(),
            Ok(guardado),
            "{texto:?}"
        );
    }
}

#[test]
fn rut_malo_se_rechaza() {
    for texto in [
        "",
        "-",
        "-1",
        "11111111",
        "111111111",
        "11111111-",
        "11111111-2",
        "11111111-K",
        "6-0",
        "11111111-11",
        "11111111-1-",
        "123456789-2",
        "111.111.111-1",
        "0-0",
        "01-9",
        "011.111.111-1",
        "1111.1111-1",
        "11.11.1111-1",
        "11111.111-1",
        ".11111111-1",
        "11111111.-1",
        "11..111111-1",
        "11.111111-1",
        "11,111,111-1",
        "11111111–1",
        "1111111١-1",
        "11111111-١",
        "1111111a-1",
        "+1-9",
        "1 -9",
        "11111111 1",
    ] {
        let error = (cl().validar_identificador)(texto).unwrap_err();
        assert_eq!(error.codigo, "identificador_invalido", "{texto:?}");
    }
}
