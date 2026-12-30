use std::path::Path;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use getfactura_domain::{Accion, Ficha, Rol};
use getfactura_storage::{ArchivoDeLlave, Repeticion, TipoSesion};
use http_body_util::BodyExt;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use super::acceso::{Permiso, hash_de_token};
use super::*;

mod documentos;
mod planillas;

const PUERTO: u16 = 7373;
const NADIE: &str = "00000000-0000-4000-8000-000000000000";
/// Año 2096.
const VENCE: i64 = 4_000_000_000;
const CLAVE: &str = "una clave larga";

struct Escena {
    _carpeta: TempDir,
    api: Api,
    empresa: String,
    ana: String,
}

/// Una empresa de Ana. Las cuentas llevan un hash de mentira: aquí se entra con el token,
/// que es el nombre de cada una.
fn escena() -> Escena {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let api = api_en(carpeta.path());
    escena_con(carpeta, api)
}

/// La misma, con `--prueba`.
fn escena_de_prueba() -> Escena {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let api = api_de_prueba_en(carpeta.path());
    escena_con(carpeta, api)
}

fn escena_con(carpeta: TempDir, api: Api) -> Escena {
    let base = &api.base;
    let ana = base.crear_primer_usuario("ana", "x", 1).expect("cuenta");
    let ficha = Ficha {
        identificador: "11111111-1".into(),
        nombre: "Panadería Ejemplo".into(),
        actividad: "Panadería".into(),
        direccion: "Calle Inventada 123".into(),
        localidad: "Ñuñoa".into(),
        correo: String::new(),
        telefono: String::new(),
    };
    let repeticion = |usuario: &str| Repeticion {
        usuario_id: usuario.into(),
        ruta: "/api/v1/empresas".into(),
        clave: "k".into(),
        cuerpo_hash: [0; 32],
    };
    let creada = base.crear_empresa("CL", &ficha, &repeticion(&ana.id), 1);
    let empresa = creada.expect("empresa").valor.id;
    let mut cuentas = vec![ana.clone()];
    for (nombre, rol) in [
        ("dora", Rol::Dueno),
        ("edu", Rol::Editor),
        ("lara", Rol::Lector),
        ("ajeno", Rol::Dueno),
    ] {
        let cuenta = base.agregar_miembro(&empresa, nombre, Some("x"), rol, 1);
        cuentas.push(cuenta.expect("miembro"));
    }
    // Ajeno tiene su propia empresa, pero ya no esta.
    let ajeno = &cuentas[4].id;
    base.quitar_miembro(&empresa, ajeno).expect("quitar");
    base.crear_empresa("CL", &ficha, &repeticion(ajeno), 1)
        .expect("empresa de ajeno");
    for cuenta in &cuentas {
        let hash = hash_de_token(&cuenta.nombre);
        base.crear_sesion(&cuenta.id, TipoSesion::Api, hash, 1, VENCE)
            .expect("sesión");
    }
    Escena {
        _carpeta: carpeta,
        api,
        empresa,
        ana: ana.id,
    }
}

fn api_en(carpeta: &Path) -> Api {
    let base = Almacen::abrir(&carpeta.join("getfactura.db")).expect("base");
    Api::nueva(Arc::new(base), false).expect("api")
}

fn api_de_prueba_en(carpeta: &Path) -> Api {
    let ruta = carpeta.join("getfactura-prueba.db");
    let llavero = ArchivoDeLlave::junto_a(&ruta).expect("llavero");
    let base = Almacen::abrir_prueba(&ruta, Box::new(llavero)).expect("base");
    Api::nueva(Arc::new(base), true).expect("api")
}

struct Respuesta {
    estado: StatusCode,
    galleta: Option<String>,
    encabezados: HeaderMap,
    bytes: Vec<u8>,
    cuerpo: Value,
}

impl Respuesta {
    #[track_caller]
    fn es_error(&self, estado: u16, codigo: &str) {
        assert_eq!(self.estado, estado, "{}", self.cuerpo);
        assert_eq!(self.cuerpo["error"]["code"], codigo);
    }
}

async fn enviar(
    api: &Api,
    metodo: Method,
    ruta: &str,
    encabezados: &[(&str, &str)],
    cuerpo: Option<Value>,
) -> Respuesta {
    let mut peticion = Request::builder()
        .method(metodo)
        .uri(format!("/api/v1{ruta}"))
        .header("host", "127.0.0.1:7373");
    for (nombre, valor) in encabezados {
        peticion = peticion.header(*nombre, *valor);
    }
    let cuerpo = match cuerpo {
        Some(json) => {
            peticion = peticion.header("content-type", "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let peticion = peticion.body(cuerpo).expect("petición");
    let servidor = crate::servidor::aplicacion(rutas(api).collect(), PUERTO);
    let (partes, cuerpo) = servidor
        .oneshot(peticion)
        .await
        .expect("respuesta")
        .into_parts();
    let bytes = cuerpo.collect().await.expect("cuerpo").to_bytes();
    // El único estado es «firmado»: nada salió de este equipo.
    let texto = String::from_utf8_lossy(&bytes).to_lowercase();
    for palabra in ["emitid", "enviad", "aceptad"] {
        assert!(!texto.contains(palabra), "{ruta}: {texto}");
    }
    let galleta = partes.headers.get("set-cookie");
    Respuesta {
        estado: partes.status,
        galleta: galleta.map(|valor| valor.to_str().expect("texto").to_string()),
        cuerpo: serde_json::from_slice(&bytes).unwrap_or_default(),
        encabezados: partes.headers,
        bytes: bytes.to_vec(),
    }
}

const ORIGEN: (&str, &str) = ("origin", "http://127.0.0.1:7373");

/// El contrato en `docs/contrato.md` y la tabla dicen lo mismo, ruta por ruta.
#[test]
fn la_tabla_es_la_del_contrato() {
    let contrato = include_str!("../../../../docs/contrato.md");
    let mut esperadas: Vec<_> = contrato
        .lines()
        .filter_map(|linea| {
            let partes: Vec<_> = linea.split('|').map(str::trim).collect();
            let [_, ruta, _, quien, _] = partes[..] else {
                return None;
            };
            let (metodo, camino) = ruta.trim_matches('`').split_once(" /")?;
            if camino == "health" {
                return None;
            }
            let camino = ["{c}", "{b}", "{u}"]
                .iter()
                .fold(format!("/{camino}"), |texto, id| texto.replace(id, "{id}"));
            let quien = quien.split(',').next().expect("quién");
            Some((metodo.to_string(), camino, quien.to_string()))
        })
        .collect();
    let mut reales = como_en_el_contrato(tabla());
    esperadas.sort();
    reales.sort();
    assert_eq!(reales, esperadas);
    assert_eq!(reales.len(), 22);
}

/// Método, camino y quién, de cada ruta.
fn como_en_el_contrato(rutas: Vec<Ruta>) -> Vec<(String, String, String)> {
    rutas
        .iter()
        .map(|ruta| {
            let quien = match ruta.permiso {
                Permiso::Libre => "libre",
                Permiso::Sesion => "sesión",
                Permiso::Empresa(Accion::Ver) => "miembro",
                Permiso::Empresa(Accion::Editar) => "`editor`+",
                Permiso::Empresa(Accion::Administrar) => "`dueno`",
            };
            (ruta.metodo.to_string(), ruta.camino.into(), quien.into())
        })
        .collect()
}

#[tokio::test]
async fn todas_las_rutas_revisan_sesion_empresa_y_rol() {
    revisar_accesos(&escena(), tabla()).await;
    revisar_accesos(&escena_de_prueba(), tabla_de_prueba()).await;
}

async fn revisar_accesos(escena: &Escena, rutas: Vec<Ruta>) {
    let Escena {
        api, empresa, ana, ..
    } = escena;
    for ruta in rutas {
        let en = |empresa: &str| ruta.camino.replace("{e}", empresa).replace("{id}", NADIE);
        let caso = format!("{} {}", ruta.metodo, ruta.camino);
        let pedir = async |quien: &str, camino: String| {
            let bearer = format!("Bearer {quien}");
            let encabezados = [("authorization", bearer.as_str())];
            enviar(api, ruta.metodo.clone(), &camino, &encabezados, None).await
        };
        let sin_sesion = enviar(api, ruta.metodo.clone(), &en(empresa), &[ORIGEN], None).await;
        let accion = match ruta.permiso {
            Permiso::Libre => {
                assert_ne!(sin_sesion.estado, 401, "{caso}");
                continue;
            }
            Permiso::Sesion => None,
            Permiso::Empresa(accion) => Some(accion),
        };
        println!("{caso}");
        sin_sesion.es_error(401, "sesion_requerida");
        pedir("inventado", en(empresa))
            .await
            .es_error(401, "sesion_requerida");
        let Some(accion) = accion else {
            // Una sesión para cada ruta: una de ellas la cierra.
            let hash = hash_de_token(&caso);
            api.base
                .crear_sesion(ana, TipoSesion::Api, hash, 1, VENCE)
                .expect("sesión");
            assert_ne!(pedir(&caso, en("")).await.estado, 401, "{caso}");
            continue;
        };
        assert!(ruta.camino.starts_with("/empresas/{e}"), "{caso}");
        let ajena = pedir("ajeno", en(empresa)).await;
        ajena.es_error(404, "no_encontrado");
        let inventada = pedir("ajeno", en(NADIE)).await;
        inventada.es_error(404, "no_encontrado");
        assert_eq!(ajena.cuerpo, inventada.cuerpo, "{caso}");
        for (quien, rol) in [
            ("dora", Rol::Dueno),
            ("edu", Rol::Editor),
            ("lara", Rol::Lector),
        ] {
            let respuesta = pedir(quien, en(empresa)).await;
            if rol.puede(accion) {
                let estado = respuesta.estado.as_u16();
                assert!(![401, 403].contains(&estado), "{caso} {quien}: {estado}");
            } else {
                respuesta.es_error(403, "rol_insuficiente");
            }
        }
    }
}

#[tokio::test]
async fn primer_uso_entrar_y_salir() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let api = &api_en(carpeta.path());
    let cuenta = |tipo: Option<&str>| {
        let mut cuenta = serde_json::json!({"usuario": "ana", "clave": CLAVE});
        if let Some(tipo) = tipo {
            cuenta["tipo"] = tipo.into();
        }
        Some(cuenta)
    };
    let inicio = enviar(api, Method::GET, "/inicio", &[], None).await;
    assert_eq!(inicio.cuerpo, serde_json::json!({"configurado": false}));
    enviar(api, Method::POST, "/sesion", &[ORIGEN], cuenta(None))
        .await
        .es_error(401, "credenciales_invalidas");

    let creada = enviar(api, Method::POST, "/inicio", &[ORIGEN], cuenta(None)).await;
    assert_eq!(creada.estado, 201);
    assert!(creada.cuerpo.get("token").is_none());
    let galleta = creada.galleta.expect("cookie");
    assert!(galleta.ends_with("; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200"));
    let galleta = galleta.split(';').next().expect("valor").to_string();
    enviar(api, Method::POST, "/inicio", &[ORIGEN], cuenta(None))
        .await
        .es_error(409, "ya_configurado");

    // Sin Origin solo entra otro sistema, aunque diga traer un token.
    let bearer = [("authorization", "Bearer x")];
    for encabezados in [&[][..], &bearer] {
        for tipo in [None, Some("pantalla")] {
            enviar(api, Method::POST, "/sesion", encabezados, cuenta(tipo))
                .await
                .es_error(403, "origen_no_permitido");
        }
    }
    enviar(
        api,
        Method::POST,
        "/sesion",
        &[ORIGEN],
        cuenta(Some("otro")),
    )
    .await
    .es_error(422, "datos_invalidos");
    let por_api = enviar(api, Method::POST, "/sesion", &[], cuenta(Some("api"))).await;
    assert_eq!(por_api.estado, 200);
    assert_eq!(por_api.galleta, None);
    let token = por_api.cuerpo["token"].as_str().expect("token");
    assert_eq!(token.len(), 64);

    // Cada token sirve solo por su vía, y Authorization manda sobre la cookie.
    let ver = async |encabezados: &[(&str, &str)]| {
        enviar(api, Method::GET, "/sesion", encabezados, None).await
    };
    let en_bearer = format!("Bearer {token}");
    let cruzado = format!("Bearer {}", &galleta["getfactura_sesion=".len()..]);
    let en_cookie = format!("getfactura_sesion={token}");
    assert_eq!(ver(&[("authorization", &en_bearer)]).await.estado, 200);
    let con_otras = format!("tema=claro; {galleta}");
    assert_eq!(ver(&[("cookie", &con_otras)]).await.estado, 200);
    for malos in [
        &[("authorization", cruzado.as_str())][..],
        &[("cookie", &en_cookie)],
        &[("cookie", &galleta), ("authorization", "Bearer malo")],
        &[("cookie", &galleta), ("authorization", "Basic abc")],
    ] {
        ver(malos).await.es_error(401, "sesion_requerida");
    }

    let salida = [ORIGEN, ("cookie", galleta.as_str())];
    let salir = enviar(api, Method::DELETE, "/sesion", &salida, None).await;
    assert_eq!(salir.estado, 204);
    assert!(salir.galleta.expect("cookie").contains("Max-Age=0"));
    ver(&[("cookie", &galleta)])
        .await
        .es_error(401, "sesion_requerida");
    assert_eq!(ver(&[("authorization", &en_bearer)]).await.estado, 200);
}

/// Muchos a la vez: pasan cinco intentos y el resto espera, exista o no la cuenta.
#[tokio::test(flavor = "multi_thread")]
async fn adivinar_a_la_vez_no_pasa_el_limite() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let api = api_en(carpeta.path());
    for usuario in ["ana", "fantasma"] {
        let intentos: Vec<_> = (0..12)
            .map(|_| {
                let api = api.clone();
                tokio::spawn(async move {
                    let mala = serde_json::json!({"usuario": usuario, "clave": "equivocada"});
                    enviar(&api, Method::POST, "/sesion", &[ORIGEN], Some(mala)).await
                })
            })
            .collect();
        let mut estados = Vec::new();
        for intento in intentos {
            estados.push(intento.await.expect("intento").estado.as_u16());
        }
        estados.sort_unstable();
        assert_eq!(estados[..5], [401; 5], "{usuario}");
        assert_eq!(estados[5..], [429; 7], "{usuario}");
    }
    // Un usuario con mala forma no puede existir: mismo error, sin contarlo.
    for _ in 0..7 {
        let mala = serde_json::json!({"usuario": "ñandú!", "clave": "x"});
        enviar(&api, Method::POST, "/sesion", &[ORIGEN], Some(mala))
            .await
            .es_error(401, "credenciales_invalidas");
    }
}

#[tokio::test]
async fn una_falla_de_la_base_no_cuenta_detalles() {
    use axum::response::IntoResponse;
    for error in [
        ErrorAlmacen::NoSePuede("arregla /home/ana/getfactura.db".into()),
        ErrorAlmacen::Interno("SELECT en /home/ana/getfactura.db".into()),
    ] {
        let respuesta = ErrorApi::from(error).into_response();
        assert_eq!(respuesta.status(), 500);
        let cuerpo = respuesta.into_body().collect().await.expect("cuerpo");
        let texto = String::from_utf8(cuerpo.to_bytes().to_vec()).expect("texto");
        assert!(
            texto.contains("error_interno") && !texto.contains("/home"),
            "{texto}"
        );
    }
}

#[tokio::test]
async fn la_repeticion_usa_la_ruta_y_el_cuerpo_recibidos() {
    let Escena { api, empresa, .. } = &escena();
    let cliente = |nombre: &str| {
        serde_json::json!({"identificador": "22222222-2", "nombre": nombre, "actividad": "",
            "direccion": "", "localidad": "", "correo": "", "telefono": ""})
    };
    let borrador = serde_json::json!({"cliente_id": null, "fecha": null, "notas": "",
        "descuento_global": null, "items": []});
    let crear = async |recurso: &str, cuerpo: Value| {
        let ruta = format!("/empresas/{empresa}/{recurso}");
        let encabezados = [("authorization", "Bearer edu"), ("idempotency-key", "k")];
        enviar(api, Method::POST, &ruta, &encabezados, Some(cuerpo)).await
    };
    let primero = crear("clientes", cliente("Uno")).await;
    assert_eq!(primero.estado, 201);
    let repetido = crear("clientes", cliente("Uno")).await;
    assert_eq!(repetido.estado, 201);
    assert_eq!(repetido.cuerpo, primero.cuerpo);
    crear("clientes", cliente("Dos"))
        .await
        .es_error(409, "clave_repetida_con_otro_cuerpo");
    // La misma clave en otra ruta es otra petición.
    assert_eq!(crear("borradores", borrador).await.estado, 201);
}

/// Una base de la app abierta con el programa: no hay cómo entrar.
#[tokio::test]
async fn la_cuenta_local_no_entra_por_la_api() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let api = &api_en(carpeta.path());
    api.base.cuenta_local(1).expect("cuenta");
    let pedir = async |ruta: &str, usuario: &str| {
        let cuerpo = serde_json::json!({"usuario": usuario, "clave": CLAVE});
        enviar(api, Method::POST, ruta, &[ORIGEN], Some(cuerpo)).await
    };
    let local = pedir("/sesion", "local").await;
    local.es_error(401, "credenciales_invalidas");
    assert_eq!(local.cuerpo, pedir("/sesion", "fantasma").await.cuerpo);
    pedir("/inicio", "ana")
        .await
        .es_error(409, "ya_configurado");
}
