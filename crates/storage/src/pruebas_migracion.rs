#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use super::*;

/// SHA-256 de cada migración publicada, en orden. Solo se agregan líneas.
const HUELLAS: &[&str] = &[
    "db047925cff047b510e760568d55c8d8ee0b6b698292f080535f8f4439623ddd",
    "42de772bb98d518ddb88037e0a8c7277d559af8864557ee2a1e5beec76519973",
    "266ac947a39112a99f588f1549e31966ee89d3ad6f85a36094d457373e864510",
    "625bd432d576cf0d4db01e152e7fdaf531f3f99e27d73f01f43667ce2fbe0340",
    "ca9ea6e6dff1b7cbdb47629ad4065e32944eb62ed2ff5ff316cfc5030ca63945",
];

const V1: &str = "CREATE TABLE a (id INTEGER PRIMARY KEY, x TEXT NOT NULL) STRICT;";
const V2: &str = "ALTER TABLE a ADD COLUMN y TEXT; UPDATE a SET y = x || '!';";
const V3: &str = "CREATE TABLE b (a_id INTEGER NOT NULL REFERENCES a (id)) STRICT;";
const TODAS: &[&str] = &[V1, V2, V3];

fn archivos(carpeta: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(carpeta)
        .unwrap()
        .map(|e| e.unwrap())
        .map(|e| {
            let nombre = e.file_name().into_string().unwrap();
            (nombre, fs::read(e.path()).unwrap())
        })
        .collect()
}

fn base_en(ruta: &Path, migraciones: &[&str]) {
    let almacen = abrir_con(ruta, migraciones, Clase::Normal, false).unwrap();
    almacen
        .con()
        .execute("INSERT INTO a (x) VALUES ('hola')", [])
        .unwrap();
}

#[test]
fn una_migracion_publicada_no_cambia() {
    for (i, sql) in MIGRACIONES.iter().enumerate() {
        let n = i + 1;
        let huella: String = Sha256::digest(sql)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let publicada = HUELLAS
            .get(i)
            .unwrap_or_else(|| panic!("falta anotar en HUELLAS la migración {n}: {huella}"));
        assert_eq!(
            huella, *publicada,
            "cambió la migración {n}, que ya está publicada: con eso, los respaldos y las bases \
             de esa versión se rechazan. Deja {n}.sql como estaba y crea una migración nueva"
        );
    }
    assert_eq!(MIGRACIONES.len(), HUELLAS.len(), "falta una migración");
}

#[test]
fn migra_desde_cada_version_y_deja_la_copia_previa() {
    for desde in 1..TODAS.len() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("getfactura.db");
        base_en(&ruta, &TODAS[..desde]);

        let almacen = abrir_con(&ruta, TODAS, Clase::Normal, false).unwrap();
        let con = almacen.con();
        assert_eq!(version(&con).unwrap(), 3);
        let x: String = con.query_row("SELECT x FROM a", [], |f| f.get(0)).unwrap();
        assert_eq!(x, "hola");
        con.execute("INSERT INTO b VALUES (1)", []).unwrap();
        con.execute("INSERT INTO b VALUES (77)", [])
            .expect_err("las claves foráneas quedan activas");

        let copia = dir.path().join("getfactura.db.antes-de-v3");
        assert!(!con_sufijo(&copia, WAL).exists());
        let copia = Connection::open(copia).unwrap();
        assert_eq!(version(&copia).unwrap() as usize, desde);
        let x: String = copia
            .query_row("SELECT x FROM a", [], |f| f.get(0))
            .unwrap();
        assert_eq!(x, "hola");
    }
}

#[test]
fn la_copia_previa_es_privada_y_no_pisa_otra() {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    base_en(&ruta, &TODAS[..1]);
    fs::write(dir.path().join("getfactura.db.antes-de-v2"), "otra").unwrap();
    drop(abrir_con(&ruta, &TODAS[..2], Clase::Normal, false).unwrap());

    let primera = fs::read(dir.path().join("getfactura.db.antes-de-v2")).unwrap();
    assert_eq!(primera, b"otra");
    let segunda = dir.path().join("getfactura.db.antes-de-v2-2");
    assert!(segunda.exists());

    // Un archivo de SQLite que quedó solo también ocupa el nombre.
    for sufijo in [WAL, SHM, DIARIO] {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("getfactura.db");
        base_en(&ruta, &TODAS[..1]);
        let suelto = format!("getfactura.db.antes-de-v2{sufijo}");
        fs::write(dir.path().join(suelto), "suelto").unwrap();
        drop(abrir_con(&ruta, &TODAS[..2], Clase::Normal, false).unwrap());
        assert!(!dir.path().join("getfactura.db.antes-de-v2").exists());
        assert!(dir.path().join("getfactura.db.antes-de-v2-2").exists());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = fs::metadata(segunda).unwrap().permissions().mode();
        assert_eq!(modo & 0o777, 0o600);
    }
}

#[test]
fn una_migracion_que_falla_no_deja_rastro() {
    let malas = [
        // Falla después de haber cambiado cosas.
        "CREATE TABLE nueva (x TEXT) STRICT; DELETE FROM a; INSERT INTO no_existe VALUES (1);",
        // Termina, pero deja una referencia rota.
        "CREATE TABLE r (a_id INTEGER REFERENCES a (id)) STRICT; INSERT INTO r VALUES (99);",
    ];
    for mala in malas {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("getfactura.db");
        base_en(&ruta, &[V1]);
        let antes = archivos(dir.path());

        let error = abrir_con(&ruta, &[V1, mala], Clase::Normal, false).unwrap_err();
        assert!(matches!(error, ErrorAlmacen::Interno(_)), "{error:?}");
        assert_eq!(archivos(dir.path()), antes);

        // La versión anterior del programa la sigue usando.
        let almacen = abrir_con(&ruta, &[V1], Clase::Normal, false).unwrap();
        let n: i64 = almacen
            .con()
            .query_row("SELECT count(*) FROM a", [], |f| f.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
}

#[test]
fn un_corte_al_crear_no_estorba_la_vez_siguiente() {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    fs::write(dir.path().join("getfactura.db.nueva"), "a medias").unwrap();
    Almacen::abrir(&ruta).unwrap().revisar().unwrap();
    assert!(!dir.path().join("getfactura.db.nueva").exists());
}

/// La base ya cambió y solo falta que el disco lo confirme.
#[test]
fn si_restaurar_falla_al_final_dice_que_ya_cambio_y_donde_quedo_lo_anterior() {
    let ruta = Path::new("/no/existe/getfactura.db");
    let anterior = Path::new("/datos/anterior.db");
    for (anterior, pista) in [(Some(anterior), "'/datos/anterior.db'"), (None, "")] {
        let ErrorAlmacen::NoSePuede(texto) = confirmar_restauracion(ruta, anterior).unwrap_err()
        else {
            panic!("debía explicarlo");
        };
        assert!(texto.starts_with("El respaldo ya está puesto"), "{texto}");
        assert!(texto.contains(pista), "{texto}");
        assert_eq!(texto.contains("Los datos que había"), anterior.is_some());
    }
}

#[test]
fn los_ajustes_son_los_del_contrato() {
    let dir = tempfile::tempdir().unwrap();
    let almacen = Almacen::abrir(&dir.path().join("getfactura.db")).unwrap();
    let con = almacen.con();
    let texto = |p: &str| -> String { con.pragma_query_value(None, p, |f| f.get(0)).unwrap() };
    let numero = |p: &str| -> i64 { con.pragma_query_value(None, p, |f| f.get(0)).unwrap() };
    assert_eq!(texto("journal_mode"), "wal");
    assert_eq!(numero("foreign_keys"), 1);
    assert_eq!(numero("recursive_triggers"), 1);
    assert_eq!(numero("synchronous"), 2);
    assert_eq!(numero("fullfsync"), 1);
    assert_eq!(numero("checkpoint_fullfsync"), 1);
    assert_eq!(numero("busy_timeout"), 5000);
    assert_eq!(numero("application_id"), 0x4746_4143);
    let sueltas: i64 = con
        .query_row(
            "SELECT count(*) FROM pragma_table_list
             WHERE schema = 'main' AND name NOT LIKE 'sqlite_%' AND strict = 0",
            [],
            |f| f.get(0),
        )
        .unwrap();
    assert_eq!(sueltas, 0, "todas las tablas son STRICT");
}

/// Con enlaces duros y sin ellos, como en un pendrive FAT.
#[test]
fn poner_un_nombre_nuevo_no_pisa_lo_que_aparecio() {
    let no_admite = |_: &Path, _: &Path| Err(io::Error::from_raw_os_error(1));
    type Enlazar = fn(&Path, &Path) -> io::Result<()>;
    let caminos: [(&str, Enlazar); 2] = [
        ("con enlaces", |de, a| fs::hard_link(de, a)),
        ("sin enlaces", no_admite),
    ];
    for (nombre, enlazar) in caminos {
        let dir = tempfile::tempdir().unwrap();
        let [copia, destino] = ["r.db.a-medias", "r.db"].map(|n| dir.path().join(n));
        fs::write(&copia, "nuevo").unwrap();
        // Aparece justo antes de poner el nombre, cuando ya se había mirado.
        let aparece = |de: &Path, a: &Path| {
            fs::write(a, "ajeno").unwrap();
            enlazar(de, a)
        };
        let error = poner_nuevo_con(&copia, &destino, aparece);
        assert_eq!(error, Err(ErrorAlmacen::DestinoExiste), "{nombre}");
        assert_eq!(fs::read(&destino).unwrap(), b"ajeno", "{nombre}");
        assert_eq!(fs::read(&copia).unwrap(), b"nuevo", "{nombre}");

        fs::remove_file(&destino).unwrap();
        poner_nuevo_con(&copia, &destino, enlazar).unwrap();
        let quedo = archivos(dir.path());
        assert_eq!(
            quedo,
            [("r.db".into(), b"nuevo".to_vec())].into(),
            "{nombre}"
        );
    }
}
