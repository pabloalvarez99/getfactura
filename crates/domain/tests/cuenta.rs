#![allow(clippy::unwrap_used)]

use getfactura_domain::{validar_clave, validar_usuario};

#[test]
fn usuario() {
    for valor in ["ana", "Ana.P-2_x", "...", &"a".repeat(40)] {
        assert_eq!(validar_usuario(valor), Ok(()), "{valor:?}");
    }
    for valor in [
        "",
        "an",
        &"a".repeat(41),
        "ana p",
        " ana",
        "ana ",
        "peña",
        "josé",
        "a@b",
        "ana\n",
    ] {
        assert_eq!(
            validar_usuario(valor).unwrap_err().codigo,
            "usuario_invalido",
            "{valor:?}"
        );
    }
}

#[test]
fn clave() {
    // Caracteres, no bytes. Los espacios cuentan.
    for valor in ["ñ".repeat(10), "ñ".repeat(128), " ".repeat(10)] {
        assert_eq!(validar_clave(&valor), Ok(()), "{valor:?}");
    }
    for valor in [String::new(), "ñ".repeat(9), "zorro azul".repeat(13)] {
        let error = validar_clave(&valor).unwrap_err();
        assert_eq!(error.codigo, "clave_invalida");
        assert!(valor.is_empty() || !error.mensaje.contains(&valor));
    }
}
