//! Respaldos buenos, y respaldos hechos para hacer daño.
use getfactura_pruebas::*;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::TempDir;

fn texto(ruta: &Path) -> &str {
    ruta.to_str().expect("ruta")
}

fn con_orden(datos: &Path, orden: &str, archivo: &Path) -> Output {
    correr(datos, &[orden, texto(archivo)], "")
}

/// Carpeta con una empresa «Antes» y un respaldo de ese momento.
fn preparar() -> (TempDir, TempDir, PathBuf, Persona) {
    let datos = tempdir().expect("carpeta");
    let fuera = tempdir().expect("carpeta");
    let respaldo = fuera.path().join("respaldo.db");
    let programa = Programa::arrancar(datos.path());
    let ana = Persona::primera(programa.puerto, "ana");
    ana.crear("/empresas", "1", &empresa("11111111-1", "Antes"))
        .json(201);
    // Con el programa abierto también respalda.
    let salida = con_orden(datos.path(), "respaldar", &respaldo);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    ana.crear("/empresas", "2", &empresa("22222222-2", "Después"))
        .json(201);
    // Restaurar con el programa abierto, no.
    let salida = con_orden(datos.path(), "restaurar", &respaldo);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let (estado, _) = programa.cerrar();
    assert_eq!(estado.code(), Some(0));
    (datos, fuera, respaldo, ana)
}

fn cuantas_empresas(datos: &Path, ana: &Persona) -> usize {
    let programa = Programa::arrancar(datos);
    let ana = Persona {
        puerto: programa.puerto,
        ..ana.clone()
    };
    let lista = ana.ver("/empresas");
    lista["datos"].as_array().expect("datos").len()
}

#[test]
fn respaldar_y_restaurar_vuelve_al_momento() {
    let (datos, _fuera, respaldo, ana) = preparar();
    assert_eq!(cuantas_empresas(datos.path(), &ana), 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = fs::metadata(&respaldo)
            .expect("permisos")
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o600);
    }
    // No pisa.
    let antes = fs::read(&respaldo).expect("leer");
    let salida = con_orden(datos.path(), "respaldar", &respaldo);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    assert!(
        antes == fs::read(&respaldo).expect("leer"),
        "pisó el respaldo"
    );

    let salida = con_orden(datos.path(), "restaurar", &respaldo);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    // La sesión estaba en el respaldo, y restaurar borra todas: hay que entrar de nuevo.
    let programa = Programa::arrancar(datos.path());
    let puerto = programa.puerto;
    Persona { puerto, ..ana }
        .pedir("GET", "/empresas", None)
        .error(401, "sesion_requerida");
    let lista = Persona::entrar(puerto, "ana").ver("/empresas");
    let empresas = lista["datos"].as_array().expect("datos");
    assert_eq!(empresas.len(), 1, "{lista}");
    assert_eq!(empresas[0]["nombre"], "Antes");
    drop(programa);
    let guardadas = fs::read_dir(datos.path())
        .expect("carpeta")
        .filter(|a| {
            let nombre = a.as_ref().expect("archivo").file_name();
            nombre
                .to_string_lossy()
                .starts_with("getfactura.db.antes-de-restaurar-")
        })
        .count();
    assert_eq!(guardadas, 1, "no guardó la base anterior");
}

#[test]
fn un_respaldo_malicioso_no_entra() {
    let (datos, fuera, respaldo, ana) = preparar();
    let base = datos.path().join("getfactura.db");
    let antes = fs::read(&base).expect("leer");
    let trampas = [
        (
            "trigger",
            "CREATE TRIGGER t AFTER INSERT ON sesiones BEGIN UPDATE miembros SET rol = 'dueno'; END;",
        ),
        ("vista", "CREATE VIEW v AS SELECT clave_hash FROM usuarios;"),
        ("tabla", "CREATE TABLE extra (id INTEGER) STRICT;"),
        ("índice", "CREATE INDEX extra ON clientes (nombre);"),
        ("versión", "PRAGMA user_version = 999;"),
        ("dueño del archivo", "PRAGMA application_id = 1;"),
        (
            "relación rota",
            "PRAGMA foreign_keys = OFF; DELETE FROM usuarios;",
        ),
    ];
    // Sin la huella: si no, sería ella la que nota cada trampa.
    let entero = fs::read(&respaldo).expect("leer");
    let sin_cola = &entero[..entero.len() - 48];
    let mut malos = vec![];
    for (n, (nombre, sql)) in trampas.iter().enumerate() {
        let copia = fuera.path().join(format!("malo-{n}.db"));
        fs::write(&copia, sin_cola).expect("copiar");
        let conexion = Connection::open(&copia).expect("abrir");
        conexion.execute_batch(sql).expect("trampa");
        conexion.close().expect("cerrar");
        malos.push((*nombre, copia));
    }
    let cortado = fuera.path().join("cortado.db");
    fs::write(&cortado, &entero[..entero.len() / 2]).expect("cortar");
    malos.push(("cortado", cortado));
    malos.push(("no existe", fuera.path().join("nada.db")));

    for (nombre, malo) in malos {
        let salida = con_orden(datos.path(), "restaurar", &malo);
        assert_eq!(salida.status.code(), Some(1), "{nombre}: {salida:?}");
        let error = String::from_utf8_lossy(&salida.stderr).into_owned();
        assert!(
            !error.is_empty() && !error.contains("panicked"),
            "{nombre}: {error}"
        );
        assert!(
            antes == fs::read(&base).expect("leer"),
            "{nombre}: tocó la base"
        );
    }
    assert_eq!(cuantas_empresas(datos.path(), &ana), 2);
}

const AVISO: &str =
    "Este respaldo no trae huella: no se puede asegurar que sus datos estén iguales";

#[test]
fn restaurar_avisa_si_no_trae_huella_y_rechaza_lo_danado() {
    let (_datos, fuera, respaldo, _ana) = preparar();
    let entero = fs::read(&respaldo).expect("leer");
    let mut danado = entero.clone();
    danado[entero.len() / 2] ^= 1;
    let casos = [
        ("entero.db", entero.clone(), 0, "Respaldo recuperado"),
        ("viejo.db", entero[..entero.len() - 48].to_vec(), 0, AVISO),
        (
            "danado.db",
            danado,
            1,
            "está dañado. Tus datos no cambiaron",
        ),
        ("copia.db.a-medias", entero, 1, "quedó a medias"),
    ];
    for (nombre, bytes, codigo, dice) in casos {
        let archivo = fuera.path().join(nombre);
        fs::write(&archivo, &bytes).expect("escribir");
        let limpio = tempdir().expect("carpeta");
        let salida = con_orden(limpio.path(), "restaurar", &archivo);
        let dicho = [salida.stdout, salida.stderr].concat();
        let dicho = String::from_utf8_lossy(&dicho);
        assert_eq!(salida.status.code(), Some(codigo), "{nombre}: {dicho}");
        assert!(dicho.contains(dice), "{nombre}: {dicho}");
        assert_eq!(dicho.contains(AVISO), nombre == "viejo.db", "{dicho}");
        assert!(fs::read(&archivo).expect("leer") == bytes, "{nombre}");
    }
}

#[test]
fn cambiar_la_clave_cierra_las_sesiones() {
    let (datos, _fuera, _respaldo, ana) = preparar();
    let nueva = "otra clave larga distinta";
    let salida = correr(
        datos.path(),
        &["cambiar-clave", "ana"],
        &format!("{nueva}\n"),
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let escrito = [salida.stdout, salida.stderr].concat();
    assert!(!String::from_utf8_lossy(&escrito).contains(nueva));

    let programa = Programa::arrancar(datos.path());
    let puerto = programa.puerto;
    Persona { puerto, ..ana }
        .pedir("GET", "/sesion", None)
        .error(401, "sesion_requerida");
    let entrar = |clave: &str| {
        let cuerpo = serde_json::json!({"usuario":"ana","clave":clave});
        Persona::nadie(puerto).pedir("POST", "/sesion", Some(&cuerpo))
    };
    entrar(CLAVE).error(401, "credenciales_invalidas");
    entrar(nueva).json(200);

    // Con el programa abierto se negaría antes de mirar el usuario.
    drop(programa);
    let nadie = correr(
        datos.path(),
        &["cambiar-clave", "fantasma"],
        &format!("{nueva}\n"),
    );
    assert_eq!(nadie.status.code(), Some(1));
    // Alguien pudo escribir su clave donde iba el usuario.
    let escrito = [nadie.stdout, nadie.stderr].concat();
    let escrito = String::from_utf8_lossy(&escrito);
    assert!(escrito.contains("no existe"), "{escrito}");
    assert!(!escrito.contains("fantasma"), "{escrito}");
}
