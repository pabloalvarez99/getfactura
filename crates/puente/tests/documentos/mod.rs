//! Los documentos de prueba por el puente, con un llavero que escribe el programa en C. Contrato
//! fiscal, sección 9 bis.
use std::fs;
use std::path::Path;
use std::process::Command;

use getfactura_motor::{OffsetDateTime, UtcOffset, a_base64};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{base_nueva, compilar, empresa, es_error, pedido, programa, terminar};

/// Tres horas menos que UTC, como Chile en verano.
const HUSO: &str = "XXX3";

/// Lo que llega de C, lo de la salida de errores, y que la llave no salga en ninguno.
fn correr(base: &Path, huso: &str, pasos: &[Value]) -> Vec<Value> {
    correr_en(programa(), base, huso, pasos)
}

fn correr_en(programa: &Path, base: &Path, huso: &str, pasos: &[Value]) -> Vec<Value> {
    let mut orden = Command::new(programa);
    orden.env("TZ", huso);
    let (respuestas, error) = terminar(orden, "prueba", base, pasos);
    if let Ok(llave) = fs::read(base.with_extension("db.llavero")) {
        let todo = format!("{}{error}", json!(respuestas));
        let hexa: String = llave.iter().map(|byte| format!("{byte:02x}")).collect();
        let lista = format!("{llave:?}");
        for forma in [&hexa, &hexa.to_uppercase(), &a_base64(&llave), &lista] {
            assert!(!todo.contains(forma), "salió la llave");
        }
    }
    respuestas
}

struct Escena {
    _carpeta: TempDir,
    base: std::path::PathBuf,
    empresa: Value,
    cliente: Value,
}

impl Escena {
    /// Una acción por cada una, todas con la misma base abierta.
    fn pedir(&self, acciones: &[(&str, Value)]) -> Vec<Value> {
        let mut pasos = vec![json!("abrir")];
        pasos.extend(acciones.iter().map(|(accion, datos)| {
            let mut datos = datos.clone();
            datos["empresa_id"] = self.empresa.clone();
            pedido(accion, datos)
        }));
        let respuestas = correr(&self.base, HUSO, &pasos);
        assert_eq!(respuestas.len(), acciones.len(), "{respuestas:?}");
        respuestas
    }

    fn uno(&self, accion: &str, datos: Value) -> Value {
        self.pedir(&[(accion, datos)]).remove(0)
    }

    fn bien(&self, accion: &str, datos: Value) -> Value {
        let mut respuesta = self.uno(accion, datos);
        assert!(respuesta["error"].is_null(), "{accion}: {respuesta}");
        respuesta["ok"].take()
    }

    fn emitir(&self, clave: &str, documento: &Value) -> Value {
        self.uno("emitir", json!({"documento": documento, "clave": clave}))
    }
}

const TIPOS: [u32; 6] = [33, 34, 39, 41, 56, 61];

/// Empresa y cliente, sin folios.
fn sin_folios() -> Escena {
    let (_carpeta, base) = base_nueva();
    let empezar = pedido("empezar", json!({"empresa": empresa(), "clave": "e"}));
    let guardar = super::guardar("", None);
    let respuestas = correr(&base, HUSO, &[json!("abrir"), guardar, empezar]);
    let empresa = respuestas[1]["ok"]["empresa"]["id"].clone();
    assert!(empresa.is_string(), "{respuestas:?}");
    let mut escena = Escena {
        _carpeta,
        base,
        empresa,
        cliente: Value::Null,
    };
    let cliente = json!({"identificador": "77654321-7", "nombre": "Señales Inventadas",
        "actividad": "Letreros", "direccion": "Pasaje Falso 45", "localidad": "Maipú",
        "correo": "", "telefono": ""});
    let creado = escena.bien("crear_cliente", json!({"cliente": cliente, "clave": "c"}));
    escena.cliente = creado["id"].clone();
    escena
}

fn preparar(escena: &Escena) {
    let mut acciones = vec![
        ("crear_certificado", json!({})),
        ("guardar_actividades", json!({"actividades": ["107100"]})),
    ];
    let folios = |tipo| json!({"pedido": {"tipo": tipo, "cuantos": 20}});
    acciones.extend(TIPOS.map(|tipo| ("pedir_folios", folios(tipo))));
    let hechos = escena.pedir(&acciones);
    assert_eq!(hechos[0], json!({"ok": {}}));
    assert_eq!(hechos[1], json!({"ok": {"actividades": ["107100"]}}));
    for hecho in &hechos[2..] {
        assert_eq!(hecho["ok"]["quedan"], 20, "{hecho}");
    }
}

/// El día en `HUSO`.
fn hoy() -> String {
    let huso = UtcOffset::from_hms(-3, 0, 0).expect("huso");
    OffsetDateTime::now_utc().to_offset(huso).date().to_string()
}

fn documento(tipo: u32, cliente: &Value, corrige: Option<&Value>) -> Value {
    let impuesto = if [34, 41].contains(&tipo) {
        "exento"
    } else {
        "iva"
    };
    let pago = [33, 34].contains(&tipo).then_some("contado");
    let corrige =
        corrige.map(|id| json!({"documento_id": id, "correccion": "anula", "razon": "Error"}));
    json!({"tipo": tipo, "fecha": hoy(), "cliente_id": cliente, "forma_de_pago": pago,
        "descuento_global": null, "borrador_id": null, "corrige": corrige,
        "items": [{"descripcion": "Pan", "cantidad": "1", "precio_unitario": "1190",
            "descuento": null, "impuesto": impuesto}]})
}

fn boleta() -> Value {
    documento(39, &Value::Null, None)
}

fn desde_base64(texto: &Value) -> Vec<u8> {
    let letras = texto.as_str().expect("base64").as_bytes();
    assert_eq!(letras.len() % 4, 0);
    let valor = |letra: u8| match letra {
        b'A'..=b'Z' => letra - b'A',
        b'a'..=b'z' => letra - b'a' + 26,
        b'0'..=b'9' => letra - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        otra => panic!("no es base64: {otra}"),
    };
    let mut bytes = Vec::new();
    for grupo in letras.chunks(4) {
        let utiles: Vec<u8> = grupo.iter().filter(|b| **b != b'=').copied().collect();
        let junto = utiles.iter().fold(0, |n, b| n << 6 | u32::from(valor(*b)));
        let junto = junto << (6 * (4 - utiles.len()));
        bytes.extend(&junto.to_be_bytes()[1..utiles.len()]);
    }
    bytes
}

/// Cada acción que existe solo en una base de prueba, con todos sus datos.
pub fn una_de_cada(empresa: &Value, documento: &Value) -> [(&'static str, Value); 11] {
    [
        ("folios", json!({})),
        (
            "pedir_folios",
            json!({"pedido": {"tipo": 33, "cuantos": 5}}),
        ),
        ("crear_certificado", json!({})),
        ("actividades", json!({})),
        ("guardar_actividades", json!({"actividades": ["107100"]})),
        ("emitir", json!({"documento": boleta(), "clave": "x"})),
        ("documentos", json!({"pagina": 1})),
        ("documento", json!({"documento_id": documento})),
        ("documento_xml", json!({"documento_id": documento})),
        (
            "documento_pdf",
            json!({"documento_id": documento, "hoja": "carta", "cedible": false}),
        ),
        (
            "reanudar",
            json!({"reanudacion": {"folios": [], "confirmar": true}}),
        ),
    ]
    .map(|(accion, mut datos)| {
        datos["empresa_id"] = empresa.clone();
        (accion, datos)
    })
}

/// Con un campo de menos, uno de más o de otro tipo no se hace nada. Y ninguna acción, buena o
/// mala, hace desaparecer un documento.
#[test]
fn cada_accion_pide_justo_sus_datos_y_no_borra() {
    let e = &sin_folios();
    preparar(e);
    let primero = e.emitir("1", &boleta())["ok"]["id"].clone();
    let acciones = una_de_cada(&e.empresa, &primero);
    let mut malos = Vec::new();
    for (accion, datos) in &acciones {
        let mut sobra = datos.clone();
        sobra["llave"] = json!("Rosa Secreta");
        malos.push(pedido(accion, sobra));
        for campo in datos.as_object().expect("datos").keys() {
            let mut falta = datos.clone();
            falta.as_object_mut().expect("datos").remove(campo);
            malos.push(pedido(accion, falta));
            let mut otro_tipo = datos.clone();
            otro_tipo[campo] = json!({});
            malos.push(pedido(accion, otro_tipo));
        }
    }
    let lista = pedido("documentos", json!({"empresa_id": e.empresa, "pagina": 1}));
    let mut pasos = vec![json!("abrir")];
    pasos.extend(malos.iter().cloned());
    for (accion, datos) in acciones {
        pasos.extend([pedido(accion, datos), lista.clone()]);
    }
    let respuestas = correr(&e.base, HUSO, &pasos);
    assert_eq!(respuestas.len(), pasos.len() - 1);
    let (de_malos, de_buenos) = respuestas.split_at(malos.len());
    for (respuesta, pedido) in de_malos.iter().zip(&malos) {
        println!("{pedido:.200}");
        es_error(respuesta, "datos_invalidos");
    }
    let mut cuantos = 1;
    for (n, vuelta) in de_buenos.chunks(2).enumerate() {
        // Sin pausa, reanudar es lo único que no se puede.
        assert_eq!(vuelta[0]["error"].is_null(), n != 10, "{}", vuelta[0]);
        let datos = vuelta[1]["ok"]["datos"].as_array().expect("datos");
        assert!(datos.iter().any(|documento| documento["id"] == primero));
        assert!(datos.len() >= cuantos, "desapareció un documento");
        cuantos = datos.len();
    }
    assert_eq!(cuantos, 2);
}

#[test]
fn los_seis_tipos_por_el_puente() {
    let e = &sin_folios();
    preparar(e);
    let cliente = &e.cliente;
    let factura = e.emitir("33", &documento(33, cliente, None))["ok"].clone();
    let credito = e.emitir("61", &documento(61, cliente, Some(&factura["id"])))["ok"].clone();
    let hechos = [
        factura.clone(),
        e.emitir("34", &documento(34, cliente, None))["ok"].clone(),
        e.emitir("39", &boleta())["ok"].clone(),
        e.emitir("41", &documento(41, &Value::Null, None))["ok"].clone(),
        e.emitir("56", &documento(56, cliente, Some(&credito["id"])))["ok"].clone(),
        credito,
    ];
    for (hecho, tipo) in hechos.iter().zip(TIPOS) {
        assert_eq!((&hecho["tipo"], &hecho["folio"]), (&json!(tipo), &json!(1)));
        assert_eq!(hecho["estado"], "firmado");
        let id = json!({"documento_id": hecho["id"]});
        let xml = e.bien("documento_xml", id.clone());
        assert_eq!(xml["nombre"], format!("documento-de-prueba-{tipo}-1.xml"));
        let xml = desde_base64(&xml["contenido"]);
        assert!(xml.starts_with(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>"));
        assert!(xml.trim_ascii_end().ends_with(b"</DTE>"));
        for hoja in ["carta", "80mm"] {
            let mut pide = id.clone();
            (pide["hoja"], pide["cedible"]) = (json!(hoja), json!(false));
            let pdf = e.bien("documento_pdf", pide);
            assert!(desde_base64(&pdf["contenido"]).starts_with(b"%PDF-"));
        }
    }
    // La misma clave: el mismo documento, o el aviso de que es otro pedido.
    assert_eq!(
        e.emitir("33", &documento(33, cliente, None))["ok"]["id"],
        factura["id"]
    );
    es_error(&e.emitir("33", &boleta()), "clave_repetida");

    let id = &factura["id"];
    let respuestas = e.pedir(&[
        ("documentos", json!({"pagina": 1})),
        ("documento", json!({"documento_id": id})),
        (
            "documento_pdf",
            json!({"documento_id": id, "hoja": "80mm", "cedible": true}),
        ),
        (
            "documento_pdf",
            json!({"documento_id": id, "hoja": "oficio", "cedible": false}),
        ),
        ("documento", json!({"documento_id": "x"})),
        ("documentos", json!({"pagina": 0})),
        ("folios", json!({})),
        ("actividades", json!({})),
        (
            "emitir",
            json!({"documento": boleta(), "clave": "x", "llave": "x"}),
        ),
    ]);
    assert_eq!(
        respuestas[0]["ok"]["datos"].as_array().map(Vec::len),
        Some(6)
    );
    assert_eq!(respuestas[1]["ok"]["anulado_por"]["tipo"], 61);
    assert_eq!(respuestas[1]["ok"]["anulado_por"]["anulada"], true);
    assert_eq!(
        respuestas[2]["ok"]["nombre"],
        "documento-de-prueba-33-1-cedible-80mm.pdf"
    );
    es_error(&respuestas[3], "consulta_invalida");
    es_error(&respuestas[4], "no_encontrado");
    es_error(&respuestas[5], "consulta_invalida");
    assert_eq!(respuestas[6]["ok"]["pausa"], Value::Null);
    assert_eq!(respuestas[7]["ok"]["actividades"], json!(["107100"]));
    es_error(&respuestas[8], "datos_invalidos");
}

/// Encima de lo que haya, como quien vuelve una carpeta de un respaldo.
fn copiar(de: &Path, a: &Path) {
    fs::create_dir_all(a).expect("carpeta");
    for archivo in fs::read_dir(de).expect("leer") {
        let archivo = archivo.expect("archivo");
        let destino = a.join(archivo.file_name());
        if archivo.path().is_dir() {
            copiar(&archivo.path(), &destino);
        } else {
            fs::copy(archivo.path(), destino).expect("copiar");
        }
    }
}

fn dichos(pausa: &Value) -> Vec<Value> {
    let conocidos = pausa["conocidos"].as_array().expect("conocidos").iter();
    let dicho = |c: &Value| json!({"rut": c["rut"], "tipo": c["tipo"], "folio": c["folio"]});
    conocidos.map(dicho).collect()
}

#[test]
fn una_copia_vieja_pausa_y_se_reanuda() {
    let e = &sin_folios();
    preparar(e);
    assert_eq!(e.emitir("1", &boleta())["ok"]["folio"], 1);
    let copia = tempfile::tempdir().expect("copia");
    copiar(e._carpeta.path(), copia.path());
    assert_eq!(e.emitir("2", &boleta())["ok"]["folio"], 2);
    copiar(copia.path(), e._carpeta.path());

    es_error(&e.emitir("2", &boleta()), "en_pausa");
    let pausa = e.bien("folios", json!({}))["pausa"].clone();
    let mut dichos = dichos(&pausa);
    assert_eq!(dichos.len(), 6);
    let reanudar = |folios: &[Value], confirmar: bool| {
        let datos = json!({"reanudacion": {"folios": folios, "confirmar": confirmar}});
        e.uno("reanudar", datos)
    };
    es_error(&reanudar(&dichos[1..], true), "folios_sin_responder");
    let boletas = dichos.iter_mut().find(|dicho| dicho["tipo"] == 39);
    boletas.expect("boletas")["folio"] = json!(2);
    let salto = json!([{"rut": "11111111-1", "tipo": 39, "nombre": "boleta", "desde": 2,
        "hasta": 2}]);
    let antes = reanudar(&dichos, false);
    assert_eq!(
        antes,
        json!({"ok": {"reanudado": false, "se_saltan": salto}})
    );
    es_error(&e.emitir("2", &boleta()), "en_pausa");
    assert_eq!(reanudar(&dichos, true)["ok"]["reanudado"], true);
    assert_eq!(e.emitir("2", &boleta())["ok"]["folio"], 3);
}

/// La copia es de antes de pedir folios: la base no sabe de quién son los que recuerda el equipo.
/// En la app no hay otra forma de salir, así que tiene que poder.
#[test]
fn una_copia_de_antes_de_los_folios_no_deja_la_app_pegada() {
    let e = &sin_folios();
    let antes = fs::read(&e.base).expect("leer");
    preparar(e);
    assert_eq!(e.emitir("1", &boleta())["ok"]["folio"], 1);
    fs::write(&e.base, antes).expect("volver");
    let pausa = e.bien("folios", json!({}))["pausa"].clone();
    let dichos = dichos(&pausa);
    assert!(
        dichos
            .iter()
            .any(|dicho| dicho["tipo"] == 39 && dicho["folio"] == 1),
        "{pausa}"
    );
    let datos = json!({"reanudacion": {"folios": dichos, "confirmar": true}});
    assert_eq!(e.uno("reanudar", datos)["ok"]["reanudado"], true);
    preparar(e);
    assert_eq!(e.emitir("1", &boleta())["ok"]["folio"], 2);
}

#[test]
fn si_el_llavero_falla_no_se_crea_otra_llave() {
    let e = &sin_folios();
    let certificado = pedido("crear_certificado", json!({"empresa_id": e.empresa}));
    let llavero = e.base.with_extension("db.llavero");
    let intentar = |pasos: &[&str]| {
        let mut pasos: Vec<Value> = pasos.iter().map(|paso| json!(paso)).collect();
        pasos.push(certificado.clone());
        correr(&e.base, HUSO, &pasos).remove(0)
    };
    // Sin ninguna todavía: no se pudo leer, o no se pudo guardar.
    es_error(&intentar(&["abrir", "no-lee"]), "llave_no_sirve");
    es_error(&intentar(&["abrir", "no-guarda"]), "llave_no_sirve");
    assert!(!llavero.exists());
    assert_eq!(intentar(&["abrir"]), json!({"ok": {}}));
    let llave = fs::read(&llavero).expect("llave");
    assert_eq!(llave.len(), 32);
    // Ya hay una y no se puede leer: ni otra llave ni un certificado con otra.
    es_error(&intentar(&["abrir", "no-lee"]), "llave_no_sirve");
    assert_eq!(fs::read(&llavero).expect("llave"), llave);
    assert_eq!(intentar(&["abrir"]), json!({"ok": {}}));
}

/// Dice «guardada» sin guardar, guarda otra, o dice «la encontré» sin escribirla: con esa llave no
/// se hace nada, y con un llavero bueno se parte de cero.
#[test]
fn al_llavero_no_se_le_cree() {
    for mentira in ["miente-al-guardar", "guarda-otra", "miente-al-leer"] {
        for accion in ["crear_certificado", "pedir_folios"] {
            println!("{mentira}, {accion}");
            let e = &sin_folios();
            let mut datos = json!({"empresa_id": e.empresa});
            if accion == "pedir_folios" {
                datos["pedido"] = json!({"tipo": 39, "cuantos": 5});
            }
            let pasos = [json!("abrir"), json!(mentira), pedido(accion, datos)];
            es_error(&correr(&e.base, HUSO, &pasos)[0], "llave_no_sirve");
            let llavero = e.base.with_extension("db.llavero");
            assert_eq!(llavero.exists(), mentira == "guarda-otra");
            let _ = fs::remove_file(llavero);
            preparar(e);
            assert_eq!(e.emitir("1", &boleta())["ok"]["folio"], 1);
        }
    }
}

#[test]
fn llaveros_y_rutas_nulos() {
    let (_carpeta, base) = base_nueva();
    // Con la memoria vigilada.
    let vigilar = ["-fsanitize=address", "-fno-omit-frame-pointer", "-g"];
    let vigilado = &compilar("prueba-vigilada", &vigilar);
    let respuestas = correr_en(vigilado, &base, HUSO, &[json!("nulos")]);
    assert_eq!(respuestas.len(), 5, "{respuestas:?}");
    for respuesta in &respuestas {
        es_error(respuesta, "json_invalido");
    }
    assert!(!base.exists());
    // Y una vez con un llavero bueno, que lee y guarda.
    let e = sin_folios();
    let certificado = pedido("crear_certificado", json!({"empresa_id": e.empresa}));
    let pasos = [json!("abrir"), certificado.clone(), certificado];
    let hechos = correr_en(vigilado, &e.base, HUSO, &pasos);
    assert_eq!(hechos, [json!({"ok": {}}), json!({"ok": {}})]);
}

#[test]
fn la_base_normal_y_la_de_prueba_no_se_cruzan() {
    let e = &sin_folios();
    let (_otra, normal) = base_nueva();
    let en = |base: &Path, pasos: &[Value]| correr(base, HUSO, pasos);
    assert_eq!(en(&normal, &[json!("abrir-normal")]), Vec::<Value>::new());
    for (base, paso, dice) in [
        (&e.base, "abrir-normal", "prueba"),
        (&normal, "abrir", "negocio"),
    ] {
        let antes = fs::read(base).expect("leer");
        let respuestas = en(base, &[json!(paso)]);
        es_error(&respuestas[0], "base_no_disponible");
        let mensaje = respuestas[0]["error"]["message"].as_str().expect("mensaje");
        assert!(mensaje.contains(dice), "{mensaje}");
        assert!(fs::read(base).expect("leer") == antes);
    }

    // En la normal ninguna acción nueva existe para la persona, aunque los datos estén bien.
    let empezar = pedido("empezar", json!({"empresa": empresa(), "clave": "e"}));
    let abrir = json!("abrir-normal");
    let hechos = en(&normal, &[abrir.clone(), super::guardar("", None), empezar]);
    let id = &hechos[1]["ok"]["empresa"]["id"];
    let mut pasos = vec![abrir];
    pasos.extend(
        una_de_cada(id, &json!(super::empresa::NADIE)).map(|(accion, datos)| pedido(accion, datos)),
    );
    let respuestas = en(&normal, &pasos);
    assert_eq!(respuestas.len(), 11);
    for respuesta in &respuestas {
        es_error(respuesta, "base_normal");
    }
}

/// El día y el aviso salen del huso del equipo, sin lanzar otro programa: en iPhone no se puede.
#[test]
fn el_huso_es_el_del_equipo() {
    let e = &sin_folios();
    preparar(e);
    let mut lejos = boleta();
    lejos["fecha"] = json!("2049-01-01");
    let datos = json!({"empresa_id": e.empresa, "documento": lejos, "clave": "h"});
    for (huso, dice) in [
        (HUSO, None),
        ("UTC0", Some("UTC+00:00")),
        ("XXX-14", Some("UTC+14:00")),
        ("XXX9:30", Some("UTC-09:30")),
    ] {
        let pasos = [json!("abrir"), pedido("emitir", datos.clone())];
        let respuesta = correr(&e.base, huso, &pasos).remove(0);
        es_error(&respuesta, "fecha");
        let mensaje = respuesta["error"]["message"].as_str().expect("mensaje");
        assert_eq!(
            mensaje.contains("Chile"),
            dice.is_some(),
            "{huso}: {mensaje}"
        );
        assert!(
            mensaje.contains(dice.unwrap_or_default()),
            "{huso}: {mensaje}"
        );
    }
}
