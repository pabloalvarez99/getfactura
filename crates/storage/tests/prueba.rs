//! La base de prueba y la normal: se decide al crear, no cambia y no se cruzan.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use getfactura_storage::{Almacen, ArchivoDeLlave, ErrorAlmacen};
use rusqlite::Connection;
use tempfile::TempDir;

const AHORA: i64 = 1_798_038_000;

const EMPRESA: &str = "INSERT INTO empresas VALUES
    ('e', 'CL', '76111111-6', 'Inventada', '', '', '', '', '', 1, 0, 0)";
const AUTORIDAD: &str = "INSERT INTO autoridades_prueba VALUES ('a', x'00', x'01', 1, 0)";
const CERTIFICADO: &str = "INSERT INTO certificados VALUES ('c', 'e', x'00', x'01', 1, 0)";
const CAF: &str =
    "INSERT INTO cafs VALUES ('f', 'e', '76111111-6', 33, 1, 10, 1, '<CAF/>', x'01', 'a', 0)";
const DOCUMENTO: &str = "INSERT INTO documentos VALUES
    ('d', 'e', '76111111-6', 33, 1, 'f', '2026-12-24', 'firmado', NULL, NULL, NULL, '',
     100, 0, 19, 119, 'k', zeroblob(32), x'00', 0)";
const PERDIDOS: &str =
    "INSERT INTO folios_perdidos VALUES ('76111111-6', 33, 50, 60, 'respaldo', 0)";
const TOMAR: &str = "UPDATE cafs SET siguiente = siguiente + 1";

fn carpeta() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let ruta = dir.path().join("datos").join("getfactura.db");
    (dir, ruta)
}

fn foto(carpeta: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(carpeta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|r| r.is_file() && !r.to_string_lossy().ends_with(".candado"))
        .map(|r| (r.clone(), fs::read(&r).unwrap()))
        .collect()
}

/// Como la abre el programa.
fn conectar(ruta: &Path) -> Connection {
    let con = Connection::open(ruta).unwrap();
    con.execute_batch("PRAGMA foreign_keys = ON; PRAGMA recursive_triggers = ON")
        .unwrap();
    con
}

fn abrir_prueba(ruta: &Path) -> Result<Almacen, ErrorAlmacen> {
    Almacen::abrir_prueba(ruta, Box::new(ArchivoDeLlave::junto_a(ruta)?))
}

fn crear(ruta: &Path, prueba: bool) {
    let abierta = if prueba {
        abrir_prueba(ruta)
    } else {
        Almacen::abrir(ruta)
    };
    abierta.unwrap().revisar().unwrap();
}

/// Una de prueba con un documento guardado.
fn con_un_documento(ruta: &Path) -> Connection {
    crear(ruta, true);
    let con = conectar(ruta);
    for sql in [
        EMPRESA,
        AUTORIDAD,
        CERTIFICADO,
        CAF,
        TOMAR,
        DOCUMENTO,
        PERDIDOS,
    ] {
        con.execute(sql, [])
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    con
}

#[test]
fn se_decide_al_crear_y_no_cambia() {
    for prueba in [false, true] {
        let (_dir, ruta) = carpeta();
        crear(&ruta, prueba);
        let con = conectar(&ruta);
        let clase = || -> (i64, bool, Vec<u8>) {
            con.query_row("SELECT count(*), prueba, numero FROM base", [], |f| {
                Ok((f.get(0)?, f.get(1)?, f.get(2)?))
            })
            .unwrap()
        };
        let antes = clase();
        assert_eq!((antes.0, antes.1), (1, prueba));
        for sql in [
            "UPDATE base SET prueba = 1 - prueba",
            "UPDATE base SET numero = zeroblob(16)",
            "UPDATE OR REPLACE base SET prueba = 1 - prueba",
            "DELETE FROM base",
            "INSERT INTO base VALUES (1, 1, zeroblob(16), zeroblob(16), 0, 0)",
            "INSERT OR REPLACE INTO base VALUES (1, 1, zeroblob(16), zeroblob(16), 0, 0)",
            "INSERT OR REPLACE INTO base VALUES (1, 0, zeroblob(16), zeroblob(16), 0, 0)",
        ] {
            con.execute(sql, []).expect_err(sql);
            assert_eq!(clase(), antes, "{sql}");
        }
        // Lo que sí cambia con cada emisión.
        con.execute("UPDATE base SET marca = zeroblob(16), pausa = 1", [])
            .unwrap();
    }
}

#[test]
fn dos_bases_no_llevan_el_mismo_numero() {
    let numero = || -> (Vec<u8>, Vec<u8>) {
        let (_dir, ruta) = carpeta();
        crear(&ruta, true);
        conectar(&ruta)
            .query_row("SELECT numero, marca FROM base", [], |f| {
                Ok((f.get(0)?, f.get(1)?))
            })
            .unwrap()
    };
    let (uno, otro) = (numero(), numero());
    assert_ne!(uno.0, otro.0);
    assert_ne!(uno.1, otro.1);
}

/// Aunque alguien escriba en ella por fuera del programa.
#[test]
fn una_normal_no_admite_certificado_folios_ni_documentos() {
    let (_dir, ruta) = carpeta();
    crear(&ruta, false);
    let con = conectar(&ruta);
    con.execute(EMPRESA, []).unwrap();
    // Sin claves foráneas ni el cuidado del folio, para que cada tabla responda por su clase.
    con.execute_batch("PRAGMA foreign_keys = OFF; DROP TRIGGER documentos_con_su_folio")
        .unwrap();
    for sql in [AUTORIDAD, CERTIFICADO, CAF, DOCUMENTO, PERDIDOS] {
        let error = con.execute(sql, []).expect_err(sql).to_string();
        assert!(
            error.contains("solo en una base de prueba"),
            "{sql}: {error}"
        );
    }
}

#[test]
fn la_base_cuida_los_documentos_y_los_folios() {
    let (_dir, ruta) = carpeta();
    let con = con_un_documento(&ruta);
    let todo = || -> Vec<String> {
        ["documentos", "cafs", "folios_perdidos", "empresas"]
            .map(|t| {
                let mut consulta = con.prepare(&format!("SELECT * FROM {t}")).unwrap();
                let columnas = consulta.column_count();
                let filas = consulta
                    .query_map([], |f| {
                        (0..columnas)
                            .map(|i| f.get_ref(i).map(|v| format!("{v:?}")))
                            .collect::<Result<Vec<_>, _>>()
                    })
                    .unwrap();
                format!("{:?}", filas.map(Result::unwrap).collect::<Vec<_>>())
            })
            .to_vec()
    };
    let antes = todo();
    let otro = |id: &str, folio: u32, clave: &str| {
        DOCUMENTO
            .replace("'d'", &format!("'{id}'"))
            .replace("33, 1,", &format!("33, {folio},"))
            .replace("'k'", &format!("'{clave}'"))
    };
    let caf = |id: &str, rango: &str| {
        CAF.replace("'f'", &format!("'{id}'"))
            .replace("1, 10, 1", rango)
    };
    let otra_empresa = EMPRESA.replace("'e'", "'e2'");
    con.execute(&otra_empresa, []).unwrap();
    let con_dos = todo();
    assert_ne!(con_dos, antes);
    let malas = [
        "UPDATE documentos SET total = 1".to_string(),
        "UPDATE documentos SET estado = 'enviado'".into(),
        "DELETE FROM documentos".into(),
        DOCUMENTO.replace("INSERT", "INSERT OR REPLACE"),
        // Mismo folio, folio no tomado, folio ya pasado.
        otro("d2", 1, "k2"),
        otro("d2", 2, "k2"),
        // Una clave, un documento.
        otro("d2", 1, "k").replace("INSERT", "INSERT OR REPLACE"),
        "UPDATE cafs SET siguiente = 1".into(),
        "UPDATE cafs SET siguiente = 12".into(),
        "UPDATE cafs SET hasta = 20".into(),
        "DELETE FROM cafs".into(),
        // Se cruzan con el rango 1 a 10, o con lo perdido, 50 a 60.
        caf("f2", "10, 20, 10"),
        caf("f2", "5, 6, 5"),
        caf("f2", "11, 50, 11"),
        caf("f2", "11, 1011, 11"),
        CAF.replace("INSERT", "INSERT OR REPLACE"),
        // Otra empresa con el mismo RUT, y una con otro RUT.
        caf("f2", "11, 20, 11").replace("'e'", "'e2'"),
        caf("f2", "11, 20, 11").replace("76111111-6", "77222222-8"),
        "UPDATE empresas SET identificador = '77222222-8' WHERE id = 'e'".into(),
        "UPDATE folios_perdidos SET hasta = 55".into(),
        "DELETE FROM folios_perdidos".into(),
        "INSERT INTO autoridades_prueba VALUES ('a2', x'00', x'01', 1, 0)".into(),
    ];
    for sql in malas {
        con.execute(&sql, []).expect_err(&sql);
        assert_eq!(todo(), con_dos, "{sql}");
    }
    // El que sigue, y el rango pegado al anterior, sí.
    con.execute(TOMAR, []).unwrap();
    con.execute(&otro("d2", 2, "k2"), []).unwrap();
    con.execute(&caf("f2", "11, 20, 11"), []).unwrap();
    con.execute("UPDATE empresas SET nombre = 'Otro nombre'", [])
        .unwrap();
}

/// Lo que se le dice a la persona cuando la base es de la otra clase.
fn otra_clase(error: ErrorAlmacen) {
    let ErrorAlmacen::NoSePuede(texto) = &error else {
        panic!("{error:?}");
    };
    assert!(texto.contains("de prueba"), "{texto}");
}

#[test]
fn no_se_cruzan_y_ningun_byte_cambia() {
    for prueba in [false, true] {
        let (dir, ruta) = carpeta();
        crear(&ruta, prueba);
        let mala = dir.path().join("otra").join("getfactura.db");
        crear(&mala, !prueba);
        let respaldo = dir.path().join("otra.respaldo");
        Almacen::respaldar_archivo(&mala, &respaldo).unwrap();
        // Con algo solo en el -wal: abrirla con SQLite ya la cambiaría.
        let con = conectar(&ruta);
        con.execute(EMPRESA, []).unwrap();
        let copia = dir.path().join("corte").join("getfactura.db");
        fs::create_dir(copia.parent().unwrap()).unwrap();
        for sufijo in ["", "-wal"] {
            let de = format!("{}{sufijo}", ruta.display());
            fs::copy(de, format!("{}{sufijo}", copia.display())).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let privada = fs::Permissions::from_mode(0o700);
            fs::set_permissions(copia.parent().unwrap(), privada).unwrap();
        }
        drop(con);

        let antes = foto(copia.parent().unwrap());
        assert_eq!(antes.len(), 2);
        let abrir = if prueba { Almacen::abrir } else { abrir_prueba };
        otra_clase(abrir(&copia).unwrap_err());
        assert_eq!(foto(copia.parent().unwrap()), antes);

        // El respaldo es de la otra clase, se diga lo que se diga de la base.
        let bytes = fs::read(&respaldo).unwrap();
        for como_prueba in [false, true] {
            let restaurar = if como_prueba {
                Almacen::restaurar_prueba
            } else {
                Almacen::restaurar
            };
            otra_clase(restaurar(&respaldo, &copia, AHORA).unwrap_err());
            assert_eq!(foto(copia.parent().unwrap()), antes);
        }
        if !prueba {
            // Una app, que hoy no tiene documentos de prueba.
            otra_clase(Almacen::recuperar(&respaldo, &copia, AHORA, |_| Ok(())).unwrap_err());
            otra_clase(Almacen::resumir_respaldo(&respaldo, &copia, |_| Ok(())).unwrap_err());
            assert_eq!(foto(copia.parent().unwrap()), antes);
        }
        // Y tampoco donde todavía no hay nada.
        let vacia = dir.path().join("vacia").join("getfactura.db");
        let restaurar = if prueba {
            Almacen::restaurar_prueba
        } else {
            Almacen::restaurar
        };
        otra_clase(restaurar(&respaldo, &vacia, AHORA).unwrap_err());
        assert!(!vacia.exists());
        assert_eq!(fs::read(&respaldo).unwrap(), bytes);
        // La de siempre sigue abriendo.
        crear(&copia, prueba);
    }
}

#[test]
fn el_respaldo_de_prueba_se_restaura_en_la_de_prueba() {
    let (dir, ruta) = carpeta();
    drop(con_un_documento(&ruta));
    let respaldo = dir.path().join("p.respaldo");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    Almacen::restaurar_prueba(&respaldo, &ruta, AHORA).unwrap();
    let n: i64 = conectar(&ruta)
        .query_row("SELECT count(*) FROM documentos", [], |f| f.get(0))
        .unwrap();
    assert_eq!(n, 1);
    drop(abrir_prueba(&ruta).unwrap());
}

/// Exactamente los disparadores de su migración, y nada fiscal en una normal.
#[test]
fn un_respaldo_con_otros_disparadores_o_que_no_calza_se_rechaza() {
    let (dir, ruta) = carpeta();
    drop(con_un_documento(&ruta));
    let sano = dir.path().join("sano");
    Almacen::respaldar_archivo(&ruta, &sano).unwrap();
    let mut bytes = fs::read(&sano).unwrap();
    bytes.truncate(bytes.len() - 48);
    let igual_de_otro_modo = "CREATE TRIGGER documentos_no_se_borran BEFORE DELETE ON documentos
        WHEN OLD.folio > 1 BEGIN SELECT RAISE(ABORT, 'un documento guardado no se borra'); END;";
    let casos = [
        (
            "de-menos",
            "DROP TRIGGER documentos_no_se_borran".into(),
            false,
        ),
        (
            "de-mas",
            "CREATE TRIGGER g AFTER INSERT ON clientes BEGIN DELETE FROM clientes; END".into(),
            false,
        ),
        (
            "distinto",
            format!("DROP TRIGGER documentos_no_se_borran; {igual_de_otro_modo}"),
            false,
        ),
        // Se quita el disparador, se cambia lo que cuida y se vuelve a poner igual.
        (
            "sin-clase",
            sin_cuidar("base_no_se_borra", "DELETE FROM base"),
            false,
        ),
        (
            "normal-con-documentos",
            sin_cuidar("base_fija", "UPDATE base SET prueba = 0"),
            false,
        ),
        ("sano", "SELECT 1".into(), true),
    ];
    for (nombre, sql, sirve) in casos {
        let respaldo = dir.path().join(format!("{nombre}.db"));
        fs::write(&respaldo, &bytes).unwrap();
        let con = Connection::open(&respaldo).unwrap();
        con.execute_batch("PRAGMA journal_mode = delete").unwrap();
        con.execute_batch(&sql).unwrap();
        drop(con);
        for restaurar in [Almacen::restaurar_prueba, Almacen::restaurar] {
            let otra = dir.path().join(format!("{nombre}-aqui")).join("g.db");
            let hecho = restaurar(&respaldo, &otra, AHORA);
            if !sirve {
                assert_eq!(hecho.unwrap_err(), ErrorAlmacen::RespaldoDanado, "{nombre}");
            } else {
                hecho.unwrap();
                break;
            }
        }
    }
}

/// El SQL de un disparador tal como lo trae la migración.
fn sin_cuidar(disparador: &str, sql: &str) -> String {
    let migracion = include_str!("../src/migraciones/3.sql");
    let desde = migracion
        .find(&format!("CREATE TRIGGER {disparador} "))
        .unwrap();
    let hasta = desde + migracion[desde..].find("END;").unwrap() + 4;
    let original = &migracion[desde..hasta];
    format!("DROP TRIGGER {disparador}; {sql}; {original}")
}

/// Actualizar el programa: la base de la versión 2 se abre igual y queda como normal.
#[test]
fn una_base_de_hoy_se_abre_y_es_normal() {
    let v2 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v2.respaldo");
    let (_dir, ruta) = carpeta();
    fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    fs::copy(&v2, &ruta).unwrap();
    // El mismo motivo que al crear: nadie más puede escribir ahí.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(ruta.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let antes = foto(ruta.parent().unwrap());
    otra_clase(abrir_prueba(&ruta).unwrap_err());
    assert_eq!(foto(ruta.parent().unwrap()), antes);

    let almacen = Almacen::abrir(&ruta).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap();
    assert!(almacen.inicial(&local.id).unwrap().is_some());
    assert_eq!(almacen.empresas_de(&local.id).unwrap().len(), 1);
    drop(almacen);
    let (version, prueba): (i64, bool) = conectar(&ruta)
        .query_row(
            "SELECT (SELECT user_version FROM pragma_user_version), prueba FROM base",
            [],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .unwrap();
    assert_eq!((version, prueba), (5, false));
}
