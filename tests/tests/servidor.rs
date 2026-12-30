//! Ataques al servidor base: páginas ajenas, puertos, archivos de datos.
use getfactura_pruebas::*;
use rusqlite::Connection;
use std::fs;
use std::net::TcpListener;
use std::path::Path;
use tempfile::TempDir;

fn carpeta() -> TempDir {
    tempdir().expect("carpeta")
}

#[test]
fn solo_responde_a_su_propio_nombre() {
    let datos = carpeta();
    let programa = Programa::arrancar(datos.path());
    for ruta in ["/", "/health", "/api/v1/nada"] {
        for host in [
            Some("ejemplo.invalid:{puerto}"),
            Some("127.0.0.1.ejemplo.invalid:{puerto}"),
            Some("127.0.0.1"),
            Some("127.0.0.1:1"),
            Some("[::1]:{puerto}"),
            Some(""),
            None,
        ] {
            Peticion::nueva("GET", ruta)
                .host(host)
                .enviar(programa.puerto)
                .error(403, "host_no_permitido");
        }
    }
    Peticion::nueva("GET", "/health")
        .encabezado("Host", "ejemplo.invalid:{puerto}")
        .enviar(programa.puerto)
        .error(403, "host_no_permitido");
    for host in ["127.0.0.1:{puerto}", "localhost:{puerto}"] {
        let salud = Peticion::nueva("GET", "/health")
            .host(Some(host))
            .enviar(programa.puerto)
            .json(200);
        assert_eq!(salud["base"], "ok");
    }
}

#[test]
fn rechaza_origenes_ajenos_y_no_abre_cors() {
    let datos = carpeta();
    let programa = Programa::arrancar(datos.path());
    for origen in [
        "https://ejemplo.invalid",
        "http://ejemplo.invalid:{puerto}",
        "https://127.0.0.1:{puerto}",
        "http://127.0.0.1:1",
        "http://localhost",
        "http://127.0.0.1:{puerto}.ejemplo.invalid",
        "null",
        "",
    ] {
        Peticion::nueva("GET", "/health")
            .encabezado("Origin", origen)
            .enviar(programa.puerto)
            .error(403, "origen_no_permitido");
    }
    Peticion::nueva("GET", "/health")
        .origen_propio()
        .encabezado("Origin", "http://ejemplo.invalid")
        .enviar(programa.puerto)
        .error(403, "origen_no_permitido");
    let previa = Peticion::nueva("OPTIONS", "/health")
        .origen_propio()
        .encabezado("Access-Control-Request-Method", "PUT")
        .enviar(programa.puerto);
    previa.error(405, "metodo_no_permitido");
    assert!(previa.encabezado("allow").is_some());
}

#[test]
fn sirve_solo_los_archivos_de_la_pantalla() {
    let datos = carpeta();
    let programa = Programa::arrancar(datos.path());
    let ver = |ruta: &str| Peticion::nueva("GET", ruta).enviar(programa.puerto);
    for (ruta, tipo) in [
        ("/", "text/html"),
        ("/estilos.css", "text/css"),
        ("/app.js", "text/javascript"),
        ("/api.js", "text/javascript"),
        ("/formato.js", "text/javascript"),
        ("/icono.svg", "image/svg+xml"),
    ] {
        let respuesta = ver(ruta);
        assert_eq!(respuesta.estado, 200, "{ruta}");
        let recibido = respuesta.encabezado("content-type").expect("tipo");
        assert!(recibido.starts_with(tipo), "{ruta}: {recibido}");
    }
    for ruta in [
        "/ejemplos/",
        "/ejemplos/servidor.py",
        "/../Cargo.toml",
        "/%2e%2e/Cargo.toml",
        "/getfactura.db",
        "/api/v1/nada",
    ] {
        ver(ruta).error(404, "ruta_no_existe");
    }
}

#[test]
fn no_escucha_fuera_del_equipo() {
    for direccion in ["0.0.0.0", "::", "::1", "192.168.0.1", "localhost", ""] {
        let datos = carpeta();
        let salida = correr(
            datos.path(),
            &["--puerto", "0", "--direccion", direccion],
            "",
        );
        assert_eq!(salida.status.code(), Some(2), "{direccion}: {salida:?}");
        assert!(!salida.stderr.is_empty(), "no explica: {direccion}");
        assert!(salida.stdout.is_empty(), "anunció algo: {direccion}");
    }
}

#[test]
fn puerto_ocupado_se_explica() {
    let ocupado = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = ocupado.local_addr().expect("dirección").port().to_string();
    let salida = correr(carpeta().path(), &["--puerto", &puerto], "");
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let error = String::from_utf8_lossy(&salida.stderr).into_owned();
    assert!(error.contains(&puerto), "no nombra el puerto: {error}");
}

#[test]
fn dos_programas_no_comparten_la_base() {
    let datos = carpeta();
    let primero = Programa::arrancar(datos.path());
    let segundo = Programa::intentar(datos.path());
    assert!(segundo.is_err(), "abrió la misma base dos veces");
    Peticion::nueva("GET", "/health")
        .enviar(primero.puerto)
        .json(200);
    let (estado, _) = primero.cerrar();
    assert_eq!(estado.code(), Some(0));
    Programa::arrancar(datos.path());
}

/// Una base buena, cerrada, lista para maltratar.
fn base_nueva() -> TempDir {
    let datos = carpeta();
    let (estado, _) = Programa::arrancar(datos.path()).cerrar();
    assert_eq!(estado.code(), Some(0));
    datos
}

fn se_niega_sin_tocar(datos: &Path, archivos: &[&str]) {
    let leer = || -> Vec<_> {
        archivos
            .iter()
            .map(|a| fs::read(datos.join(a)).expect("leer"))
            .collect()
    };
    let antes = leer();
    let falla = Programa::intentar(datos)
        .err()
        .expect("abrió una base ajena");
    assert!(falla.starts_with("exit status: 1. "), "{falla}");
    assert!(!falla.contains("panicked"), "{falla}");
    assert!(antes == leer(), "cambió la base");
}

#[test]
fn base_del_futuro_queda_intacta() {
    let datos = base_nueva();
    let db = datos.path().join("getfactura.db");
    let conexion = Connection::open(&db).expect("abrir");
    conexion
        .pragma_update(None, "user_version", 999)
        .expect("versión");
    conexion.close().expect("cerrar");
    se_niega_sin_tocar(datos.path(), &["getfactura.db"]);
    for extra in ["getfactura.db-wal", "getfactura.db-shm"] {
        assert!(!datos.path().join(extra).exists(), "dejó {extra}");
    }
}

/// La versión nueva está solo en el `-wal`, como tras un corte de luz.
#[test]
fn base_del_futuro_con_cambios_pendientes_queda_intacta() {
    let datos = base_nueva();
    let db = datos.path().join("getfactura.db");
    let conexion = Connection::open(&db).expect("abrir");
    conexion
        .pragma_update(None, "wal_autocheckpoint", 0)
        .expect("sin volcar");
    conexion
        .pragma_update(None, "user_version", 999)
        .expect("versión");
    let copia = carpeta();
    for archivo in ["getfactura.db", "getfactura.db-wal"] {
        fs::copy(datos.path().join(archivo), copia.path().join(archivo)).expect("copiar");
    }
    se_niega_sin_tocar(copia.path(), &["getfactura.db", "getfactura.db-wal"]);
}

#[test]
fn archivo_ajeno_queda_intacto() {
    // Se parte de una base buena: si el programa no arranca nunca, esto debe fallar.
    let texto = base_nueva();
    fs::write(texto.path().join("getfactura.db"), "mis notas, no una base").expect("escribir");
    se_niega_sin_tocar(texto.path(), &["getfactura.db"]);

    let otra = base_nueva();
    fs::remove_file(otra.path().join("getfactura.db")).expect("quitar");
    let conexion = Connection::open(otra.path().join("getfactura.db")).expect("abrir");
    conexion
        .execute_batch("CREATE TABLE recetas (id INTEGER) STRICT; INSERT INTO recetas VALUES (1);")
        .expect("otra base");
    conexion.close().expect("cerrar");
    se_niega_sin_tocar(otra.path(), &["getfactura.db"]);
}

#[test]
fn base_cortada_no_se_da_por_buena() {
    let datos = base_nueva();
    let db = datos.path().join("getfactura.db");
    let entera = fs::read(&db).expect("leer");
    fs::write(&db, &entera[..4096]).expect("cortar");
    match Programa::intentar(datos.path()) {
        Err(falla) => assert!(!falla.contains("panicked"), "{falla}"),
        Ok(programa) => {
            Peticion::nueva("GET", "/health")
                .enviar(programa.puerto)
                .error(503, "base_no_disponible");
        }
    }
}

#[cfg(unix)]
#[test]
fn los_datos_son_solo_del_dueno() {
    use std::os::unix::fs::PermissionsExt;
    let raiz = carpeta();
    let datos = raiz.path().join("datos");
    let _programa = Programa::arrancar(&datos);
    let modo = |ruta: &Path| fs::metadata(ruta).expect("permisos").permissions().mode() & 0o777;
    assert_eq!(modo(&datos), 0o700);
    let mut vistos = 0;
    for archivo in fs::read_dir(&datos).expect("carpeta") {
        let ruta = archivo.expect("archivo").path();
        assert_eq!(modo(&ruta), 0o600, "{}", ruta.display());
        vistos += 1;
    }
    assert!(vistos >= 2, "faltan archivos por revisar");
}
