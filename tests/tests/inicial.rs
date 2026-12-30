//! El borrador inicial de cada persona: nadie lo pierde por lo que hace otro.
use getfactura_domain::{Contenido, Ficha, Rol};
use getfactura_pruebas::tempdir;
use getfactura_storage::{Almacen, Borrador, ErrorAlmacen, Inicial, Repeticion};
use tempfile::TempDir;

const AHORA: i64 = 1_798_038_000;

fn base() -> (TempDir, Almacen) {
    let carpeta = tempdir().expect("carpeta");
    let base = Almacen::abrir(&carpeta.path().join("getfactura.db")).expect("base");
    (carpeta, base)
}

fn guardar(
    base: &Almacen,
    quien: &str,
    texto: &str,
    version: Option<i64>,
) -> Result<Inicial, ErrorAlmacen> {
    base.guardar_inicial(quien, "CL", texto, version, AHORA)
}

/// El texto guardado queda en las notas. Devuelve el id de la empresa y su borrador.
fn empezar(base: &Almacen, quien: &str) -> (String, Option<Borrador>) {
    let ficha = Ficha {
        identificador: "11111111-1".into(),
        nombre: "Inventada".into(),
        actividad: String::new(),
        direccion: String::new(),
        localidad: String::new(),
        correo: String::new(),
        telefono: String::new(),
    };
    let repeticion = Repeticion {
        usuario_id: quien.into(),
        ruta: "/empezar".into(),
        clave: "k".into(),
        cuerpo_hash: [0; 32],
    };
    let leer = |inicial: &Inicial| {
        Ok(Contenido {
            cliente_id: None,
            fecha: None,
            notas: inicial.contenido.clone(),
            descuento_global: None,
            items: vec![],
        })
    };
    let creado = base.empezar("CL", &ficha, &repeticion, AHORA, leer);
    let (empresa, borrador) = creado.expect("empezar").valor;
    (empresa.id, borrador)
}

#[test]
fn empezar_no_toca_el_inicial_de_otra_persona() {
    let (_carpeta, base) = base();
    let ana = base
        .crear_primer_usuario("ana", "h", AHORA)
        .expect("ana")
        .id;
    let (empresa, _) = empezar(&base, &ana);
    let beto = base.agregar_miembro(&empresa, "beto", Some("h"), Rol::Lector, AHORA);
    let beto = beto.expect("beto").id;
    let de_ana = guardar(&base, &ana, "de ana", None).expect("ana");
    guardar(&base, &beto, "de beto", None).expect("beto");
    let (_, borrador) = empezar(&base, &beto);
    assert_eq!(borrador.expect("borrador").contenido.notas, "de beto");
    assert_eq!(base.inicial(&beto), Ok(None));
    assert_eq!(base.inicial(&ana), Ok(Some(de_ana)));
}

/// Una ventana quedó con un inicial que ya pasó a su empresa. Después nació otro.
#[test]
fn una_ventana_vieja_no_pisa_un_inicial_nuevo() {
    let (_carpeta, base) = base();
    let yo = base.cuenta_local(AHORA).expect("cuenta").id;
    let vieja = guardar(&base, &yo, "primero", None).expect("primero");
    empezar(&base, &yo);
    let nuevo = guardar(&base, &yo, "segundo", None).expect("segundo");
    let pisar = guardar(&base, &yo, "primero, editado", Some(vieja.version));
    assert_eq!(pisar, Err(ErrorAlmacen::VersionDesactualizada));
    assert_eq!(base.inicial(&yo), Ok(Some(nuevo)));
}
