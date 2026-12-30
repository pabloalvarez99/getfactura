//! Abrir, permisos, candado, respaldar y restaurar, con archivos reales.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use getfactura_storage::{Almacen, ErrorAlmacen, TipoSesion};
use rusqlite::Connection;
use tempfile::TempDir;

const AHORA: i64 = 1_798_038_000; // 2026-12-23T15:00:00Z
const GFAC: u32 = 0x4746_4143;

/// Con su ruta real, que es la que responde el programa: en Mac la temporal está tras un enlace.
fn temporal() -> TempDir {
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

fn carpeta() -> (TempDir, PathBuf) {
    let dir = temporal();
    let ruta = dir.path().join("datos").join("getfactura.db");
    (dir, ruta)
}

fn junto_a(ruta: &Path, sufijo: &str) -> PathBuf {
    PathBuf::from(format!("{}{sufijo}", ruta.display()))
}

/// Todo lo que hay en la carpeta, byte a byte, salvo el candado (siempre vacío).
fn foto(carpeta: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(carpeta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|r| !r.to_string_lossy().ends_with(".candado"))
        .map(|r| (r.clone(), fs::read(&r).unwrap()))
        .collect()
}

/// Como los respaldos de antes de la huella.
fn sin_cola(mut respaldo: Vec<u8>) -> Vec<u8> {
    respaldo.truncate(respaldo.len() - 48);
    respaldo
}

fn token(n: u32) -> [u8; 32] {
    let mut token = [7; 32];
    token[..4].copy_from_slice(&n.to_be_bytes());
    token
}

/// El texto de `NoSePuede`, que se muestra tal cual.
fn para_la_persona(error: ErrorAlmacen) -> String {
    let ErrorAlmacen::NoSePuede(texto) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(error.to_string(), *texto);
    texto.clone()
}

/// Una base con una cuenta y varias sesiones, cerrada.
fn base_con_datos(ruta: &Path, nombre: &str) {
    let almacen = Almacen::abrir(ruta).unwrap();
    let usuario = almacen.crear_primer_usuario(nombre, "hash", AHORA).unwrap();
    for n in 0..300 {
        almacen
            .crear_sesion(&usuario.id, TipoSesion::Api, token(n), AHORA, AHORA + 60)
            .unwrap();
    }
}

fn tiene_a(ruta: &Path, nombre: &str) -> bool {
    let almacen = Almacen::abrir(ruta).unwrap();
    almacen.usuario_y_clave(nombre).unwrap().is_some()
}

#[test]
fn crear_cerrar_y_reabrir() {
    let (_dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    assert!(
        !junto_a(&ruta, "-wal").exists(),
        "al cerrar queda un solo archivo"
    );

    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.revisar().unwrap();
    let (usuario, hash) = almacen.usuario_y_clave("ana").unwrap().unwrap();
    assert_eq!((usuario.nombre.as_str(), hash.as_str()), ("ana", "hash"));
    let sesion = almacen.sesion(token(299), AHORA).unwrap().unwrap();
    assert_eq!(sesion.usuario, usuario);
}

#[test]
fn revisar_no_deja_rastro() {
    let (_dir, ruta) = carpeta();
    let almacen = Almacen::abrir(&ruta).unwrap();
    let antes = foto(ruta.parent().unwrap());
    almacen.revisar().unwrap();
    almacen.revisar().unwrap();
    assert_eq!(foto(ruta.parent().unwrap()).len(), antes.len());
    drop(almacen);
    let con = Connection::open(&ruta).unwrap();
    let hay: bool = con
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name LIKE 'prueba%')",
            [],
            |f| f.get(0),
        )
        .unwrap();
    assert!(!hay);
}

#[cfg(unix)]
#[test]
fn permisos_solo_del_dueno() {
    use std::os::unix::fs::PermissionsExt;
    let modo = |r: &Path| fs::metadata(r).unwrap().permissions().mode() & 0o777;

    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    let anterior = Almacen::restaurar(&respaldo, &ruta, AHORA)
        .unwrap()
        .anterior
        .unwrap();
    fs::set_permissions(&ruta, fs::Permissions::from_mode(0o644)).unwrap();

    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.cambiar_clave("ana", "otro").unwrap();
    let en_caliente = dir.path().join("copia2.db");
    almacen.respaldar(&en_caliente).unwrap();

    assert_eq!(modo(ruta.parent().unwrap()), 0o700);
    for sufijo in ["", "-wal", "-shm", ".candado"] {
        assert_eq!(modo(&junto_a(&ruta, sufijo)), 0o600, "{sufijo}");
    }
    for archivo in [respaldo, anterior, en_caliente] {
        assert_eq!(modo(&archivo), 0o600, "{}", archivo.display());
    }
}

/// Copia los archivos con la conexión abierta: así quedan tras un corte, con -wal.
fn como_tras_un_corte(origen: &Path, destino: &Path) {
    fs::create_dir_all(destino.parent().unwrap()).unwrap();
    fs::copy(origen, destino).unwrap();
    fs::copy(junto_a(origen, "-wal"), junto_a(destino, "-wal")).unwrap();
}

#[test]
fn lo_que_no_es_nuestro_queda_igual() {
    let dir = temporal();
    // Una base ajena y una nuestra del futuro, ambas con -wal pendiente.
    let armar = |nombre: &str, sql: &str| {
        let origen = dir.path().join(nombre);
        let con = Connection::open(&origen).unwrap();
        con.execute_batch(&format!(
            "{sql} PRAGMA journal_mode = WAL; CREATE TABLE t (x);"
        ))
        .unwrap();
        let destino = dir
            .path()
            .join(format!("de-{nombre}"))
            .join("getfactura.db");
        como_tras_un_corte(&origen, &destino);
        destino
    };
    let ajena = armar(
        "ajena",
        "PRAGMA application_id = 5; PRAGMA user_version = 1;",
    );
    let sin_marca = armar("sin-marca", "PRAGMA user_version = 1;");
    let futura = armar(
        "futura",
        &format!("PRAGMA application_id = {GFAC}; PRAGMA user_version = 99;"),
    );
    let suelto = |nombre: &str, bytes: &[u8]| {
        let ruta = dir.path().join(nombre).join("getfactura.db");
        fs::create_dir(ruta.parent().unwrap()).unwrap();
        fs::write(&ruta, bytes).unwrap();
        ruta
    };
    let texto = suelto("texto", &[b'x'; 5000]);
    let vacio = suelto("vacio", b"");

    let nueva = ErrorAlmacen::BaseMasNueva {
        base: 99,
        programa: 5,
    };
    let casos = [
        (ajena, ErrorAlmacen::NoEsGetfactura),
        (sin_marca, ErrorAlmacen::NoEsGetfactura),
        (texto, ErrorAlmacen::NoEsGetfactura),
        (vacio, ErrorAlmacen::NoEsGetfactura),
        (futura, nueva),
    ];
    for (ruta, esperado) in casos {
        let antes = foto(ruta.parent().unwrap());
        assert_eq!(Almacen::abrir(&ruta).unwrap_err(), esperado);
        let destino = dir.path().join("no-debe-salir.db");
        assert_eq!(
            Almacen::respaldar_archivo(&ruta, &destino).unwrap_err(),
            esperado
        );
        assert!(!destino.exists());
        assert_eq!(foto(ruta.parent().unwrap()), antes, "{}", ruta.display());
    }
}

/// Una base nuestra cuyo último cambio, `sql`, está solo en el -wal.
fn con_cambio_en_el_wal(dir: &Path, nombre: &str, sql: &str) -> PathBuf {
    let origen = dir.join(format!("{nombre}-origen")).join("getfactura.db");
    base_con_datos(&origen, "ana");
    let con = Connection::open(&origen).unwrap();
    con.execute_batch("PRAGMA wal_autocheckpoint = 0; DELETE FROM sesiones;")
        .unwrap();
    con.execute_batch(sql).unwrap();
    let destino = dir.join(nombre).join("getfactura.db");
    como_tras_un_corte(&origen, &destino);
    destino
}

#[test]
fn lo_que_solo_dice_el_wal_tambien_cuenta() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "beto");
    let bueno = dir.path().join("bueno.db");
    Almacen::respaldar_archivo(&ruta, &bueno).unwrap();
    let nueva = ErrorAlmacen::BaseMasNueva {
        base: 99,
        programa: 5,
    };
    let casos = [
        ("futura", "PRAGMA user_version = 99", nueva),
        (
            "ajena",
            "PRAGMA application_id = 5",
            ErrorAlmacen::NoEsGetfactura,
        ),
    ];
    for (nombre, sql, esperado) in casos {
        let mala = con_cambio_en_el_wal(dir.path(), nombre, sql);
        let antes = foto(mala.parent().unwrap());
        assert_eq!(antes.len(), 2);

        assert_eq!(Almacen::abrir(&mala).unwrap_err(), esperado);
        assert_eq!(foto(mala.parent().unwrap()), antes, "abrir {nombre}");

        let destino = dir.path().join("no-debe-salir.db");
        let error = Almacen::respaldar_archivo(&mala, &destino).unwrap_err();
        assert_eq!(error, esperado);
        assert!(!destino.exists());
        assert_eq!(foto(mala.parent().unwrap()), antes, "respaldar {nombre}");

        // Como respaldo: se rechaza y ni él ni la base cambian.
        let base = foto(ruta.parent().unwrap());
        let error = Almacen::restaurar(&mala, &ruta, AHORA).unwrap_err();
        assert_eq!(error, esperado);
        assert_eq!(foto(mala.parent().unwrap()), antes, "restaurar {nombre}");
        assert_eq!(foto(ruta.parent().unwrap()), base);

        // Como base actual: se guarda tal cual, con su -wal.
        let anterior = Almacen::restaurar(&bueno, &mala, AHORA)
            .unwrap()
            .anterior
            .unwrap();
        for sufijo in ["", "-wal"] {
            assert_eq!(
                fs::read(junto_a(&anterior, sufijo)).unwrap(),
                antes[&junto_a(&mala, sufijo)],
                "{nombre}{sufijo}"
            );
        }
        assert!(tiene_a(&mala, "beto"));
    }
}

/// Lo que SQLite descartaría al recuperar no puede impedir abrir.
#[test]
fn un_wal_cortado_en_la_ultima_escritura_se_abre() {
    let dir = temporal();
    for (nombre, cortar) in [("cortado", true), ("rayado", false)] {
        let ruta = con_cambio_en_el_wal(dir.path(), nombre, "PRAGMA user_version = 99");
        let wal = junto_a(&ruta, "-wal");
        let mut bytes = fs::read(&wal).unwrap();
        let ultimo = bytes.pop().unwrap();
        if !cortar {
            bytes.push(!ultimo);
        }
        fs::write(&wal, bytes).unwrap();

        let almacen = Almacen::abrir(&ruta).unwrap();
        almacen.revisar().unwrap();
        assert!(almacen.usuario_y_clave("ana").unwrap().is_some());
        // El cambio anterior, ya confirmado en el -wal, sí está.
        assert_eq!(almacen.sesion(token(1), AHORA).unwrap(), None);
    }
}

#[test]
fn abre_lo_que_dejo_un_corte() {
    let (dir, ruta) = carpeta();
    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let otra = dir.path().join("otra").join("getfactura.db");
    como_tras_un_corte(&ruta, &otra);
    assert!(tiene_a(&otra, "ana"));
}

#[test]
fn no_crea_una_base_encima_de_restos() {
    let (_dir, ruta) = carpeta();
    fs::create_dir(ruta.parent().unwrap()).unwrap();
    fs::write(junto_a(&ruta, "-wal"), "restos").unwrap();
    let antes = foto(ruta.parent().unwrap());
    let error = Almacen::abrir(&ruta).unwrap_err();
    assert!(matches!(error, ErrorAlmacen::Interno(_)));
    assert_eq!(foto(ruta.parent().unwrap()), antes);
}

#[test]
fn un_solo_getfactura_a_la_vez() {
    let (dir, ruta) = carpeta();
    let respaldo = dir.path().join("copia.db");
    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    almacen.respaldar(&respaldo).unwrap();

    assert_eq!(Almacen::abrir(&ruta).unwrap_err(), ErrorAlmacen::EnUso);
    assert_eq!(
        Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap_err(),
        ErrorAlmacen::EnUso
    );
    almacen.revisar().unwrap();
    drop(almacen);
    assert!(tiene_a(&ruta, "ana"));
}

#[test]
fn restaurar_espera_a_quien_esta_respaldando() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();

    // Como la orden `respaldar` a medias: lee la base sin tener el candado.
    let lector = Connection::open(&ruta).unwrap();
    lector
        .execute_batch("BEGIN; SELECT count(*) FROM usuarios;")
        .unwrap();
    let antes = fs::read(&ruta).unwrap();
    assert_eq!(
        Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap_err(),
        ErrorAlmacen::EnUso
    );
    assert_eq!(fs::read(&ruta).unwrap(), antes);
}

#[test]
fn respaldar_mientras_se_escribe_y_restaurar() {
    let (dir, ruta) = carpeta();
    let almacen = Almacen::abrir(&ruta).unwrap();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let seguir = AtomicBool::new(true);
    let mut respaldos = Vec::new();

    std::thread::scope(|hilos| {
        hilos.spawn(|| {
            let mut n = 0;
            while seguir.load(Ordering::Relaxed) {
                almacen
                    .crear_sesion(&ana.id, TipoSesion::Api, token(n), AHORA, AHORA + 60)
                    .unwrap();
                n += 1;
            }
        });
        for i in 0..5 {
            let caliente = dir.path().join(format!("caliente-{i}.db"));
            almacen.respaldar(&caliente).unwrap();
            let orden = dir.path().join(format!("orden-{i}.db"));
            Almacen::respaldar_archivo(&ruta, &orden).unwrap();
            respaldos.extend([caliente, orden]);
        }
        seguir.store(false, Ordering::Relaxed);
    });
    almacen.revisar().unwrap();
    drop(almacen);

    for respaldo in respaldos {
        assert!(!junto_a(&respaldo, "-wal").exists());
        let otra = respaldo.with_extension("carpeta").join("getfactura.db");
        let hecho = Almacen::restaurar(&respaldo, &otra, AHORA).unwrap();
        assert!(hecho.con_huella && hecho.anterior.is_none());
        assert!(tiene_a(&otra, "ana"));
    }
}

#[test]
fn restaurar_guarda_la_anterior() {
    let (dir, ruta) = carpeta();
    let origen = dir.path().join("origen").join("getfactura.db");
    base_con_datos(&origen, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&origen, &respaldo).unwrap();
    let bytes_respaldo = fs::read(&respaldo).unwrap();

    base_con_datos(&ruta, "beto");
    let anterior = Almacen::restaurar(&respaldo, &ruta, AHORA)
        .unwrap()
        .anterior
        .unwrap();
    assert_eq!(anterior, junto_a(&ruta, ".antes-de-restaurar-2026-12-23"));
    assert!(tiene_a(&ruta, "ana") && !tiene_a(&ruta, "beto"));

    // La anterior sirve para volver atrás, y el mismo día no se pisa.
    let segunda = Almacen::restaurar(&anterior, &ruta, AHORA)
        .unwrap()
        .anterior
        .unwrap();
    assert_eq!(segunda, junto_a(&ruta, ".antes-de-restaurar-2026-12-23-2"));
    assert!(tiene_a(&ruta, "beto"));
    assert_eq!(fs::read(&respaldo).unwrap(), bytes_respaldo);
}

#[test]
fn restaurar_sobre_una_base_danada_o_cortada() {
    let (dir, ruta) = carpeta();
    let origen = dir.path().join("origen").join("getfactura.db");
    base_con_datos(&origen, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&origen, &respaldo).unwrap();

    // Base cortada: lo último está solo en el -wal, y no se puede perder.
    let viva = dir.path().join("viva").join("getfactura.db");
    let almacen = Almacen::abrir(&viva).unwrap();
    almacen.crear_primer_usuario("beto", "hash", AHORA).unwrap();
    como_tras_un_corte(&viva, &ruta);
    let anterior = Almacen::restaurar(&respaldo, &ruta, AHORA)
        .unwrap()
        .anterior
        .unwrap();
    assert!(tiene_a(&ruta, "ana"));
    let otra = dir.path().join("otra").join("getfactura.db");
    Almacen::restaurar(&anterior, &otra, AHORA).unwrap();
    assert!(tiene_a(&otra, "beto"));

    // Base ilegible: se guarda tal cual y se restaura igual.
    fs::write(&ruta, "destruida").unwrap();
    let anterior = Almacen::restaurar(&respaldo, &ruta, AHORA)
        .unwrap()
        .anterior
        .unwrap();
    assert_eq!(fs::read(anterior).unwrap(), b"destruida");
    assert!(tiene_a(&ruta, "ana"));
}

/// Una base con `ana`, su respaldo, y el `-wal` que dejó después sin su base.
fn respaldo_y_wal_suelto(dir: &Path, ruta: &Path) -> PathBuf {
    let origen = dir.join("origen").join("getfactura.db");
    base_con_datos(&origen, "ana");
    let almacen = Almacen::abrir(&origen).unwrap();
    let respaldo = dir.join("copia.db");
    almacen.respaldar(&respaldo).unwrap();
    almacen.limpiar(AHORA + 100).unwrap();
    fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let solo_mia = fs::Permissions::from_mode(0o700);
        fs::set_permissions(ruta.parent().unwrap(), solo_mia).unwrap();
    }
    fs::copy(junto_a(&origen, "-wal"), junto_a(ruta, "-wal")).unwrap();
    respaldo
}

/// Falta la base y queda su -wal; se recupera, se trabaja y se recupera otra vez el mismo día.
#[test]
fn una_copia_guardada_no_queda_junto_a_un_wal_ajeno() {
    let (dir, ruta) = carpeta();
    let respaldo = respaldo_y_wal_suelto(dir.path(), &ruta);
    let suelto = fs::read(junto_a(&ruta, "-wal")).unwrap();
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert_eq!(hecho.anterior, None);
    let primera = junto_a(&ruta, ".antes-de-restaurar-2026-12-23");
    assert_eq!(fs::read(junto_a(&primera, "-wal")).unwrap(), suelto);

    let trabajo = |ruta: &Path| {
        let almacen = Almacen::abrir(ruta).unwrap();
        let ana = almacen.usuario_y_clave("ana").unwrap().unwrap().0;
        (almacen, ana.id)
    };
    let (almacen, ana) = trabajo(&ruta);
    almacen
        .guardar_inicial(&ana, "CL", "lo trabajado", None, AHORA)
        .unwrap();
    drop(almacen);
    let hecho = Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    let anterior = hecho.anterior.unwrap();
    for sufijo in ["-wal", "-shm", "-journal"] {
        assert!(!junto_a(&anterior, sufijo).exists(), "{sufijo}");
    }

    // Vuelve atrás con esa copia: está lo trabajado.
    Almacen::restaurar(&anterior, &ruta, AHORA).unwrap();
    let (almacen, ana) = trabajo(&ruta);
    let inicial = almacen.inicial(&ana).unwrap();
    assert_eq!(inicial.unwrap().contenido, "lo trabajado");
    assert_eq!(fs::read(junto_a(&primera, "-wal")).unwrap(), suelto);
}

/// Murió con el -wal ya guardado y sin borrar el de la base: se puede reintentar el mismo día.
#[test]
fn reintentar_tras_morir_con_el_wal_ya_guardado() {
    let (dir, ruta) = carpeta();
    let respaldo = respaldo_y_wal_suelto(dir.path(), &ruta);
    let suelto = fs::read(junto_a(&ruta, "-wal")).unwrap();
    let primera = junto_a(&ruta, ".antes-de-restaurar-2026-12-23");
    fs::write(junto_a(&primera, "-wal"), &suelto).unwrap();

    Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    assert!(tiene_a(&ruta, "ana"));
    for guardada in [&primera, &junto_a(&primera, "-2")] {
        assert_eq!(fs::read(junto_a(guardada, "-wal")).unwrap(), suelto);
    }
}

#[test]
fn respaldo_malo_se_rechaza_sin_tocar_la_base() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let bueno = dir.path().join("bueno.db");
    Almacen::respaldar_archivo(&ruta, &bueno).unwrap();
    // Sin su huella: aquí se prueba lo que nota el resto de la revisión.
    let bytes = sin_cola(fs::read(&bueno).unwrap());

    let archivo = |nombre: &str, bytes: &[u8]| {
        let r = dir.path().join(nombre);
        fs::write(&r, bytes).unwrap();
        r
    };
    let con_sql = |nombre: &str, sql: &str| {
        let r = archivo(nombre, &bytes);
        let con = Connection::open(&r).unwrap();
        con.execute_batch(sql).unwrap();
        r
    };
    let mut solo_lectura = bytes.clone();
    solo_lectura[18] = 3;
    let mut rayado = bytes.clone();
    let medio = rayado.len() / 2;
    rayado[medio..medio + 8192].fill(0xFF);

    let casos = [
        (
            archivo("cortado", &bytes[..medio]),
            ErrorAlmacen::RespaldoDanado,
        ),
        (archivo("rayado", &rayado), ErrorAlmacen::RespaldoDanado),
        (
            archivo("texto", &[b'x'; 5000]),
            ErrorAlmacen::NoEsGetfactura,
        ),
        (
            con_sql("ajeno", "PRAGMA application_id = 5"),
            ErrorAlmacen::NoEsGetfactura,
        ),
        (
            con_sql("futuro", "PRAGMA user_version = 99"),
            ErrorAlmacen::BaseMasNueva {
                base: 99,
                programa: 5,
            },
        ),
        (
            con_sql(
                "gatillo",
                "CREATE TRIGGER g AFTER INSERT ON usuarios BEGIN DELETE FROM sesiones; END",
            ),
            ErrorAlmacen::RespaldoDanado,
        ),
        (
            con_sql("vista", "CREATE VIEW v AS SELECT 1"),
            ErrorAlmacen::RespaldoDanado,
        ),
        (
            con_sql("de-mas", "CREATE TABLE extra (x)"),
            ErrorAlmacen::RespaldoDanado,
        ),
        (
            con_sql("de-menos", "DROP TABLE repeticiones"),
            ErrorAlmacen::RespaldoDanado,
        ),
        (
            con_sql(
                "huerfano",
                "PRAGMA foreign_keys = OFF; DELETE FROM usuarios",
            ),
            ErrorAlmacen::RespaldoDanado,
        ),
        (
            archivo("solo-lectura", &solo_lectura),
            ErrorAlmacen::RespaldoDanado,
        ),
        (dir.path().join("no-existe"), ErrorAlmacen::NoEncontrado),
    ];
    let antes = foto(ruta.parent().unwrap());
    for (respaldo, esperado) in casos {
        assert_eq!(
            Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap_err(),
            esperado,
            "{}",
            respaldo.display()
        );
        assert_eq!(
            foto(ruta.parent().unwrap()),
            antes,
            "{}",
            respaldo.display()
        );
    }
}

#[test]
fn respaldar_no_pisa_ni_deja_restos() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let ocupado = dir.path().join("ocupado.db");
    fs::write(&ocupado, "algo mío").unwrap();
    let almacen = Almacen::abrir(&ruta).unwrap();
    assert_eq!(
        almacen.respaldar(&ocupado).unwrap_err(),
        ErrorAlmacen::DestinoExiste
    );
    assert_eq!(
        Almacen::respaldar_archivo(&ruta, &ocupado).unwrap_err(),
        ErrorAlmacen::DestinoExiste
    );
    assert_eq!(fs::read(&ocupado).unwrap(), "algo mío".as_bytes());

    let destino = dir.path().join("copia.db");
    assert_eq!(
        Almacen::respaldar_archivo(&dir.path().join("nada.db"), &destino).unwrap_err(),
        ErrorAlmacen::NoEncontrado
    );
    assert!(!destino.exists());
}

#[test]
fn restaurar_no_toca_el_respaldo_aunque_este_en_la_carpeta() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "beto");
    let origen = dir.path().join("origen").join("getfactura.db");
    base_con_datos(&origen, "ana");
    // Lo que deja un corte al restaurar, y un enlace a eso mismo.
    let restos = junto_a(&ruta, ".nueva");
    Almacen::respaldar_archivo(&origen, &restos).unwrap();
    let bytes = fs::read(&restos).unwrap();
    let mut casos = vec![restos.clone()];
    #[cfg(unix)]
    {
        let enlace = dir.path().join("enlace.db");
        std::os::unix::fs::symlink(&restos, &enlace).unwrap();
        casos.push(enlace);
    }
    for respaldo in casos {
        Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
        assert!(tiene_a(&ruta, "ana"));
        assert_eq!(fs::read(&restos).unwrap(), bytes);
        assert!(!junto_a(&ruta, ".nueva-2").exists());
    }

    // La propia base no es un respaldo de sí misma.
    let antes = foto(ruta.parent().unwrap());
    let error = Almacen::restaurar(&ruta, &ruta, AHORA).unwrap_err();
    assert!(para_la_persona(error).contains("Elige un respaldo"));
    assert_eq!(foto(ruta.parent().unwrap()), antes);
}

#[test]
fn restaurar_no_revive_sesiones() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap();
    let almacen = Almacen::abrir(&ruta).unwrap();
    assert!(almacen.usuario_y_clave("ana").unwrap().is_some());
    for n in 0..300 {
        assert_eq!(almacen.sesion(token(n), AHORA).unwrap(), None);
    }
}

/// Por fuera la base parece sana, y el daño aparece recién al copiarla o al leer la copia. Se dice
/// como daño: ni el espacio ni el disco tienen la culpa.
#[test]
fn un_danio_que_se_nota_al_copiar_se_dice_como_danio() {
    for (que, donde, mal) in [
        // Se nota al empezar a copiar.
        ("tamaño de página", 16, &[0, 3][..]),
        // Se nota al leer la copia: el comienzo de la lista de tablas.
        ("lista de tablas", 100, &[0xff; 8]),
        // Se nota al revisar la copia: todo menos la primera página.
        ("tablas", 4096, &[0xff; 8192]),
    ] {
        let (dir, ruta) = carpeta();
        base_con_datos(&ruta, "ana");
        let mut bytes = fs::read(&ruta).unwrap();
        bytes[donde..donde + mal.len()].copy_from_slice(mal);
        fs::write(&ruta, bytes).unwrap();
        let destino = dir.path().join("copia.db");
        let hecho = Almacen::respaldar_archivo(&ruta, &destino);
        assert_eq!(hecho, Err(ErrorAlmacen::RespaldoDanado), "{que}");
        let quedaron = fs::read_dir(dir.path()).unwrap();
        let quedaron = quedaron.map(|e| e.unwrap().file_name().into_string().unwrap());
        let copias: Vec<_> = quedaron.filter(|n| n.starts_with("copia")).collect();
        assert!(copias.is_empty(), "{que}: {copias:?}");
    }
}

/// El índice de los usuarios no calza con su tabla. Todo se lee sin errores: SQLite lo cuenta solo
/// en lo que responde `integrity_check`.
#[test]
fn un_indice_que_no_calza_es_un_danio() {
    let (dir, ruta) = carpeta();
    let origen = dir.path().join("origen").join("getfactura.db");
    base_con_datos(&origen, "ana");
    let copia = dir.path().join("copia.db");
    fs::copy(&origen, &copia).unwrap();
    Almacen::restaurar(&copia, &ruta, AHORA).expect("sana");

    let con = Connection::open(&origen).unwrap();
    let (pagina, largo): (u32, u32) = con
        .query_row(
            "SELECT s.rootpage, p.page_size FROM sqlite_schema s, pragma_page_size p
             WHERE s.type = 'index' AND s.tbl_name = 'usuarios'
               AND (SELECT name FROM pragma_index_info(s.name)) = 'nombre'",
            [],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .unwrap();
    drop(con);
    let (pagina, largo) = (pagina as usize, largo as usize);
    let mut bytes = fs::read(&origen).unwrap();
    let indice = &mut bytes[(pagina - 1) * largo..pagina * largo];
    let ana = indice.windows(3).position(|parte| parte == b"ana").unwrap();
    indice[ana + 2] = b'b';
    fs::write(&origen, &bytes).unwrap();
    fs::write(&copia, &bytes).unwrap();

    let destino = dir.path().join("respaldo.db");
    let hecho = Almacen::respaldar_archivo(&origen, &destino);
    assert_eq!(hecho, Err(ErrorAlmacen::RespaldoDanado));
    assert!(!destino.exists());
    let antes = fs::read(&ruta).unwrap();
    let hecho = Almacen::restaurar(&copia, &ruta, AHORA);
    assert_eq!(hecho.unwrap_err(), ErrorAlmacen::RespaldoDanado);
    assert_eq!(fs::read(&ruta).unwrap(), antes);
}

/// `integrity_check` ejecuta los CHECK del archivo: uno caro colgaría el programa.
#[test]
fn un_respaldo_con_check_caro_se_rechaza_rapido() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    fs::write(&respaldo, sin_cola(fs::read(&respaldo).unwrap())).unwrap();
    let con = Connection::open(&respaldo).unwrap();
    con.execute_batch(
        "PRAGMA ignore_check_constraints = ON;
         CREATE TABLE caro (x INTEGER CHECK (length(hex(zeroblob(100000000 + x))) > 0));
         WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60)
         INSERT INTO caro SELECT i FROM n;",
    )
    .unwrap();
    drop(con);
    let partida = std::time::Instant::now();
    assert_eq!(
        Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap_err(),
        ErrorAlmacen::RespaldoDanado
    );
    let demora = partida.elapsed();
    assert!(demora.as_secs() < 3, "demoró {demora:?}");
}

#[cfg(unix)]
#[test]
fn se_niega_si_otros_escriben_en_la_carpeta() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, ruta) = carpeta();
    let origen = dir.path().join("origen").join("getfactura.db");
    base_con_datos(&origen, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&origen, &respaldo).unwrap();
    let datos = ruta.parent().unwrap();
    fs::create_dir(datos).unwrap();

    for modo in [0o777, 0o770, 0o702] {
        fs::set_permissions(datos, fs::Permissions::from_mode(modo)).unwrap();
        for error in [
            Almacen::abrir(&ruta).unwrap_err(),
            Almacen::restaurar(&respaldo, &ruta, AHORA).unwrap_err(),
        ] {
            let mensaje = para_la_persona(error);
            assert!(mensaje.contains("chmod 700"), "{mensaje}");
        }
        assert_eq!(fs::read_dir(datos).unwrap().count(), 0, "{modo:o}");
    }

    // Que otros puedan mirar los nombres no impide abrir, y no se le cambia el permiso.
    fs::set_permissions(datos, fs::Permissions::from_mode(0o755)).unwrap();
    drop(Almacen::abrir(&ruta).unwrap());
    let modo = fs::metadata(datos).unwrap().permissions().mode();
    assert_eq!(modo & 0o777, 0o755);
}

#[cfg(unix)]
#[test]
fn un_enlace_es_la_misma_base() {
    use std::os::unix::fs::symlink;
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let otra = dir.path().join("otra");
    fs::create_dir(&otra).unwrap();
    let enlace = otra.join("getfactura.db");
    symlink(&ruta, &enlace).unwrap();

    let almacen = Almacen::abrir(&enlace).unwrap();
    assert_eq!(Almacen::abrir(&ruta).unwrap_err(), ErrorAlmacen::EnUso);
    assert_eq!(Almacen::abrir(&enlace).unwrap_err(), ErrorAlmacen::EnUso);
    drop(almacen);

    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&enlace, &respaldo).unwrap();
    Almacen::restaurar(&respaldo, &enlace, AHORA).unwrap();
    assert!(enlace.is_symlink(), "el enlace sigue siendo enlace");
    assert!(tiene_a(&ruta, "ana"));
    assert_eq!(fs::read_dir(&otra).unwrap().count(), 1);

    // Un enlace roto no se cambia por una base vacía.
    let roto = otra.join("roto.db");
    symlink(otra.join("nada.db"), &roto).unwrap();
    let error = Almacen::abrir(&roto).unwrap_err();
    assert!(para_la_persona(error).contains("enlace"));
    assert!(roto.is_symlink());
    assert_eq!(fs::read_dir(&otra).unwrap().count(), 2);
}

#[test]
fn la_carpeta_de_datos_no_puede_ser_un_archivo() {
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    let archivo = dir.path().join("archivo");
    fs::write(&archivo, "algo mío").unwrap();
    for carpeta in [archivo.clone(), archivo.join("datos")] {
        let mala = carpeta.join("getfactura.db");
        for error in [
            Almacen::abrir(&mala).unwrap_err(),
            Almacen::restaurar(&respaldo, &mala, AHORA).unwrap_err(),
        ] {
            assert!(para_la_persona(error).contains("hay un archivo"));
        }
    }
    assert_eq!(fs::read(&archivo).unwrap(), "algo mío".as_bytes());
}

/// Un enlace a un disco sin conectar: si eligiera otra carpeta, creería que perdió sus datos.
#[cfg(unix)]
#[test]
fn un_enlace_roto_pide_revisar_el_disco() {
    use std::os::unix::fs::symlink;
    let (dir, ruta) = carpeta();
    base_con_datos(&ruta, "ana");
    let respaldo = dir.path().join("copia.db");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    let disco = dir.path().join("disco");
    let [enlace, circulo, archivo] =
        ["enlace", "circulo", "archivo.db"].map(|n| dir.path().join(n));
    symlink(&disco, &enlace).unwrap();
    symlink(&circulo, &circulo).unwrap();
    symlink(disco.join("getfactura.db"), &archivo).unwrap();
    let antes = fs::read_dir(dir.path()).unwrap().count();

    for (roto, mala) in [
        (&enlace, enlace.join("getfactura.db")),
        (&enlace, enlace.join("sub").join("getfactura.db")),
        (&circulo, circulo.join("getfactura.db")),
        (&circulo, circulo.join("sub").join("getfactura.db")),
        (&archivo, archivo.clone()),
    ] {
        for error in [
            Almacen::abrir(&mala).unwrap_err(),
            Almacen::restaurar(&respaldo, &mala, AHORA).unwrap_err(),
        ] {
            let texto = para_la_persona(error);
            let nombrado = format!("'{}' es un enlace que no lleva", roto.display());
            assert!(texto.starts_with(&nombrado), "{texto}");
            let disco = texto.find("disco sin conectar").unwrap();
            assert!(disco < texto.find("otra carpeta").unwrap(), "{texto}");
        }
        assert!(roto.is_symlink());
    }
    assert!(!disco.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), antes);

    // Al conectar el disco, el mismo enlace sirve.
    fs::rename(ruta.parent().unwrap(), &disco).unwrap();
    assert!(tiene_a(&enlace.join("getfactura.db"), "ana"));
}

#[cfg(unix)]
#[test]
fn sin_permiso_de_escritura_lo_dice_simple() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, ruta) = carpeta();
    let datos = ruta.parent().unwrap();
    fs::create_dir(datos).unwrap();
    fs::set_permissions(datos, fs::Permissions::from_mode(0o500)).unwrap();
    for mala in [ruta.clone(), datos.join("sub").join("getfactura.db")] {
        let texto = para_la_persona(Almacen::abrir(&mala).unwrap_err());
        let carpeta = format!("'{}'", mala.parent().unwrap().display());
        assert!(texto.starts_with("No hay permiso"), "{texto}");
        assert!(texto.contains(&carpeta), "{texto}");
    }
    assert_eq!(fs::read_dir(datos).unwrap().count(), 0);
}

/// El enlace está sano: ni es un archivo ni hay que elegir otra carpeta.
#[cfg(unix)]
#[test]
fn un_enlace_sano_sin_permiso_para_llegar_lo_dice() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (dir, ruta) = carpeta();
    let respaldo = dir.path().join("copia.db");
    base_con_datos(&ruta, "ana");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    let cerrada = dir.path().join("cerrada");
    let datos = cerrada.join("datos");
    fs::create_dir(&cerrada).unwrap();
    fs::rename(ruta.parent().unwrap(), &datos).unwrap();
    let [tras, base, relativo] = ["tras", "base.db", "relativo.db"].map(|n| dir.path().join(n));
    symlink(&datos, &tras).unwrap();
    symlink(datos.join("getfactura.db"), &base).unwrap();
    symlink("cerrada/datos/getfactura.db", &relativo).unwrap();
    let antes = foto(&datos);
    let permiso = |modo| fs::set_permissions(&cerrada, fs::Permissions::from_mode(modo)).unwrap();

    permiso(0o000);
    let errores = [
        (&tras, tras.join("getfactura.db")),
        (&tras, tras.join("sub").join("getfactura.db")),
        (&datos, base.clone()),
        (&datos, relativo.clone()),
    ]
    .map(|(carpeta, mala)| {
        let abrir = Almacen::abrir(&mala).err();
        let restaurar = Almacen::restaurar(&respaldo, &mala, AHORA).err();
        (carpeta, [abrir, restaurar])
    });
    permiso(0o700);

    assert_eq!(foto(&datos), antes);
    for (carpeta, errores) in errores {
        for error in errores {
            let texto = para_la_persona(error.unwrap());
            assert!(texto.starts_with("No hay permiso"), "{texto}");
            let nombrada = format!("'{}'", carpeta.display());
            assert!(texto.contains(&nombrada), "{texto}");
            assert!(!texto.contains("otra carpeta"), "{texto}");
        }
    }
    for buena in [tras.join("getfactura.db"), base, relativo] {
        assert!(tiene_a(&buena, "ana"));
    }
}

/// No es una prueba: es otro programa que abre la base y la cierra.
#[test]
fn hijo_que_mira() {
    if let Ok(ruta) = std::env::var("GETFACTURA_PRUEBA_MIRAR") {
        let con = Connection::open(ruta).unwrap();
        let cuantos = con.query_row("SELECT count(*) FROM usuarios", [], |f| f.get::<_, i64>(0));
        assert_eq!(cuantos, Ok(1));
    }
}

/// Cerrar un archivo que SQLite tiene abierto en este mismo proceso suelta sus candados: otro
/// programa creería que la base está libre y le quitaría el -wal.
#[cfg(unix)]
#[test]
fn pedir_la_propia_base_no_suelta_sus_candados() {
    let (dir, ruta) = carpeta();
    let almacen = Almacen::abrir(&ruta).unwrap();
    almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let duro = dir.path().join("la-misma.db");
    fs::hard_link(&ruta, &duro).unwrap();
    let enlace = dir.path().join("enlace.db");
    std::os::unix::fs::symlink(&ruta, &enlace).unwrap();
    let propias = [ruta.clone(), duro, enlace, junto_a(&ruta, "-shm")];
    let errores = propias.map(|propia| Almacen::restaurar(&propia, &ruta, AHORA).unwrap_err());
    let hijo = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hijo_que_mira"])
        .env("GETFACTURA_PRUEBA_MIRAR", &ruta)
        .output()
        .unwrap();
    assert!(hijo.status.success());
    assert!(junto_a(&ruta, "-wal").exists(), "le quitaron el -wal");
    for error in errores {
        let texto = para_la_persona(error);
        assert!(texto.contains("la base que ya estás usando"), "{texto}");
    }
}

/// Un hijo recién lanzado tiene, por un momento, una copia de todo lo abierto: también del candado.
/// Cerrar la base la deja libre igual.
#[cfg(unix)]
#[test]
fn se_reabre_al_tiro_aunque_se_lancen_programas() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (dir, ruta) = carpeta();
    drop(Almacen::abrir(&ruta).unwrap());
    let respaldo = dir.path().join("r.respaldo");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    // Este mismo, sin nada que correr: en el simulador del iPhone no hay otros.
    let programa = std::env::current_exe().unwrap();
    let sigue = AtomicBool::new(true);
    let fallas: Vec<_> = std::thread::scope(|hilos| {
        for _ in 0..2 {
            hilos.spawn(|| {
                while sigue.load(Ordering::Relaxed) {
                    let hijo = std::process::Command::new(&programa)
                        .args(["--exact", "ninguna"])
                        .output();
                    assert!(hijo.unwrap().status.success());
                }
            });
        }
        let fallas = (0..300)
            .filter_map(|n| {
                if n % 30 == 0 {
                    Almacen::restaurar(&respaldo, &ruta, 0).err()
                } else {
                    Almacen::abrir(&ruta).err()
                }
            })
            .collect();
        sigue.store(false, Ordering::Relaxed);
        fallas
    });
    assert_eq!(fallas, [], "{} de 300", fallas.len());
}
