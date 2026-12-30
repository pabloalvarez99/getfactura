#![allow(clippy::unwrap_used)]

mod comun;

use comun::{cl, ficha, inventado};
use getfactura_domain::{Ficha, Perfil};

type Campo = fn(&mut Ficha) -> &mut String;

fn con(campo: Campo, valor: &str) -> Result<Ficha, &'static str> {
    let mut f = ficha();
    *campo(&mut f) = valor.to_string();
    f.validar(cl()).map_err(|e| e.codigo)
}

#[test]
fn limpia_y_normaliza() {
    let sucia = Ficha {
        identificador: " 11.111.111-1 ".to_string(),
        nombre: "  Panadería Ejemplo SpA\n".to_string(),
        actividad: " Panadería ".to_string(),
        direccion: " Calle Inventada 123 ".to_string(),
        localidad: " Ñuñoa ".to_string(),
        correo: "  ".to_string(),
        telefono: " ".to_string(),
    };
    assert_eq!(sucia.validar(cl()), Ok(ficha()));
}

#[test]
fn el_identificador_lo_decide_el_perfil() {
    let mut f = ficha();
    f.identificador = "ABC".to_string();
    assert_eq!(
        f.clone().validar(&inventado()).unwrap().identificador,
        "abc"
    );
    assert_eq!(
        f.validar(cl()).unwrap_err().codigo,
        "identificador_invalido"
    );
}

#[test]
fn largos_limite() {
    // Se cuentan caracteres, no bytes.
    let casos: [(Campo, &str); 4] = [
        (|f| &mut f.nombre, "nombre_invalido"),
        (|f| &mut f.actividad, "actividad_invalida"),
        (|f| &mut f.direccion, "direccion_invalida"),
        (|f| &mut f.localidad, "localidad_invalida"),
    ];
    for (campo, codigo) in casos {
        assert!(con(campo, "ñ").is_ok(), "{codigo}");
        assert!(con(campo, &"ñ".repeat(100)).is_ok(), "{codigo}");
        assert_eq!(con(campo, &"ñ".repeat(101)), Err(codigo));
        assert_eq!(con(campo, "a\nb"), Err(codigo));
        assert_eq!(con(campo, "a\u{0}b"), Err(codigo));
        let vacio = con(campo, "  ");
        if codigo == "nombre_invalido" {
            assert_eq!(vacio, Err(codigo));
        } else {
            assert!(vacio.is_ok(), "{codigo}");
        }
    }
}

#[test]
fn correo() {
    let campo: Campo = |f| &mut f.correo;
    let largo = |n: usize| format!("{}@b.invalid", "a".repeat(n - 10));
    for valor in [
        "",
        "a@b.c",
        "compras@ejemplo.invalid",
        "a.b+c@d.e.f",
        &largo(100),
    ] {
        assert!(con(campo, valor).is_ok(), "{valor:?}");
    }
    for valor in [
        "a",
        "a@b",
        "@b.c",
        "a@.c",
        "a@b.",
        "a@b..c",
        "a@@b.c",
        "a@b@c.d",
        "a b@c.d",
        "a@b c.d",
        "a@b.c\u{7}d",
        &largo(101),
    ] {
        assert_eq!(con(campo, valor), Err("correo_invalido"), "{valor:?}");
    }
}

#[test]
fn telefono() {
    let campo: Campo = |f| &mut f.telefono;
    for valor in ["", "+56 (2) 2345-6789", &"1".repeat(30)] {
        assert!(con(campo, valor).is_ok(), "{valor:?}");
    }
    for valor in ["12a", "1.2", "1\t2", "١٢", &"1".repeat(31)] {
        assert_eq!(con(campo, valor), Err("telefono_invalido"), "{valor:?}");
    }
}

#[test]
fn informa_el_primer_error() {
    let mala = Ficha {
        identificador: "1-1".to_string(),
        nombre: String::new(),
        actividad: "\u{1}a".to_string(),
        direccion: "a\u{1}a".to_string(),
        localidad: "a\u{1}a".to_string(),
        correo: "x".to_string(),
        telefono: "x".to_string(),
    };
    let arreglos: [(Campo, &str); 7] = [
        (|f| &mut f.identificador, "identificador_invalido"),
        (|f| &mut f.nombre, "nombre_invalido"),
        (|f| &mut f.actividad, "actividad_invalida"),
        (|f| &mut f.direccion, "direccion_invalida"),
        (|f| &mut f.localidad, "localidad_invalida"),
        (|f| &mut f.correo, "correo_invalido"),
        (|f| &mut f.telefono, "telefono_invalido"),
    ];
    let mut f = mala;
    let mut buena = ficha();
    for (campo, codigo) in arreglos {
        assert_eq!(f.clone().validar(cl()).unwrap_err().codigo, codigo);
        *campo(&mut f) = campo(&mut buena).clone();
    }
    assert!(f.validar(cl()).is_ok());
}

#[test]
fn los_mensajes_usan_los_nombres_del_pais() {
    let mensaje = |campo: Campo, valor: &str, perfil: &Perfil| {
        let mut f = ficha();
        *campo(&mut f) = valor.to_string();
        f.validar(perfil).unwrap_err().mensaje
    };
    let largo = "a".repeat(101);
    let casos: [(Campo, &str, &str, &str); 4] = [
        (
            |f| &mut f.nombre,
            "",
            "Falta la razón social.",
            "Falta el título.",
        ),
        (
            |f| &mut f.nombre,
            &largo,
            "La razón social puede tener hasta 100 caracteres.",
            "El título puede tener hasta 100 caracteres.",
        ),
        (
            |f| &mut f.actividad,
            &largo,
            "El giro puede tener hasta 100 caracteres.",
            "La rama puede tener hasta 100 caracteres.",
        ),
        (
            |f| &mut f.localidad,
            "a\u{1}b",
            "La comuna tiene caracteres que no se permiten.",
            "El distrito tiene caracteres que no se permiten.",
        ),
    ];
    for (campo, valor, en_chile, en_otro) in casos {
        assert_eq!(mensaje(campo, valor, cl()), en_chile);
        assert_eq!(mensaje(campo, valor, &inventado()), en_otro);
    }
}

#[test]
fn quita_lo_invisible_antes_de_validar() {
    let nombre: Campo = |f| &mut f.nombre;
    let guardado = |campo: Campo, valor: &str| {
        let mut f = ficha();
        *campo(&mut f) = valor.to_string();
        f.validar(cl()).map(|mut f| campo(&mut f).clone())
    };
    for texto in ["\u{200b}", "\u{200d}", "\u{feff} \u{200d}"] {
        let error = guardado(nombre, texto).unwrap_err();
        assert_eq!(error.mensaje, "Falta la razón social.", "{texto:?}");
    }
    // Emoji compuesto, árabe y hebreo quedan intactos.
    for texto in [
        "Taller 👩\u{200d}🔧",
        "👨\u{200d}👩\u{200d}👧",
        "مخبز المثال",
        "מאפייה לדוגמה",
    ] {
        assert_eq!(guardado(nombre, texto).as_deref(), Ok(texto));
    }
    assert_eq!(
        guardado(nombre, "\u{202e}Pa\u{ad}na \u{2066}").as_deref(),
        Ok("Pana")
    );
    // El largo se cuenta después de quitar.
    let largo = "ñ\u{200b}".repeat(100);
    assert_eq!(guardado(nombre, &largo), Ok("ñ".repeat(100)));

    let rut: Campo = |f| &mut f.identificador;
    for texto in ["\u{200e}11.111.111-1\u{200e}", "\u{feff} 11111111-1"] {
        assert_eq!(
            guardado(rut, texto).as_deref(),
            Ok("11111111-1"),
            "{texto:?}"
        );
    }
    assert_eq!(
        guardado(rut, "\u{200d}").unwrap_err().mensaje,
        "Falta el RUT."
    );
    let correo: Campo = |f| &mut f.correo;
    assert_eq!(
        guardado(correo, "a@b.invalid\u{200b}").as_deref(),
        Ok("a@b.invalid")
    );
}
