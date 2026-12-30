//! Las rutas de una planilla y el tope del archivo.
use getfactura_motor::a_base64;
use serde_json::json;

use super::*;
use crate::servidor::{CUERPO_MAXIMO, PLANILLA_MAXIMA};

#[tokio::test]
async fn son_las_del_contrato_y_revisan_el_rol() {
    let contrato = include_str!("../../../../../docs/contrato-planillas.md");
    let mut faltan = Vec::new();
    for (metodo, camino, quien) in como_en_el_contrato(tabla_de_planillas()) {
        assert_eq!(quien, "`editor`+", "{camino}");
        let ruta = camino.replace("{id}", "{p}");
        if !contrato.contains(&format!("`{metodo} {ruta}`")) {
            faltan.push(camino);
        }
    }
    assert!(faltan.is_empty(), "no están en el contrato: {faltan:?}");
    revisar_accesos(&escena(), tabla_de_planillas()).await;
}

async fn pedir(api: &Api, ruta: &str, clave: &str, cuerpo: Option<Value>) -> Respuesta {
    let encabezados = [("authorization", "Bearer edu"), ("idempotency-key", clave)];
    enviar(api, Method::POST, ruta, &encabezados, cuerpo).await
}

/// Quinientos borradores de diez ítems: lo más que se acepta.
fn grande() -> String {
    let mut texto = String::from("documento;rut;descripcion;cantidad;exento;fecha;notas;precio\n");
    for n in 0..5000 {
        let (documento, exento) = (n / 10, if n % 3 == 0 { "sí" } else { "" });
        let rut = ["22222222-2", "33333333-3"][documento % 2];
        texto += &format!(
            "V{documento};{rut};Artículo inventado número {n};1,5;{exento};24-12-2026;Nota {documento};{}.990\n",
            n % 90 + 1
        );
    }
    texto
}

/// Lo más grande, por la API. Cuánto demora se mide en `tests/tests/planilla.rs`.
#[tokio::test]
async fn cinco_mil_filas_de_punta_a_punta() {
    let Escena { api, empresa, .. } = &escena();
    for rut in ["22222222-2", "33333333-3"] {
        let ficha = json!({"identificador": rut, "nombre": "Cliente", "actividad": "",
            "direccion": "", "localidad": "", "correo": "", "telefono": ""});
        let ruta = format!("/empresas/{empresa}/clientes");
        assert_eq!(pedir(api, &ruta, rut, Some(ficha)).await.estado, 201);
    }
    let ruta = format!("/empresas/{empresa}/planilla");
    let archivo = a_base64(grande().as_bytes());
    let cuerpo = json!({"archivo": archivo, "repetir": false});
    let vista = pedir(api, &format!("{ruta}/revisar"), "0", Some(cuerpo)).await;
    assert_eq!(vista.estado, 200, "{}", vista.cuerpo);
    let vista = vista.cuerpo;
    assert_eq!(vista["errores"], json!([]));
    assert_eq!(
        (&vista["filas"], &vista["borradores"]),
        (&json!(5000), &json!(500))
    );
    let cuerpo = json!({"archivo": archivo, "huella": vista["huella"], "repetir": false});
    let creada = pedir(api, &ruta, "1", Some(cuerpo.clone())).await;
    assert_eq!(creada.estado, 201, "{}", creada.cuerpo);
    let borradores = creada.cuerpo["borradores"].as_array().expect("lista");
    assert_eq!(borradores.len(), 500);

    let otra_vez = pedir(api, &ruta, "1", Some(cuerpo)).await;
    assert_eq!(otra_vez.estado, 201);
    assert_eq!(otra_vez.encabezados["idempotency-replayed"], "true");
    assert_eq!(otra_vez.cuerpo, creada.cuerpo);
    let planilla = creada.cuerpo["planilla_id"].as_str().expect("planilla");
    let ruta = format!("/empresas/{empresa}/planillas/{planilla}/descartar");
    let hecho = pedir(api, &ruta, "2", None).await;
    assert_eq!(
        (hecho.estado.as_u16(), hecho.cuerpo),
        (200, json!({"descartados": 500, "dejados": 0}))
    );
}

/// Un cuerpo de ese largo exacto.
fn de_largo(largo: usize) -> Value {
    let vacio = json!({"archivo": "", "repetir": false}).to_string().len();
    json!({"archivo": "A".repeat(largo - vacio), "repetir": false})
}

#[tokio::test]
async fn solo_esas_dos_rutas_aceptan_mas() {
    let Escena { api, empresa, .. } = &escena();
    let en = |que: &str| format!("/empresas/{empresa}/{que}");
    for que in ["planilla/revisar", "planilla"] {
        let cabe = pedir(api, &en(que), "1", Some(de_largo(PLANILLA_MAXIMA))).await;
        assert_ne!(cabe.estado, 413, "{que}");
        let no_cabe = pedir(api, &en(que), "1", Some(de_largo(PLANILLA_MAXIMA + 1))).await;
        no_cabe.es_error(413, "cuerpo_muy_grande");
        let mensaje = no_cabe.cuerpo["error"]["message"]
            .as_str()
            .expect("mensaje");
        assert!(mensaje.contains("2 MB"), "{mensaje}");
    }
    for que in ["borradores", "clientes", "calculo", "planillas/x/descartar"] {
        let no_cabe = pedir(api, &en(que), "1", Some(de_largo(CUERPO_MAXIMO + 1))).await;
        no_cabe.es_error(413, "cuerpo_muy_grande");
        let mensaje = no_cabe.cuerpo["error"]["message"]
            .as_str()
            .expect("mensaje");
        assert!(mensaje.contains("256 KiB"), "{mensaje}");
    }
    // Un archivo justo de 2 MB cabe y se lee; con un byte más, lo dice la revisión.
    for (largo, dice) in [(2 << 20, false), ((2 << 20) + 1, true)] {
        let cuerpo = json!({"archivo": a_base64(&vec![b'a'; largo]), "repetir": false});
        let vista = pedir(api, &en("planilla/revisar"), "1", Some(cuerpo)).await;
        assert_eq!(vista.estado, 200);
        let texto = vista.cuerpo["errores"][0]["mensaje"]
            .as_str()
            .expect("error");
        assert_eq!(texto.contains("2 MB"), dice, "{texto}");
    }
}

#[tokio::test]
async fn los_errores_llevan_su_numero_y_el_ejemplo_se_baja() {
    let Escena { api, empresa, .. } = &escena();
    let ruta = format!("/empresas/{empresa}/planilla");
    let bearer = [("authorization", "Bearer edu")];
    let ejemplo = enviar(api, Method::GET, &format!("{ruta}/ejemplo"), &bearer, None).await;
    assert_eq!(ejemplo.estado, 200);
    assert_eq!(
        ejemplo.encabezados["content-type"],
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        ejemplo.encabezados["content-disposition"],
        "attachment; filename=\"planilla-de-ejemplo.csv\""
    );
    assert!(ejemplo.bytes.starts_with("\u{feff}documento;".as_bytes()));

    assert_eq!(ejemplo.encabezados["rut-inventados"], "true");

    // Sus clientes no existen todavía: lo dice cada fila, y crear se detiene.
    let cuerpo = |archivo: &[u8]| json!({"archivo": a_base64(archivo), "huella": "0".repeat(64), "repetir": false});
    let creada = pedir(api, &ruta, "1", Some(cuerpo(&ejemplo.bytes))).await;
    creada.es_error(422, "planilla_invalida");
    for rut in ["11111111-1", "22222222-2"] {
        let ficha = json!({"identificador": rut, "nombre": "Cliente", "actividad": "",
            "direccion": "", "localidad": "", "correo": "", "telefono": ""});
        pedir(
            api,
            &format!("/empresas/{empresa}/clientes"),
            rut,
            Some(ficha),
        )
        .await;
    }
    let creada = pedir(api, &ruta, "1", Some(cuerpo(&ejemplo.bytes))).await;
    creada.es_error(409, "planilla_cambio");
    let ejemplo = enviar(api, Method::GET, &format!("{ruta}/ejemplo"), &bearer, None).await;
    assert!(!ejemplo.encabezados.contains_key("rut-inventados"));
}
