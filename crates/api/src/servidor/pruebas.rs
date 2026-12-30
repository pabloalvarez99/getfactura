use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::routing::{get, post};
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;

const PUERTO: u16 = 7373;
const HOST: &str = "127.0.0.1:7373";
const ORIGEN: &str = "http://127.0.0.1:7373";

struct Base(Result<(), String>);

impl Salud for Base {
    fn revisar(&self) -> Result<(), String> {
        self.0.clone()
    }
}

struct Respuesta {
    estado: StatusCode,
    encabezados: HeaderMap,
    cuerpo: Vec<u8>,
}

impl Respuesta {
    fn texto(&self) -> &str {
        std::str::from_utf8(&self.cuerpo).expect("texto")
    }

    /// Exige el estado, el código y la forma exacta del error.
    #[track_caller]
    fn es_error(&self, estado: u16, codigo: &str) {
        assert_eq!(self.estado, estado, "{}", self.texto());
        assert_eq!(self.encabezados[header::CONTENT_TYPE], "application/json");
        let json: serde_json::Value = serde_json::from_slice(&self.cuerpo).expect("JSON");
        let mensaje = json["error"]["message"].as_str().expect("message");
        assert!(!mensaje.is_empty());
        assert_eq!(
            json,
            serde_json::json!({"error": {"code": codigo, "message": mensaje}})
        );
    }
}

/// Servidor con las rutas reales más dos que existen solo aquí.
async fn enviar_a(base: Base, peticion: Request<Body>) -> Respuesta {
    let mut rutas = rutas(Arc::new(base));
    rutas.push((
        "/prueba".to_string(),
        post(async |cuerpo: Bytes| cuerpo.len().to_string()),
    ));
    rutas.push(("/panico".to_string(), get(panico)));
    let respuesta = aplicacion(rutas, PUERTO)
        .oneshot(peticion)
        .await
        .expect("respuesta");
    let (partes, cuerpo) = respuesta.into_parts();
    let respuesta = Respuesta {
        estado: partes.status,
        encabezados: partes.headers,
        cuerpo: cuerpo.collect().await.expect("cuerpo").to_bytes().to_vec(),
    };
    tiene_encabezados_de_seguridad(&respuesta.encabezados);
    respuesta
}

async fn panico() -> &'static str {
    panic!("secreto en /home/alguien/getfactura.db")
}

async fn enviar(peticion: Request<Body>) -> Respuesta {
    enviar_a(Base(Ok(())), peticion).await
}

fn pedir(metodo: Method, ruta: &str, encabezados: &[(&str, &str)]) -> Request<Body> {
    let mut peticion = Request::builder().method(metodo).uri(ruta);
    for (nombre, valor) in encabezados {
        peticion = peticion.header(*nombre, *valor);
    }
    peticion.body(Body::empty()).expect("petición")
}

fn con_cuerpo(metodo: Method, largo: usize) -> Request<Body> {
    let mut peticion = pedir(metodo, "/prueba", &[("host", HOST), ("origin", ORIGEN)]);
    *peticion.body_mut() = Body::from(vec![b'a'; largo]);
    peticion
}

#[track_caller]
fn tiene_encabezados_de_seguridad(encabezados: &HeaderMap) {
    for (nombre, valor) in [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        (
            "content-security-policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
             connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
    ] {
        assert_eq!(
            encabezados.get(nombre).map(|v| v.as_bytes()),
            Some(valor.as_bytes()),
            "{nombre}"
        );
    }
    assert!(
        !encabezados
            .keys()
            .any(|nombre| nombre.as_str().starts_with("access-control"))
    );
}

#[tokio::test]
async fn health_con_base_buena() {
    let respuesta = enviar(pedir(Method::GET, "/health", &[("host", HOST)])).await;
    assert_eq!(respuesta.estado, 200);
    assert_eq!(
        respuesta.texto(),
        r#"{"estado":"ok","base":"ok","version":"0.1.0"}"#
    );
    assert_eq!(respuesta.encabezados[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn health_con_base_mala_no_cuenta_la_causa() {
    let base = Base(Err("disk I/O error en /home/alguien/getfactura.db".into()));
    let respuesta = enviar_a(base, pedir(Method::GET, "/health", &[("host", HOST)])).await;
    respuesta.es_error(503, "base_no_disponible");
    assert!(!respuesta.texto().contains("disk") && !respuesta.texto().contains("/home"));
}

#[tokio::test]
async fn host() {
    for bueno in [HOST, "localhost:7373"] {
        let respuesta = enviar(pedir(Method::GET, "/health", &[("host", bueno)])).await;
        assert_eq!(respuesta.estado, 200, "{bueno}");
    }
    for malos in [
        &[][..],
        &[("host", "ejemplo.invalid:7373")],
        &[("host", "127.0.0.1:7374")],
        &[("host", "127.0.0.1")],
        &[("host", "localhost")],
        &[("host", "localhost:7373.ejemplo.invalid")],
        &[("host", "localhost.:7373")],
        &[("host", "[::1]:7373")],
        &[("host", "")],
        &[("host", HOST), ("host", HOST)],
        &[("host", HOST), ("host", "ejemplo.invalid")],
    ] {
        for ruta in ["/health", "/", "/no-existe"] {
            enviar(pedir(Method::GET, ruta, malos))
                .await
                .es_error(403, "host_no_permitido");
        }
    }
}

#[tokio::test]
async fn origin() {
    for bueno in [ORIGEN, "http://localhost:7373"] {
        let encabezados = [("host", HOST), ("origin", bueno)];
        let respuesta = enviar(pedir(Method::GET, "/health", &encabezados)).await;
        assert_eq!(respuesta.estado, 200, "{bueno}");
    }
    for malos in [
        &["http://ejemplo.invalid"][..],
        &["null"],
        &[""],
        &["https://127.0.0.1:7373"],
        &["http://127.0.0.1:7374"],
        &["http://127.0.0.1"],
        &["http://127.0.0.1:7373/"],
        &["127.0.0.1:7373"],
        &[ORIGEN, ORIGEN],
        &[ORIGEN, "http://ejemplo.invalid"],
    ] {
        let mut encabezados = vec![("host", HOST)];
        encabezados.extend(malos.iter().map(|origen| ("origin", *origen)));
        for ruta in ["/health", "/no-existe"] {
            enviar(pedir(Method::GET, ruta, &encabezados))
                .await
                .es_error(403, "origen_no_permitido");
        }
    }
}

#[tokio::test]
async fn host_se_revisa_antes_que_origin() {
    let encabezados = [("host", "malo"), ("origin", "null")];
    enviar(pedir(Method::GET, "/health", &encabezados))
        .await
        .es_error(403, "host_no_permitido");
}

#[tokio::test]
async fn sin_origin_solo_pasa_get_o_bearer() {
    for metodo in [
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
        Method::OPTIONS,
    ] {
        for autorizacion in [None, Some("Basic abc"), Some("Bearer"), Some("Bearerabc")] {
            let mut encabezados = vec![("host", HOST)];
            encabezados.extend(autorizacion.map(|valor| ("authorization", valor)));
            enviar(pedir(metodo.clone(), "/prueba", &encabezados))
                .await
                .es_error(403, "origen_no_permitido");
        }
    }
    // La respuesta a HEAD no lleva cuerpo: basta el estado.
    let respuesta = enviar(pedir(Method::HEAD, "/health", &[("host", HOST)])).await;
    assert_eq!(respuesta.estado, 403);
    let con_origin = [("host", HOST), ("origin", ORIGEN)];
    let respuesta = enviar(pedir(Method::HEAD, "/health", &con_origin)).await;
    assert_eq!(respuesta.estado, 200);
    let con_bearer = [("host", HOST), ("authorization", "Bearer abc")];
    let respuesta = enviar(pedir(Method::POST, "/prueba", &con_bearer)).await;
    assert_eq!(respuesta.estado, 200);
    // Con Bearer, un Origin ajeno se rechaza igual.
    let ajeno = [
        ("host", HOST),
        ("authorization", "Bearer abc"),
        ("origin", "http://ejemplo.invalid"),
    ];
    enviar(pedir(Method::POST, "/prueba", &ajeno))
        .await
        .es_error(403, "origen_no_permitido");
}

#[tokio::test]
async fn entrar_sin_origin_lo_decide_la_ruta() {
    // La ruta llega en la ola 2: aquí importa que la petición no se corte antes.
    enviar(pedir(Method::POST, "/api/v1/sesion", &[("host", HOST)]))
        .await
        .es_error(404, "ruta_no_existe");
    for (metodo, ruta) in [
        (Method::DELETE, "/api/v1/sesion"),
        (Method::POST, "/api/v1/inicio"),
        (Method::POST, "/api/v1/sesion/"),
    ] {
        enviar(pedir(metodo, ruta, &[("host", HOST)]))
            .await
            .es_error(403, "origen_no_permitido");
    }
    let ajeno = [("host", HOST), ("origin", "http://ejemplo.invalid")];
    enviar(pedir(Method::POST, "/api/v1/sesion", &ajeno))
        .await
        .es_error(403, "origen_no_permitido");
}

#[tokio::test]
async fn ruta_y_metodo() {
    for ruta in [
        "/no-existe",
        "/api/v1/no-existe",
        "/health/",
        "/index.html",
        "/../Cargo.toml",
        "/ejemplos/",
        "/%2e%2e/main.rs",
    ] {
        let respuesta = enviar(pedir(Method::GET, ruta, &[("host", HOST)])).await;
        respuesta.es_error(404, "ruta_no_existe");
        assert_eq!(respuesta.encabezados[header::CACHE_CONTROL], "no-store");
    }
    for (metodo, ruta, permitidos) in [
        (Method::POST, "/health", "GET,HEAD"),
        (Method::DELETE, "/", "GET,HEAD"),
        (Method::OPTIONS, "/health", "GET,HEAD"),
        (Method::GET, "/prueba", "POST"),
        (Method::OPTIONS, "/prueba", "POST"),
    ] {
        let encabezados = [("host", HOST), ("origin", ORIGEN)];
        let respuesta = enviar(pedir(metodo, ruta, &encabezados)).await;
        respuesta.es_error(405, "metodo_no_permitido");
        assert_eq!(respuesta.encabezados[header::ALLOW], permitidos);
    }
}

#[tokio::test]
async fn tamano_del_cuerpo() {
    let respuesta = enviar(con_cuerpo(Method::POST, CUERPO_MAXIMO)).await;
    assert_eq!(respuesta.estado, 200);
    // La ruta recibe el cuerpo completo.
    assert_eq!(respuesta.texto(), CUERPO_MAXIMO.to_string());
    enviar(con_cuerpo(Method::POST, CUERPO_MAXIMO + 1))
        .await
        .es_error(413, "cuerpo_muy_grande");
    // Orden del contrato: el método va antes que el tamaño.
    enviar(con_cuerpo(Method::PUT, CUERPO_MAXIMO + 1))
        .await
        .es_error(405, "metodo_no_permitido");
}

#[tokio::test]
async fn un_panico_responde_error_interno() {
    let respuesta = enviar(pedir(Method::GET, "/panico", &[("host", HOST)])).await;
    respuesta.es_error(500, "error_interno");
    assert!(!respuesta.texto().contains("secreto"));
}

#[tokio::test]
async fn pantalla() {
    for (ruta, tipo, archivo) in [
        ("/", "text/html; charset=utf-8", "index.html"),
        ("/estilos.css", "text/css; charset=utf-8", "estilos.css"),
        ("/app.js", "text/javascript; charset=utf-8", "app.js"),
        ("/api.js", "text/javascript; charset=utf-8", "api.js"),
        (
            "/formato.js",
            "text/javascript; charset=utf-8",
            "formato.js",
        ),
        ("/icono.svg", "image/svg+xml", "icono.svg"),
    ] {
        let respuesta = enviar(pedir(Method::GET, ruta, &[("host", HOST)])).await;
        assert_eq!(respuesta.estado, 200, "{ruta}");
        assert_eq!(respuesta.encabezados[header::CONTENT_TYPE], tipo);
        let esperado = std::fs::read(format!("{}/ui/{archivo}", env!("CARGO_MANIFEST_DIR")));
        assert_eq!(respuesta.cuerpo, esperado.expect("archivo"), "{ruta}");
    }
}
