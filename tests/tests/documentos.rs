//! Los documentos de prueba, de punta a punta con el binario real: se hacen, se bajan, los revisan
//! programas ajenos, y ningún folio se repite después de un corte o de volver una copia vieja.
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use getfactura_pruebas::*;
use serde_json::{Value, json};
use tempfile::TempDir;

const RUT: &str = "11111111-1";
const NOMBRES: [(u32, &str); 6] = [
    (33, "factura"),
    (34, "factura exenta"),
    (39, "boleta"),
    (41, "boleta exenta"),
    (56, "nota de débito"),
    (61, "nota de crédito"),
];

fn lanzar(datos: &Path) -> Command {
    orden(datos, &["--prueba", "--puerto", "0"])
}

fn abrir(datos: &Path) -> Programa {
    Programa::lanzar(&mut lanzar(datos)).expect("arrancar")
}

struct Escena {
    datos: TempDir,
    programa: Programa,
    ana: Persona,
    empresa: String,
    cliente: Value,
}

/// Empresa, actividades, cliente, certificado y folios de los seis tipos.
fn escena() -> Escena {
    let datos = tempdir().expect("carpeta");
    let programa = abrir(datos.path());
    let ana = Persona::primera(programa.puerto, "ana");
    let creada = ana.crear("/empresas", "e", &empresa(RUT, "Panadería Inventada"));
    let empresa = format!("/empresas/{}", id(&creada.json(201)));
    let actividades = json!({"actividades": ["107100"]});
    ana.pedir("PUT", &format!("{empresa}/actividades"), Some(&actividades))
        .json(200);
    let cliente = ficha("77654321-7", "Señales Inventadas");
    let cliente = ana.crear(&format!("{empresa}/clientes"), "c", &cliente);
    let cliente = cliente.json(201)["id"].clone();
    let certificado = format!("{empresa}/certificado/prueba");
    assert_eq!(ana.pedir("POST", &certificado, None).estado, 204);
    for (tipo, _) in NOMBRES {
        let pedido = json!({"tipo": tipo, "cuantos": 300});
        ana.pedir("POST", &format!("{empresa}/folios/prueba"), Some(&pedido))
            .json(201);
    }
    Escena {
        datos,
        programa,
        ana,
        empresa,
        cliente,
    }
}

/// La fecha de hoy en este equipo, que es la de los folios.
fn hoy() -> String {
    let salida = Command::new("date").arg("+%F").output().expect("date");
    let texto = String::from_utf8(salida.stdout).expect("texto");
    texto.trim().to_owned()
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
    json!({"tipo": tipo, "fecha": hoy(), "cliente_id": cliente, "descuento_global": null,
        "forma_de_pago": pago, "borrador_id": null,
        "items": [{"descripcion": "Pan de «miga» & queso", "cantidad": "2",
            "precio_unitario": "1190", "descuento": null, "impuesto": impuesto}],
        "corrige": corrige})
}

fn boleta() -> Value {
    documento(39, &Value::Null, None)
}

impl Escena {
    fn hacer(&self, clave: &str, cuerpo: &Value) -> Respuesta {
        self.ana
            .crear(&format!("{}/documentos", self.empresa), clave, cuerpo)
    }

    fn cerrar(self) -> Cerrada {
        assert!(self.programa.cerrar().0.success());
        Cerrada {
            datos: self.datos,
            ana: self.ana,
            empresa: self.empresa,
            cliente: self.cliente,
        }
    }
}

struct Cerrada {
    datos: TempDir,
    ana: Persona,
    empresa: String,
    cliente: Value,
}

impl Cerrada {
    fn abrir(self) -> Escena {
        let programa = abrir(self.datos.path());
        self.con(programa)
    }

    fn con(self, programa: Programa) -> Escena {
        // La sesión sigue; el puerto es otro.
        let ana = Persona {
            puerto: programa.puerto,
            credencial: self.ana.credencial,
        };
        Escena {
            datos: self.datos,
            programa,
            ana,
            empresa: self.empresa,
            cliente: self.cliente,
        }
    }
}

fn correr_programa(programa: &str, opciones: &[&str]) -> String {
    let salida = Command::new(programa).args(opciones).output();
    let salida = salida.unwrap_or_else(|error| panic!("hace falta {programa}: {error}"));
    assert!(
        salida.status.success(),
        "{programa} {opciones:?}: {salida:?}"
    );
    String::from_utf8_lossy(&salida.stdout).into_owned()
}

/// Los archivos del SII no van en el repositorio: se bajan de su sitio y se comprueba su suma.
fn bajar_del_sii() {
    static UNA_VEZ: std::sync::Once = std::sync::Once::new();
    UNA_VEZ.call_once(|| {
        let guion = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../herramientas/bajar-sii.py");
        let salida = std::process::Command::new("python3")
            .arg("-I")
            .arg(guion)
            .status();
        assert!(
            salida.is_ok_and(|s| s.success()),
            "faltan los archivos del SII y no se pudieron bajar (lo de arriba dice por qué): esta prueba no pasa sin ellos"
        );
    });
}

/// xmllint con el esquema del SII, xmlsec1 con el certificado que trae, y la marca.
fn revisar_xml(tipo: u32, xml: &[u8]) {
    let carpeta = tempdir().expect("carpeta");
    let ruta = carpeta.path().join("documento.xml");
    fs::write(&ruta, xml).expect("escribir");
    let ruta = ruta.to_str().expect("ruta");
    bajar_del_sii();
    let raiz =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/fiscal/esquemas/dte/DTE_v10.xsd");
    let esquema = raiz.to_str().expect("ruta");
    // Una boleta sola no tiene esquema: solo existe dentro de su sobre.
    if [39, 41].contains(&tipo) {
        correr_programa("xmllint", &["--nonet", "--noout", ruta]);
    } else {
        correr_programa(
            "xmllint",
            &["--nonet", "--noout", "--schema", esquema, ruta],
        );
    }
    let plano: String = xml.iter().map(|b| char::from(*b)).collect();
    assert!(plano.contains("SIN VALIDEZ"), "falta la marca");
    let certificado = plano
        .split_once("<X509Certificate>")
        .and_then(|(_, resto)| resto.split_once("</X509Certificate>"))
        .expect("certificado")
        .0;
    let pem = carpeta.path().join("certificado.pem");
    let lineas: Vec<&str> = certificado.split_whitespace().collect();
    let lineas = lineas.join("\n");
    let texto = format!("-----BEGIN CERTIFICATE-----\n{lineas}\n-----END CERTIFICATE-----\n");
    fs::write(&pem, texto).expect("escribir");
    // `--lax-key-search` existe desde xmlsec 1.3, y ahí hace falta. La 1.2 no la conoce.
    let version = Command::new("xmlsec1").arg("--version").output();
    let vieja = version
        .expect("xmlsec1")
        .stdout
        .starts_with(b"xmlsec1 1.2.");
    let mut verificar = vec!["--verify"];
    if !vieja {
        verificar.push("--lax-key-search");
    }
    verificar.extend([
        "--pubkey-cert-pem",
        pem.to_str().expect("ruta"),
        "--id-attr:ID",
        "http://www.sii.cl/SiiDte:Documento",
        "--node-xpath",
        "//*[local-name()='DTE']/*[local-name()='Signature']",
    ]);
    correr_programa("xmlsec1", &[&verificar[..], &[ruta]].concat());
    // Y sí reclama si cambia un monto.
    let malo = plano.replacen("<MntTotal>", "<MntTotal>1", 1);
    fs::write(ruta, malo.chars().map(|c| c as u8).collect::<Vec<_>>()).expect("escribir");
    let salida = Command::new("xmlsec1").args(&verificar).arg(ruta).output();
    assert!(!salida.expect("xmlsec1").status.success());
}

#[test]
fn los_seis_tipos_de_punta_a_punta() {
    let e = escena();
    let cliente = &e.cliente;
    let factura = e.hacer("33", &documento(33, cliente, None)).json(201);
    let credito = documento(61, cliente, Some(&factura["id"]));
    let credito = e.hacer("61", &credito).json(201);
    let hechos = [
        factura,
        e.hacer("34", &documento(34, cliente, None)).json(201),
        e.hacer("39", &boleta()).json(201),
        e.hacer("41", &documento(41, &Value::Null, None)).json(201),
        e.hacer("56", &documento(56, cliente, Some(&credito["id"])))
            .json(201),
        credito,
    ];
    for (hecho, (tipo, nombre)) in hechos.iter().zip(NOMBRES) {
        assert_eq!(
            (&hecho["tipo"], &hecho["nombre"]),
            (&json!(tipo), &json!(nombre))
        );
        assert_eq!(
            (&hecho["folio"], &hecho["estado"]),
            (&json!(1), &json!("firmado"))
        );
        let camino = format!("{}/documentos/{}", e.empresa, id(hecho));
        let xml = e.ana.pedir("GET", &format!("{camino}/xml"), None);
        assert_eq!(xml.estado, 200);
        revisar_xml(tipo, &xml.cuerpo);
        for hoja in ["", "?hoja=80mm"] {
            let pdf = e.ana.pedir("GET", &format!("{camino}/pdf{hoja}"), None);
            assert_eq!(pdf.estado, 200);
            let archivo = e.datos.path().join("hoja.pdf");
            fs::write(&archivo, &pdf.cuerpo).expect("escribir");
            let texto = correr_programa("pdftotext", &[archivo.to_str().expect("ruta"), "-"]);
            assert!(texto.contains("DOCUMENTO DE PRUEBA"), "{texto}");
        }
    }
    // Con los mismos archivos y sin la opción, nada de esto existe.
    let empresa = e.empresa.clone();
    let cerrada = e.cerrar();
    let normal = Programa::arrancar(cerrada.datos.path());
    let bruno = Persona::primera(normal.puerto, "bruno");
    bruno
        .pedir("GET", &format!("{empresa}/documentos"), None)
        .error(404, "ruta_no_existe");
}

fn copiar(de: &Path, a: &Path) {
    let de = format!("{}/.", de.display());
    correr_programa("cp", &["-a", &de, a.to_str().expect("ruta")]);
}

fn reanudar(datos: &Path, respuestas: &str) -> (bool, String, String) {
    let salida = correr(datos, &["reanudar", "--prueba"], respuestas);
    let texto = |bytes| String::from_utf8(bytes).expect("texto");
    (
        salida.status.success(),
        texto(salida.stdout),
        texto(salida.stderr),
    )
}

/// Volver la carpeta entera a como estaba antes: se ve todo, se reanuda con la orden y sigue sin
/// repetir los folios que se usaron después de la copia.
#[test]
fn volver_una_copia_vieja_y_reanudar_con_la_orden() {
    let e = escena();
    e.hacer("1", &boleta()).json(201);
    let c = e.cerrar();
    let copia = tempdir().expect("copia");
    copiar(c.datos.path(), copia.path());

    // En marcha no se puede usar la orden, y sin pausa no hace falta.
    let (bien, _, error) = reanudar(c.datos.path(), "");
    assert!(
        !bien && error.contains("No hay nada que reanudar"),
        "{error}"
    );
    let e = c.abrir();
    let (bien, _, error) = reanudar(e.datos.path(), "");
    assert!(!bien && error.contains("Ciérralo"), "{error}");
    for folio in [2, 3] {
        assert_eq!(
            e.hacer(&format!("{folio}"), &boleta()).json(201)["folio"],
            folio
        );
    }

    let c = e.cerrar();
    copiar(copia.path(), c.datos.path());
    let e = c.abrir();
    let folios = e.ana.ver(&format!("{}/folios", e.empresa));
    assert_eq!(
        folios["pausa"]["conocidos"].as_array().map(Vec::len),
        Some(6)
    );
    e.hacer("2", &boleta()).error(409, "en_pausa");
    let vistos = e.ana.ver(&format!("{}/documentos", e.empresa));
    let camino = format!("{}/documentos/{}/pdf", e.empresa, id(&vistos["datos"][0]));
    assert_eq!(e.ana.pedir("GET", &camino, None).estado, 200);

    let c = e.cerrar();
    let datos = c.datos.path();
    let sin = correr(datos, &["reanudar"], "");
    assert!(
        String::from_utf8_lossy(&sin.stderr).contains("--prueba"),
        "{sin:?}"
    );
    // Lo que falta o no se confirma no cambia nada.
    for respuestas in [
        "",
        "0\n0\n3\n",
        "0\n0\n3\n0\n0\n0\n\n",
        "0\n0\n3\n0\n0\n0\n\nno\n",
    ] {
        let (bien, _, error) = reanudar(datos, respuestas);
        assert!(
            !bien && error.contains("No se cambió nada"),
            "{respuestas:?}: {error}"
        );
    }
    // Lo mal escrito se pregunta de nuevo; un tipo que no salió se puede agregar.
    let (bien, texto, error) = reanudar(datos, "\nx\n0\n0\n0\n3\n0\n0\n0\n\nsí\n");
    assert!(bien, "{error}");
    assert!(
        texto.contains("boleta del RUT 11111111-1: del 2 al 3"),
        "{texto}"
    );
    let e = c.abrir();
    let sigue = e.hacer("2", &boleta()).json(201);
    assert_eq!(sigue["folio"], 4, "repitió un folio ya usado");
}

/// Desde un respaldo, y por la ruta.
#[test]
fn recuperar_un_respaldo_y_reanudar_por_la_ruta() {
    let e = escena();
    e.hacer("1", &boleta()).json(201);
    let c = e.cerrar();
    let fuera = tempdir().expect("carpeta");
    let respaldo = fuera.path().join("copia.db");
    let respaldo = respaldo.to_str().expect("ruta");
    let hecho = correr(c.datos.path(), &["respaldar", respaldo, "--prueba"], "");
    assert!(hecho.status.success(), "{hecho:?}");
    let e = c.abrir();
    e.hacer("2", &boleta()).json(201);
    let c = e.cerrar();
    let hecho = correr(c.datos.path(), &["restaurar", respaldo, "--prueba"], "");
    assert!(hecho.status.success(), "{hecho:?}");

    let mut e = c.abrir();
    e.ana = Persona::entrar(e.programa.puerto, "ana");
    let conocidos = e.ana.ver(&format!("{}/folios", e.empresa))["pausa"]["conocidos"].clone();
    let dichos: Vec<Value> = conocidos
        .as_array()
        .expect("conocidos")
        .iter()
        .map(|c| json!({"rut": c["rut"], "tipo": c["tipo"], "folio": c["folio"]}))
        .collect();
    let reanudar = |cuerpo: Value| {
        let camino = format!("{}/emision/reanudar", e.empresa);
        e.ana.pedir("POST", &camino, Some(&cuerpo))
    };
    reanudar(json!({"folios": dichos[1..], "confirmar": true})).error(422, "folios_sin_responder");
    let hecho = reanudar(json!({"folios": dichos, "confirmar": true})).json(200);
    assert_eq!(hecho["reanudado"], true);
    // La base reemplazada quedó al lado y sabe del 2.
    assert_eq!(e.hacer("3", &boleta()).json(201)["folio"], 3);
}

/// SIGKILL a cualquier hora, con tres personas a la vez. Cada clave da siempre lo mismo que ya se
/// respondió, y al final no falta ni se repite un folio.
#[test]
fn cortes_en_cualquier_momento() {
    const CORTES: u64 = 25;
    let mut e = escena();
    let ruta = format!("{}/documentos", e.empresa);
    let mut hechos: Vec<(String, Option<Value>)> = Vec::new();
    for corte in 0..CORTES {
        let hilos: Vec<_> = (0..3)
            .map(|hilo| {
                let (ana, ruta) = (e.ana.clone(), ruta.clone());
                thread::spawn(move || {
                    let mut hechos = Vec::new();
                    for n in 0.. {
                        let clave = format!("{corte}-{hilo}-{n}");
                        let pedido = ana
                            .peticion("POST", &ruta, Some(&boleta()))
                            .encabezado("Idempotency-Key", &clave);
                        let hecho = pedido.intentar(ana.puerto).ok().map(|r| r.json(201));
                        let cortado = hecho.is_none();
                        hechos.push((clave, hecho));
                        if cortado {
                            break;
                        }
                    }
                    hechos
                })
            })
            .collect();
        // De 3 a 243 ms, sin orden.
        thread::sleep(Duration::from_millis(3 + corte * 97 % 241));
        let Escena {
            datos,
            programa,
            ana,
            empresa,
            cliente,
        } = e;
        programa.matar();
        for hilo in hilos {
            hechos.extend(hilo.join().expect("hilo"));
        }
        e = Cerrada {
            datos,
            ana,
            empresa,
            cliente,
        }
        .abrir();
        let folios = e.ana.ver(&format!("{}/folios", e.empresa));
        assert_eq!(
            folios["pausa"],
            Value::Null,
            "un corte no es una copia vieja"
        );
    }
    let mut folios = Vec::new();
    for (clave, antes) in &hechos {
        let ahora = e.hacer(clave, &boleta()).json(201);
        if let Some(antes) = antes {
            assert_eq!(&ahora, antes, "{clave}");
        }
        folios.push(ahora["folio"].as_u64().expect("folio"));
    }
    let respondidos = hechos.iter().filter(|(_, hecho)| hecho.is_some()).count();
    println!(
        "{CORTES} cortes, {} claves, {respondidos} respondidas",
        hechos.len()
    );
    assert!(respondidos > 20, "cortó siempre antes de la primera");
    folios.sort_unstable();
    let seguidos: Vec<u64> = (1..=hechos.len() as u64).collect();
    assert_eq!(folios, seguidos);
}

/// La hora sale del equipo sin lanzar `date`: uno que falte, mienta o no conteste no cambia nada.
#[test]
fn la_hora_no_depende_de_otro_programa() {
    use std::os::unix::fs::PermissionsExt;
    let e = escena();
    let primera = e.hacer("1", &boleta()).json(201);
    let e = e.cerrar();
    let programas = tempdir().expect("carpeta");
    let date = programas.path().join("date");
    let usado = programas.path().join("usado");
    let guion = format!("#!/bin/sh\n: > '{}'\nexit 1\n", usado.display());
    fs::write(&date, guion).expect("escribir");
    fs::set_permissions(&date, fs::Permissions::from_mode(0o700)).expect("permisos");
    let mut orden = lanzar(e.datos.path());
    let programa = Programa::lanzar(orden.env("PATH", programas.path())).expect("arrancar");
    let e = e.con(programa);
    let repetida = e.hacer("1", &boleta());
    assert_eq!(repetida.json(201)["id"], primera["id"]);
    assert_eq!(e.hacer("2", &boleta()).json(201)["folio"], 2);
    assert!(!usado.exists(), "se lanzó date");
}
