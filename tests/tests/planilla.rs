//! Prueba 9 del contrato de la tanda B, contra el programa de verdad. Va sola en este archivo:
//! mide tiempo, y otras pruebas a la vez cargarían el equipo.
use std::time::{Duration, Instant};

use getfactura_pruebas::*;
use serde_json::json;

const TOPE: Duration = Duration::from_secs(2);

fn a_base64(bytes: &[u8]) -> String {
    const LETRAS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut texto = String::new();
    for tres in bytes.chunks(3) {
        let junto = (0..3).fold(0, |suma, i| {
            suma << 8 | usize::from(*tres.get(i).unwrap_or(&0))
        });
        for i in 0..4 {
            let letra = LETRAS[junto >> (18 - 6 * i) & 63];
            texto.push(if i <= tres.len() { letra.into() } else { '=' });
        }
    }
    texto
}

/// Quinientos borradores de diez ítems: lo más que se acepta.
fn grande() -> String {
    let mut texto = String::from("documento;rut;descripcion;cantidad;exento;fecha;notas;precio\n");
    for n in 0..5000 {
        let (documento, exento) = (n / 10, if n % 3 == 0 { "sí" } else { "" });
        texto += &format!(
            "V{documento};{};Artículo inventado número {n};1,5;{exento};;Nota {documento};{}.990\n",
            rut(20_000_000 + documento % 100),
            n % 90 + 1
        );
    }
    texto
}

#[test]
fn cinco_mil_filas_en_menos_de_dos_segundos() {
    let datos = tempdir().expect("datos");
    let programa = Programa::arrancar(datos.path());
    let ana = Persona::primera(programa.puerto, "ana");
    let creada = ana.crear("/empresas", "e", &empresa("76123456-0", "Ejemplo"));
    let e = format!("/empresas/{}", id(&creada.json(201)));
    for n in 0..100 {
        let cliente = ficha(&rut(20_000_000 + n), &format!("Cliente {n}"));
        ana.crear(&format!("{e}/clientes"), &n.to_string(), &cliente)
            .json(201);
    }
    let archivo = a_base64(grande().as_bytes());

    let cuerpo = json!({"archivo": archivo, "repetir": false});
    let inicio = Instant::now();
    let vista = ana.pedir("POST", &format!("{e}/planilla/revisar"), Some(&cuerpo));
    let revisar = inicio.elapsed();
    let vista = vista.json(200);
    assert_eq!(vista["errores"], json!([]));
    assert_eq!(
        (&vista["filas"], &vista["borradores"]),
        (&json!(5000), &json!(500))
    );

    let cuerpo = json!({"archivo": archivo, "huella": vista["huella"], "repetir": false});
    let inicio = Instant::now();
    let creada = ana.crear(&format!("{e}/planilla"), "p", &cuerpo);
    let crear = inicio.elapsed();
    let creada = creada.json(201);
    assert_eq!(creada["borradores"].as_array().expect("lista").len(), 500);
    println!("revisar {revisar:?}, crear {crear:?}");
    assert!(
        revisar < TOPE && crear < TOPE,
        "revisar {revisar:?}, crear {crear:?}"
    );
}
