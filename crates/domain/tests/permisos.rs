use getfactura_domain::Accion::{Administrar, Editar, Ver};
use getfactura_domain::Estado::{Borrador, Completo, Descartado};
use getfactura_domain::Rol::{Dueno, Editor, Lector};
use getfactura_domain::{Estado, Rol};

#[test]
fn solo_cuatro_cambios_de_estado() {
    let permitidos = [
        (Borrador, Completo),
        (Completo, Borrador),
        (Borrador, Descartado),
        (Completo, Descartado),
    ];
    for de in [Borrador, Completo, Descartado] {
        for a in [Borrador, Completo, Descartado] {
            match de.pasar_a(a) {
                Ok(nuevo) => assert!(nuevo == a && permitidos.contains(&(de, a)), "{de:?} {a:?}"),
                Err(e) => {
                    assert!(!permitidos.contains(&(de, a)), "{de:?} {a:?}");
                    assert_eq!(e.codigo, "transicion_no_permitida");
                }
            }
        }
    }
}

#[test]
fn nueve_combinaciones_de_rol_y_accion() {
    for (rol, esperado) in [
        (Dueno, [true, true, true]),
        (Editor, [true, true, false]),
        (Lector, [true, false, false]),
    ] {
        assert_eq!(
            [Ver, Editar, Administrar].map(|a| rol.puede(a)),
            esperado,
            "{rol:?}"
        );
    }
}

#[test]
fn textos_de_ida_y_vuelta() {
    for (estado, texto) in [
        (Borrador, "borrador"),
        (Completo, "completo"),
        (Descartado, "descartado"),
    ] {
        assert_eq!(estado.como_texto(), texto);
        assert_eq!(Estado::desde_texto(texto), Some(estado));
    }
    for (rol, texto) in [(Dueno, "dueno"), (Editor, "editor"), (Lector, "lector")] {
        assert_eq!(rol.como_texto(), texto);
        assert_eq!(Rol::desde_texto(texto), Some(rol));
    }
    for malo in ["", "Borrador", "dueño", "lector "] {
        assert_eq!(Estado::desde_texto(malo), None);
        assert_eq!(Rol::desde_texto(malo), None);
    }
}
