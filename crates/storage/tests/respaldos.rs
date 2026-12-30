//! Respaldos hechos de verdad con cada versión de la base: siempre se tienen que poder restaurar.
//!
//! `respaldos/v<N>.respaldo` (y `v<N>-prueba`, de una base de prueba) lo hizo `Almacen::respaldar` con la versión N. Todo es inventado.
//! No se rehace: al publicar una versión nueva se agrega su archivo.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use getfactura_domain::envio::Estado as Envio;
use getfactura_domain::planilla::leer_planilla;
use getfactura_domain::{Descuento, Estado, Rol, leer_decimal, perfil};
use getfactura_fiscal::Tipo;
use getfactura_storage::{Almacen, ArchivoDeLlave, Carga, Conocido};
use rusqlite::Connection;
use time::OffsetDateTime;

const AHORA: i64 = 1_798_038_000;

#[test]
fn el_respaldo_de_la_version_1_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v1.respaldo");
    let bytes = fs::read(&respaldo).unwrap();
    // Versión 1 en la cabecera: que nadie lo reemplace por uno más nuevo.
    assert_eq!(bytes[60..64], [0, 0, 0, 1]);

    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    // Son de antes de la huella: se aceptan, y se sabe que no la traen.
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert!(!hecho.con_huella && hecho.anterior.is_none());
    assert_eq!(fs::read(&respaldo).unwrap(), bytes);

    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.revisar().unwrap();
    let (ana, hash) = almacen.usuario_y_clave("ana").unwrap().unwrap();
    assert_eq!(hash, "hash inventado");
    let empresas = almacen.empresas_de(&ana.id).unwrap();
    assert_eq!(empresas.len(), 1);
    let (empresa, rol) = &empresas[0];
    assert_eq!(
        (&*empresa.ficha.nombre, *rol),
        ("Panadería Inventada SpA", Rol::Dueno)
    );
    let miembros = almacen.miembros(&empresa.id).unwrap();
    assert_eq!(
        (&*miembros[1].0.nombre, miembros[1].1),
        ("beto", Rol::Lector)
    );

    let clientes = almacen.clientes(&empresa.id, "nandu", 1).unwrap().datos;
    assert_eq!(clientes.len(), 1);
    assert_eq!(clientes[0].ficha.nombre, "Almacén Ñandú");

    let estado = Some(Estado::Completo);
    let borradores = almacen
        .borradores(&empresa.id, estado, "", 1)
        .unwrap()
        .datos;
    assert_eq!(borradores.len(), 1);
    let borrador = &borradores[0];
    assert_eq!(borrador.cliente.as_ref(), Some(&clientes[0]));
    assert_eq!(borrador.contenido.fecha.unwrap().to_string(), "2026-12-23");
    assert_eq!(borrador.contenido.descuento_global, leer_decimal("5"));
    let item = &borrador.contenido.items[0];
    assert_eq!(item.descripcion, "Harina 25 kg");
    assert_eq!(item.precio_unitario, leer_decimal("15990.5").unwrap());
    assert_eq!(
        item.descuento,
        Some(Descuento::Porcentaje(leer_decimal("10").unwrap()))
    );
}

/// Una app lo mira y lo recupera como si ya fuera de esta versión.
#[test]
fn una_app_recupera_uno_de_la_version_1() {
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v1.respaldo");
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    // Trae cuentas con clave: no es de una app.
    for error in [
        Almacen::resumir_respaldo(&original, &ruta, |_| Ok(())).unwrap_err(),
        Almacen::recuperar(&original, &ruta, AHORA, |_| Ok(())).unwrap_err(),
    ] {
        assert!(error.to_string().contains("cuentas con clave"), "{error}");
    }
    assert!(!ruta.exists());

    let respaldo = dir.path().join("local.respaldo");
    fs::copy(&original, &respaldo).unwrap();
    let con = Connection::open(&respaldo).unwrap();
    con.execute("UPDATE usuarios SET clave_hash = 'sin clave'", [])
        .unwrap();
    drop(con);
    let bytes = fs::read(&respaldo).unwrap();
    assert_eq!(bytes[60..64], [0, 0, 0, 1]);
    let (resumen, con_huella) = Almacen::resumir_respaldo(&respaldo, &ruta, |_| Ok(())).unwrap();
    assert_eq!(resumen.empresas.len(), 1);
    let empresa = &resumen.empresas[0];
    assert_eq!(empresa.nombre, "Panadería Inventada SpA");
    assert!(empresa.clientes > 0 && empresa.borradores > 0);
    assert!(!resumen.primer_borrador && !con_huella);
    assert!(resumen.ultimo_cambio.is_some() && !ruta.exists());
    assert_eq!(fs::read(&respaldo).unwrap(), bytes);

    Almacen::recuperar(&respaldo, &ruta, AHORA, |_| Ok(())).unwrap();
    assert_eq!(fs::read(&ruta).unwrap()[60..64], [0, 0, 0, 5]);
    assert_eq!(fs::read(&respaldo).unwrap(), bytes);
    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.revisar().unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap();
    let empresas = almacen.empresas_de(&local.id).unwrap();
    assert_eq!(empresas[0].0.ficha.nombre, "Panadería Inventada SpA");
}

/// Actualizar el programa: la base de la versión 1 se abre, con su copia al lado.
#[test]
fn una_base_de_la_version_1_pasa_a_la_5_sin_perder_nada() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v1.respaldo");
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    fs::copy(respaldo, &ruta).unwrap();
    let filas = |ruta: &Path| -> Vec<(String, Vec<String>)> {
        let con = Connection::open(ruta).unwrap();
        [
            "usuarios",
            "sesiones",
            "empresas",
            "miembros",
            "clientes",
            "borradores",
            "borrador_items",
            "repeticiones",
        ]
        .map(|tabla| {
            let mut consulta = con.prepare(&format!("SELECT * FROM {tabla}")).unwrap();
            let columnas = consulta.column_count();
            let filas = consulta
                .query_map([], |f| {
                    let valores = (0..columnas).map(|i| f.get_ref(i).map(|v| format!("{v:?}")));
                    Ok(valores.collect::<Result<Vec<_>, _>>()?.join("|"))
                })
                .unwrap();
            (tabla.to_string(), filas.map(Result::unwrap).collect())
        })
        .to_vec()
    };
    let antes = filas(&ruta);
    assert!(antes.iter().filter(|(_, filas)| !filas.is_empty()).count() >= 6);

    let almacen = Almacen::abrir(&ruta).unwrap();
    let ana = almacen.usuario_y_clave("ana").unwrap().unwrap().0;
    almacen
        .guardar_inicial(&ana.id, "CL", "{}", None, AHORA)
        .unwrap();
    drop(almacen);
    assert_eq!(filas(&ruta), antes);
    let copia = dir.path().join("getfactura.db.antes-de-v5");
    assert_eq!(fs::read(&copia).unwrap()[60..64], [0, 0, 0, 1]);
    assert_eq!(filas(&copia), antes);
}

#[test]
fn el_respaldo_de_la_version_2_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v2.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 2]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    // Son de antes de la huella: se aceptan, y se sabe que no la traen.
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert!(!hecho.con_huella && hecho.anterior.is_none());
    let almacen = Almacen::abrir(&ruta).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap();
    let inicial = almacen.inicial(&local.id).unwrap().unwrap();
    assert_eq!((inicial.pais.as_str(), inicial.version), ("CL", 3));
    assert!(inicial.contenido.contains("Pan de campo inventado"));
    let empresas = almacen.empresas_de(&local.id).unwrap();
    assert_eq!(empresas[0].0.ficha.nombre, "Panadería Inventada SpA");
}

#[test]
fn el_respaldo_de_la_version_3_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v3.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 3]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert!(hecho.con_huella);
    let almacen = Almacen::abrir(&ruta).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap();
    let inicial = almacen.inicial(&local.id).unwrap().unwrap();
    assert!(inicial.contenido.contains("Pan de campo inventado"));
    let empresas = almacen.empresas_de(&local.id).unwrap();
    let empresa = &empresas[0].0.id;
    assert_eq!(almacen.actividades(empresa).unwrap(), [107_100, 11_101]);
    assert_eq!(almacen.pausa().unwrap(), None);
}

/// En otro equipo, sin su llave: se ve todo, y para emitir hay que reanudar con llaves nuevas.
#[test]
fn el_respaldo_de_prueba_de_la_version_3_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v3-prueba.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 3]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    Almacen::restaurar_prueba(&respaldo, &ruta, AHORA).unwrap();
    let llavero = || Box::new(ArchivoDeLlave::junto_a(&ruta).unwrap());
    let almacen = Almacen::abrir_prueba(&ruta, llavero()).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap();
    let empresa = almacen.empresas_de(&local.id).unwrap()[0].0.id.clone();
    let documentos = almacen.documentos(&empresa, None, "", 1).unwrap().datos;
    assert_eq!(documentos.len(), 4);
    let xml = almacen.documento_xml(&empresa, &documentos[0].id).unwrap();
    assert!(xml.ends_with(b"</DTE>\n"));

    let pausa = almacen.pausa().unwrap().unwrap();
    assert!(pausa.mensaje.contains("no abre lo que había"), "{pausa:?}");
    assert_eq!(pausa.conocidos.len(), 2);
    let suyo = |c: &Conocido| c.empresa_id.as_ref() == Some(&empresa) && c.ultimo.folio == 2;
    assert!(pausa.conocidos.iter().all(suyo));
    let usados: Vec<_> = pausa.conocidos.into_iter().map(|c| c.ultimo).collect();
    let ahora = OffsetDateTime::from_unix_timestamp(AHORA).unwrap();
    almacen.reanudar(&usados, ahora).unwrap();
    let rango = almacen.pedir_folios(&empresa, Tipo::Boleta, 10, ahora);
    assert_eq!(rango.unwrap().desde, 1001);
    assert_eq!(
        almacen.documento_xml(&empresa, &documentos[0].id).unwrap(),
        xml
    );
    drop(almacen);
    let almacen = Almacen::abrir_prueba(&ruta, llavero()).unwrap();
    assert_eq!(almacen.pausa().unwrap(), None);
}

#[test]
fn el_respaldo_de_la_version_4_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v4.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 4]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert!(hecho.con_huella);
    let almacen = Almacen::abrir(&ruta).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap();
    let inicial = almacen.inicial(&local.id).unwrap().unwrap();
    assert!(inicial.contenido.contains("Pan de campo inventado"));
}

/// Se hizo con un envío en curso y uno por enviar. Al recuperarlo nada de eso sale solo.
#[test]
fn el_respaldo_de_prueba_de_la_version_4_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v4-prueba.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 4]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    Almacen::restaurar_prueba(&respaldo, &ruta, AHORA).unwrap();
    let llavero = Box::new(ArchivoDeLlave::junto_a(&ruta).unwrap());
    let almacen = Almacen::abrir_prueba(&ruta, llavero).unwrap();
    assert!(almacen.pausa().unwrap().is_some());
    let estados = |empresa| -> Vec<Envio> {
        let documentos = almacen.documentos(empresa, None, "", 1).unwrap().datos;
        let mut documentos: Vec<_> = documentos.iter().filter(|d| !d.tipo.es_boleta()).collect();
        documentos.sort_by_key(|d| d.folio);
        documentos
            .iter()
            .map(|d| almacen.envio(empresa, &d.id).unwrap().0.estado)
            .collect()
    };
    let sin_saber = Envio::SinSaber;
    let espera = [
        Envio::Aceptado,
        Envio::Recibido,
        sin_saber,
        sin_saber,
        sin_saber,
    ];
    assert_eq!(estados("e"), espera);
    assert_eq!(estados("f"), [sin_saber]);
}

/// Se hizo con una planilla descartada y otra no.
#[test]
fn el_respaldo_de_la_version_5_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v5.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 5]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert!(hecho.con_huella);
    let almacen = Almacen::abrir(&ruta).unwrap();
    let vista = almacen.revisar_planilla("e", carga()).unwrap();
    assert_eq!((vista.se_crean, vista.cargas.len()), (0, 1));
    let planilla = &vista.cargas[0].planilla_id;
    let hecho = almacen.descartar_planilla("e", planilla, AHORA).unwrap();
    assert_eq!((hecho.descartados, hecho.dejados), (1, 0));
}

#[test]
fn el_respaldo_de_prueba_de_la_version_5_se_restaura() {
    let respaldo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v5-prueba.respaldo");
    assert_eq!(fs::read(&respaldo).unwrap()[60..64], [0, 0, 0, 5]);
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    Almacen::restaurar_prueba(&respaldo, &ruta, AHORA).unwrap();
    let llavero = Box::new(ArchivoDeLlave::junto_a(&ruta).unwrap());
    let almacen = Almacen::abrir_prueba(&ruta, llavero).unwrap();
    assert!(almacen.pausa().unwrap().is_some());
    let vista = almacen.revisar_planilla("e", carga()).unwrap();
    assert_eq!((vista.se_crean, vista.cargas.len()), (0, 1));
}

/// La que traen los dos respaldos de la versión 5.
fn carga() -> Carga {
    let texto = "documento;rut;descripcion;precio\nB-1;76123456-0;Pan de campo inventado;700\n";
    Carga {
        lectura: leer_planilla(perfil("CL").unwrap(), texto.as_bytes()),
        repetir: false,
        hoy: time::macros::date!(2026 - 12 - 25),
    }
}
