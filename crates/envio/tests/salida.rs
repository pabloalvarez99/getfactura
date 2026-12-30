//! Nada sale de este equipo, y siempre se sabe si pudo haber llegado.
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::Command;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use getfactura_envio::{Destino, Falla, Motivo, Pedido, pedir};

const PLAZO: Duration = Duration::from_secs(10);

fn mandar(destino: Destino, cuerpo: &[u8], plazo: Duration) -> Result<Vec<u8>, Falla> {
    let encabezados = [("Cookie", "TOKEN=inventado")];
    let pedido = Pedido {
        ruta: "/aqui",
        encabezados: &encabezados,
        cuerpo,
    };
    pedir(destino, &pedido, plazo).map(|cuerpo| cuerpo.to_vec())
}

/// Lee un pedido entero.
fn recibir(conexion: &mut TcpStream) -> String {
    let (mut leido, mut parte) = (Vec::new(), [0; 4096]);
    loop {
        let cuantos = conexion.read(&mut parte).expect("leer");
        assert!(cuantos > 0, "se cortó");
        leido.extend_from_slice(&parte[..cuantos]);
        let texto = String::from_utf8_lossy(&leido).into_owned();
        if let Some((inicio, cuerpo)) = texto.split_once("\r\n\r\n") {
            let largo = inicio.split("Content-Length: ").nth(1).expect("largo");
            let largo: usize = largo.lines().next().expect("línea").parse().expect("largo");
            if cuerpo.len() >= largo {
                return texto;
            }
        }
    }
}

/// Atiende una vez y devuelve lo que recibió.
fn atender(
    tarea: impl FnOnce(TcpStream, String) + Send + 'static,
) -> (Destino, JoinHandle<String>) {
    let oyente = TcpListener::bind("127.0.0.1:0").expect("abrir");
    let puerto = oyente.local_addr().expect("puerto").port();
    let hilo = thread::spawn(move || {
        let (mut conexion, _) = oyente.accept().expect("aceptar");
        let recibido = recibir(&mut conexion);
        tarea(conexion, recibido.clone());
        recibido
    });
    (Destino::v4(puerto), hilo)
}

fn responder(respuesta: &'static str) -> (Destino, JoinHandle<String>) {
    atender(move |mut conexion, _| {
        let _ = conexion.write_all(respuesta.as_bytes());
    })
}

/// Un lugar al que nadie debe llegar.
struct Trampa(TcpListener);

impl Trampa {
    fn nueva() -> Trampa {
        let oyente = TcpListener::bind("127.0.0.1:0").expect("abrir");
        oyente.set_nonblocking(true).expect("sin esperar");
        Trampa(oyente)
    }

    fn puerto(&self) -> u16 {
        self.0.local_addr().expect("puerto").port()
    }

    fn vacia(&self) {
        thread::sleep(Duration::from_millis(100));
        assert!(self.0.accept().is_err(), "alguien llegó");
    }
}

#[test]
fn manda_lo_justo_y_devuelve_el_cuerpo() {
    for respuesta in [
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nX: 1\r\n\r\nhola",
        "HTTP/1.0 200 OK\r\n\r\nhola",
    ] {
        let (destino, hilo) = responder(respuesta);
        assert_eq!(
            mandar(destino, b"cuerpo", PLAZO).expect("respuesta"),
            b"hola"
        );
        let esperado = format!(
            "POST /aqui HTTP/1.0\r\nHost: {destino}\r\nContent-Length: 6\r\nConnection: close\r\n\
             Cookie: TOKEN=inventado\r\n\r\ncuerpo"
        );
        assert_eq!(hilo.join().expect("servidor"), esperado);
    }
}

#[test]
fn tambien_por_ipv6() {
    let oyente = TcpListener::bind("[::1]:0").expect("abrir");
    let puerto = oyente.local_addr().expect("puerto").port();
    let hilo = thread::spawn(move || {
        let (mut conexion, _) = oyente.accept().expect("aceptar");
        recibir(&mut conexion);
        let _ = conexion.write_all(b"HTTP/1.0 200 OK\r\n\r\nhola");
    });
    let destino = Destino::v6(puerto);
    assert_eq!(destino.to_string(), format!("[::1]:{puerto}"));
    assert_eq!(mandar(destino, b"x", PLAZO).expect("respuesta"), b"hola");
    hilo.join().expect("servidor");
}

#[test]
fn una_redireccion_no_se_sigue() {
    for codigo in [301, 302, 303, 307, 308] {
        let trampa = Trampa::nueva();
        let lugar = format!("http://127.0.0.1:{}/otro", trampa.puerto());
        let (destino, hilo) = atender(move |mut conexion, _| {
            let respuesta =
                format!("HTTP/1.1 {codigo} Alla\r\nLocation: {lugar}\r\nContent-Length: 0\r\n\r\n");
            let _ = conexion.write_all(respuesta.as_bytes());
        });
        let falla = mandar(destino, b"x", PLAZO).expect_err("redirección");
        assert_eq!(falla.motivo, Motivo::Codigo(codigo));
        assert!(falla.salio);
        trampa.vacia();
        hilo.join().expect("servidor");
    }
}

/// Se corre a sí misma con las variables puestas: en este proceso no se pueden cambiar.
#[test]
fn las_variables_de_proxy_no_cambian_nada() {
    const PUERTO: &str = "GETFACTURA_PRUEBA_PUERTO";
    if let Ok(puerto) = std::env::var(PUERTO) {
        let destino = Destino::v4(puerto.parse().expect("puerto"));
        assert_eq!(mandar(destino, b"x", PLAZO).expect("respuesta"), b"directo");
        return;
    }
    let trampa = Trampa::nueva();
    let proxy = format!("http://127.0.0.1:{}", trampa.puerto());
    let (destino, hilo) = responder("HTTP/1.0 200 OK\r\n\r\ndirecto");
    let puerto = destino.to_string().replace("127.0.0.1:", "");
    let mut orden = Command::new(std::env::current_exe().expect("ruta"));
    orden.args(["--exact", "las_variables_de_proxy_no_cambian_nada"]);
    orden
        .env(PUERTO, puerto)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for nombre in [
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        orden.env(nombre, &proxy);
    }
    let salida = orden.output().expect("correr");
    assert!(
        salida.status.success(),
        "{}",
        String::from_utf8_lossy(&salida.stdout)
    );
    assert!(hilo.join().expect("servidor").starts_with("POST /aqui "));
    trampa.vacia();
}

#[test]
fn sin_nadie_que_escuche_no_salio_nada() {
    // El 1 no lo reparte el sistema: uno recién soltado lo puede recibir otra prueba.
    let falla = mandar(Destino::v4(1), b"x", PLAZO).expect_err("nadie");
    assert_eq!(
        falla,
        Falla {
            salio: false,
            motivo: Motivo::NoConecto
        }
    );
}

/// Después del cuerpo, cualquier falla es «pudo llegar».
#[test]
fn si_ya_salio_se_dice() {
    let cortes: [(&str, Motivo); 14] = [
        ("", Motivo::SeCorto),
        ("HTTP/1.1 200 OK\r\nContent-Le", Motivo::SeCorto),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhola",
            Motivo::SeCorto,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nhola",
            Motivo::NoSeEntiende,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Length: 4\r\n\r\nhola",
            Motivo::NoSeEntiende,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: -4\r\n\r\nhola",
            Motivo::NoSeEntiende,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\n\r\nhola",
            Motivo::NoSeEntiende,
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nhola\r\n0\r\n\r\n",
            Motivo::NoSeEntiende,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\nhola",
            Motivo::NoSeEntiende,
        ),
        ("HTTP/1.1 2000 OK\r\n\r\nhola", Motivo::NoSeEntiende),
        ("HTTP/2 200\r\n\r\nhola", Motivo::NoSeEntiende),
        ("hola, soy otra cosa\r\n\r\n", Motivo::NoSeEntiende),
        ("HTTP/1.1 500 Mal\r\n\r\nhola", Motivo::Codigo(500)),
        (
            "HTTP/1.1 100 Sigue\r\n\r\nHTTP/1.1 200 OK\r\n\r\nhola",
            Motivo::Codigo(100),
        ),
    ];
    for (respuesta, motivo) in cortes {
        let (destino, hilo) = responder(respuesta);
        let falla = mandar(destino, b"x", PLAZO).expect_err(respuesta);
        assert_eq!(
            falla,
            Falla {
                salio: true,
                motivo
            },
            "{respuesta}"
        );
        hilo.join().expect("servidor");
    }
}

/// El plazo es de todo junto: de a un byte por vez tampoco se alarga.
#[test]
fn el_plazo_se_cumple() {
    for gotea in [false, true] {
        let (destino, hilo) = atender(move |mut conexion, _| {
            for _ in 0..40 {
                thread::sleep(Duration::from_millis(50));
                if gotea && conexion.write_all(b"H").is_err() {
                    break;
                }
            }
        });
        let antes = Instant::now();
        let falla = mandar(destino, b"x", Duration::from_millis(300)).expect_err("plazo");
        assert_eq!(
            falla,
            Falla {
                salio: true,
                motivo: Motivo::NoContesto
            }
        );
        assert!(
            antes.elapsed() < Duration::from_secs(1),
            "{:?}",
            antes.elapsed()
        );
        hilo.join().expect("servidor");
    }
    let falla = mandar(Destino::v4(1), b"x", Duration::ZERO).expect_err("plazo");
    assert!(!falla.salio);
}

/// No se lee entera, ni se queda esperando a que termine.
#[test]
fn una_respuesta_enorme_se_deja() {
    let (destino, hilo) = atender(|mut conexion, _| {
        let _ = conexion.write_all(b"HTTP/1.0 200 OK\r\n\r\n");
        while conexion.write_all(&[b'x'; 65536]).is_ok() {}
        let _ = conexion.shutdown(Shutdown::Both);
    });
    let falla = mandar(destino, b"x", PLAZO).expect_err("enorme");
    assert_eq!(
        falla,
        Falla {
            salio: true,
            motivo: Motivo::NoSeEntiende
        }
    );
    hilo.join().expect("servidor");
}

#[test]
fn un_encabezado_mal_escrito_no_se_entiende() {
    for linea in [
        "Content-Length: +4",
        "Content-Length:",
        "Content-Length: 4 4",
        "Content-Length : 4",
        " Content-Length: 4",
        ": 4",
        "Conte\u{f1}t: 4",
    ] {
        let (destino, hilo) = atender(move |mut conexion, _| {
            let texto = format!("HTTP/1.1 200 OK\r\n{linea}\r\n\r\nhola");
            let _ = conexion.write_all(texto.as_bytes());
        });
        let falla = mandar(destino, b"x", PLAZO).expect_err(linea);
        assert_eq!(falla.motivo, Motivo::NoSeEntiende, "{linea}");
        hilo.join().expect("servidor");
    }
}
