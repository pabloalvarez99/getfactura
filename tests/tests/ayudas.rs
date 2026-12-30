//! Las ayudas también se prueban: si mienten, los ataques salen verdes sin serlo.
use getfactura_pruebas::*;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::panic::catch_unwind;
use std::thread;

const BUENOS: &str = "X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";

/// Servidor de una sola respuesta. Devuelve lo que recibió.
fn doble(encabezados: &str, cuerpo: &str) -> (u16, thread::JoinHandle<String>) {
    let escucha = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = escucha.local_addr().expect("dirección").port();
    let respuesta = format!(
        "HTTP/1.1 422 X\r\n{encabezados}Content-Length: {}\r\n\r\n{cuerpo}",
        cuerpo.len()
    );
    let hilo = thread::spawn(move || {
        let (mut conexion, _) = escucha.accept().expect("conexión");
        let mut recibido = vec![];
        let mut trozo = [0; 1024];
        while !recibido.ends_with(b"{}") {
            let leidos = conexion.read(&mut trozo).expect("leer");
            assert!(leidos > 0, "se cortó antes del cuerpo");
            recibido.extend(&trozo[..leidos]);
        }
        conexion.write_all(respuesta.as_bytes()).expect("responder");
        String::from_utf8(recibido).expect("texto")
    });
    (puerto, hilo)
}

#[test]
fn manda_host_origen_y_cuerpo_y_lee_el_error() {
    let (puerto, hilo) = doble(
        BUENOS,
        r#"{"error":{"code":"nombre_invalido","message":"Falta el nombre."}}"#,
    );
    let respuesta = Persona::nadie(puerto).pedir("POST", "/empresas", Some(&json!({})));
    assert_eq!(respuesta.error(422, "nombre_invalido"), "Falta el nombre.");
    let recibido = hilo.join().expect("doble");
    assert!(recibido.starts_with("POST /api/v1/empresas HTTP/1.1\r\n"));
    assert!(recibido.contains(&format!("Host: 127.0.0.1:{puerto}\r\n")));
    assert!(recibido.contains(&format!("Origin: http://127.0.0.1:{puerto}\r\n")));
}

#[test]
fn una_respuesta_sin_defensas_o_con_cors_no_pasa() {
    let sin_csp = BUENOS.replace("Content-Security-Policy", "X-Otra");
    let con_cors = format!("{BUENOS}Access-Control-Allow-Origin: *\r\n");
    for encabezados in [String::new(), sin_csp, con_cors] {
        let (puerto, hilo) = doble(&encabezados, "{}");
        let intento =
            catch_unwind(|| Persona::nadie(puerto).pedir("POST", "/empresas", Some(&json!({}))));
        assert!(intento.is_err(), "dejó pasar: {encabezados}");
        hilo.join().expect("doble");
    }
}

#[test]
fn un_error_con_otra_forma_no_pasa() {
    for cuerpo in [
        r#"{"error":{"code":"x","message":"Hola","detalle":"y"}}"#,
        r#"{"error":{"code":"x","message":""}}"#,
        r#"{"error":{"code":"otro","message":"Hola"}}"#,
        r#"{"error":{"code":"x","message":"SQLITE_BUSY"}}"#,
        r#"{"error":"x"}"#,
    ] {
        let crudo = format!("HTTP/1.1 422 X\r\n\r\n{cuerpo}");
        let respuesta = Respuesta::leer(crudo.as_bytes()).expect("leer");
        assert!(
            catch_unwind(|| respuesta.error(422, "x")).is_err(),
            "dejó pasar: {cuerpo}"
        );
    }
}

#[test]
fn una_respuesta_cortada_no_pasa() {
    assert!(Respuesta::leer(b"HTTP/1.1 200 OK\r\n").is_err());
    assert!(Respuesta::leer(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc").is_err());
}

#[test]
fn sin_binario_dice_como_compilarlo() {
    let carpeta = tempdir().expect("carpeta");
    let prueba = carpeta.path().join("debug/deps/prueba-123");
    let falta = buscar_binario(&prueba).expect_err("no hay binario");
    assert!(
        falta.contains("cargo build --locked -p getfactura"),
        "{falta}"
    );

    let deps = carpeta.path().join("debug/deps");
    std::fs::create_dir_all(&deps).expect("carpetas");
    let programa = carpeta
        .path()
        .join("debug")
        .join(format!("getfactura{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&programa, "").expect("programa");
    assert_eq!(buscar_binario(&prueba), Ok(programa.clone()));
    // Donde la deja un Cargo más nuevo.
    let honda = carpeta
        .path()
        .join("debug/build/pruebas/1a2b/out/prueba-123");
    assert_eq!(buscar_binario(&honda), Ok(programa));
}

#[test]
fn lee_el_puerto_solo_de_la_frase_del_contrato() {
    assert_eq!(
        puerto_anunciado("Abre http://127.0.0.1:7373 en tu navegador"),
        Some(7373)
    );
    assert_eq!(
        puerto_anunciado("Abre http://0.0.0.0:7373 en tu navegador"),
        None
    );
}

#[test]
fn rut_calculado_a_mano() {
    // 6: 6×2 = 12, resto 1, 11 − 1 = 10 → K. 14: 4×2 + 1×3 = 11, resto 0 → 0.
    for (cuerpo, esperado) in [
        (1, "1-9"),
        (6, "6-K"),
        (14, "14-0"),
        (11111111, "11111111-1"),
        (22222222, "22222222-2"),
    ] {
        assert_eq!(rut(cuerpo), esperado);
    }
}
