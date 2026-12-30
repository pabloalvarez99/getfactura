//! Varios hilos emiten sin parar y el proceso se mata con SIGKILL en momentos al azar: ningún folio
//! se repite ni se pierde, y cada documento está entero.
//!
//! `GETFACTURA_EMISIONES` dice cuántas en total; por omisión, pocas. `herramientas/probar-folios.sh`
//! corre las mil, y la medida de cuánto demora cada una.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use getfactura_domain::{Ficha, Item};
use getfactura_fiscal::{FormaDePago, Tipo};
use getfactura_storage::{Almacen, ArchivoDeLlave, Emision, Repeticion};
use rusqlite::Connection;
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::macros::datetime;

const AHORA: OffsetDateTime = datetime!(2026-12-24 15:00 -3);
const HIJO: &str = "GETFACTURA_PRUEBA_FOLIOS";
const HILOS: u32 = 4;
const TIPOS: [Tipo; 2] = [Tipo::Boleta, Tipo::Factura];

fn cuantos(variable: &str, si_no: usize) -> usize {
    std::env::var(variable).map_or(si_no, |n| n.parse().unwrap())
}

fn abrir(ruta: &Path) -> Almacen {
    let llavero = ArchivoDeLlave::junto_a(ruta).unwrap();
    Almacen::abrir_prueba(ruta, Box::new(llavero)).unwrap()
}

fn ficha(rut: &str, nombre: &str) -> Ficha {
    Ficha {
        identificador: rut.into(),
        nombre: nombre.into(),
        actividad: "Panadería".into(),
        direccion: "Calle 1".into(),
        localidad: "Ñuñoa".into(),
        correo: String::new(),
        telefono: String::new(),
    }
}

/// Una base con una empresa y mil folios de cada tipo. Devuelve el id de la empresa.
fn preparar(ruta: &Path) -> String {
    let almacen = abrir(ruta);
    let ahora = AHORA.unix_timestamp();
    let repeticion = Repeticion {
        usuario_id: almacen.cuenta_local(ahora).unwrap().id,
        ruta: "/empresas".into(),
        clave: "e".into(),
        cuerpo_hash: [0; 32],
    };
    let ficha = ficha("76123456-0", "Panadería Inventada");
    let empresa = almacen.crear_empresa("CL", &ficha, &repeticion, ahora);
    let empresa = empresa.unwrap().valor.id;
    almacen.guardar_actividades(&empresa, &[475_201]).unwrap();
    for tipo in TIPOS {
        almacen.pedir_folios(&empresa, tipo, 1000, AHORA).unwrap();
    }
    empresa
}

/// Todo sale de `n`: basta la clave para saber cómo tiene que ser.
fn emision(n: u32, items: u32) -> Emision {
    let tipo = TIPOS[n as usize % 2];
    let factura = tipo == Tipo::Factura;
    let mut pedido_hash = [0; 32];
    pedido_hash[..4].copy_from_slice(&n.to_be_bytes());
    Emision {
        clave: format!("k{n}"),
        pedido_hash,
        borrador_id: None,
        tipo,
        fecha: AHORA.date(),
        receptor: factura.then(|| ficha("77654321-7", "Señales Inventadas")),
        forma_de_pago: factura.then_some(FormaDePago::Contado),
        items: (0..items)
            .map(|i| Item {
                descripcion: format!("Pan {n}-{i}"),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(1000 + n),
                descuento: None,
                impuesto: "iva".into(),
            })
            .collect(),
        descuento_global: None,
        corrige: None,
    }
}

fn huella(xml: &[u8]) -> String {
    let suma = Sha256::digest(xml);
    suma.iter().map(|b| format!("{b:02x}")).collect()
}

/// No es una prueba: es el proceso hijo. Sin la variable no hace nada.
#[test]
fn hijo_que_emite() {
    let Ok(ruta) = std::env::var(HIJO) else {
        return;
    };
    let empresa = std::env::var("GETFACTURA_EMPRESA").unwrap();
    // Las que quedaron sin respuesta van primero, con la misma clave.
    let pendientes: Vec<u32> = std::env::var("GETFACTURA_CLAVES")
        .unwrap()
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    let almacen = abrir(Path::new(&ruta));
    assert_eq!(almacen.pausa().unwrap(), None);
    let turno = AtomicU32::new(0);
    std::thread::scope(|hilos| {
        for _ in 0..HILOS {
            hilos.spawn(|| {
                while let Some(n) = pendientes.get(turno.fetch_add(1, Ordering::Relaxed) as usize) {
                    let hecho = almacen.emitir(&empresa, &emision(*n, 1), AHORA).unwrap();
                    let documento = hecho.valor;
                    let xml = almacen.documento_xml(&empresa, &documento.id).unwrap();
                    // Solo se avisa lo que ya se entregó.
                    let linea = format!("ok {n} {} {}\n", documento.folio, huella(&xml));
                    std::io::stdout().write_all(linea.as_bytes()).unwrap();
                }
            });
        }
    });
}

/// Lo que respondió el hijo: el folio y la huella de cada clave.
type Entregados = BTreeMap<u32, (u32, String)>;

fn anotar(entregados: &mut Entregados, linea: &str) {
    let Some((_, resto)) = linea.split_once("ok ") else {
        return;
    };
    let partes: Vec<&str> = resto.split(' ').collect();
    // El corte puede dejar la última línea a medias.
    let [n, folio, huella] = partes[..] else {
        return;
    };
    if huella.len() == 64 {
        let dicho = (folio.parse().unwrap(), huella.to_string());
        let antes = entregados.insert(n.parse().unwrap(), dicho.clone());
        assert!(antes.is_none_or(|antes| antes == dicho), "{linea}");
    }
}

#[test]
fn mil_emisiones_con_cortes_no_repiten_ni_pierden_folios() {
    let total = cuantos("GETFACTURA_EMISIONES", 150) as u32;
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("datos").join("getfactura.db");
    let empresa = preparar(&ruta);
    let mut azar = {
        let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let semilla = cuantos("GETFACTURA_SEMILLA", ahora.unwrap().as_nanos() as usize) as u64;
        println!("GETFACTURA_SEMILLA={semilla}");
        let mut estado = semilla | 1;
        move |hasta: u64| {
            estado ^= estado << 13;
            estado ^= estado >> 7;
            estado ^= estado << 17;
            estado % hasta
        }
    };
    let mut entregados = Entregados::new();
    let (mut cortes, mut sin_avisar, mut preparando) = (0, 0, 0);
    while entregados.len() < total as usize {
        let claves: Vec<String> = (0..total)
            .filter(|n| !entregados.contains_key(n))
            .map(|n| n.to_string())
            .collect();
        let mut hijo = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hijo_que_emite", "--nocapture"])
            .env(HIJO, &ruta)
            .env("GETFACTURA_EMPRESA", &empresa)
            .env("GETFACTURA_CLAVES", claves.join(" "))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lineas = BufReader::new(hijo.stdout.take().unwrap()).lines();
        // Unas cuantas, y después un rato al azar, para caer en cualquier parte de una emisión.
        let hasta = entregados.len() + 1 + azar(total as u64 / 12 + 2) as usize;
        for linea in lineas.by_ref().map_while(Result::ok) {
            anotar(&mut entregados, &linea);
            if entregados.len() >= hasta {
                break;
            }
        }
        if cortes % 5 == 0 {
            // Otro proceso respalda mientras tanto.
            let respaldo = dir.path().join(format!("r{cortes}.respaldo"));
            Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
        }
        std::thread::sleep(Duration::from_micros(azar(80_000)));
        hijo.kill().unwrap(); // SIGKILL
        hijo.wait().unwrap();
        for linea in lineas.map_while(Result::ok) {
            anotar(&mut entregados, &linea);
        }
        cortes += 1;
        // Se cortó entre las dos escrituras del testigo.
        let testigo = format!("{}.testigo/testigo", ruta.display());
        let testigo = std::fs::read_to_string(testigo).unwrap();
        preparando += usize::from(!testigo.contains("\nprepara -\n"));

        let almacen = abrir(&ruta);
        assert_eq!(almacen.pausa().unwrap(), None, "corte {cortes}");
        drop(almacen);
        let guardados = revisar(&ruta, &empresa, &entregados);
        // Los que quedaron en la base y nadie supo: su clave los trae de vuelta.
        sin_avisar += guardados - entregados.len();
    }
    assert_eq!(revisar(&ruta, &empresa, &entregados), total as usize);
    println!(
        "{total} emisiones, {cortes} cortes: {preparando} entre las dos escrituras del testigo, \
         {sin_avisar} con algo guardado que nadie alcanzó a saber"
    );
    assert!(cortes >= 5);
}

/// Los folios de cada tipo van del 1 en adelante sin huecos, y cada documento está entero.
fn revisar(ruta: &Path, empresa: &str, entregados: &Entregados) -> usize {
    let con = Connection::open(ruta).unwrap();
    let integridad: String = con
        .query_row("PRAGMA integrity_check", [], |f| f.get(0))
        .unwrap();
    assert_eq!(integridad, "ok");
    let mut guardados = 0;
    for tipo in TIPOS {
        let filas: Vec<(u32, String, Vec<u8>, i64)> = con
            .prepare(
                "SELECT folio, clave, xml, total FROM documentos
                 WHERE empresa_id = ?1 AND tipo = ?2 ORDER BY folio",
            )
            .unwrap()
            .query_map(rusqlite::params![empresa, tipo.codigo()], |f| {
                Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let folios: Vec<u32> = filas.iter().map(|f| f.0).collect();
        assert_eq!(folios, (1..=filas.len() as u32).collect::<Vec<_>>());
        let siguiente: u32 = con
            .query_row(
                "SELECT siguiente FROM cafs WHERE tipo = ?1",
                [tipo.codigo()],
                |f| f.get(0),
            )
            .unwrap();
        assert_eq!(siguiente as usize, filas.len() + 1);
        guardados += filas.len();
        for (folio, clave, xml, total) in filas {
            let n: u32 = clave[1..].parse().unwrap();
            if let Some((dicho, suma)) = entregados.get(&n) {
                assert_eq!((dicho, suma), (&folio, &huella(&xml)), "clave {n}");
            }
            let texto = String::from_utf8_lossy(&xml);
            for parte in [
                format!("<TipoDTE>{}</TipoDTE>", tipo.codigo()),
                format!("<Folio>{folio}</Folio>"),
                format!("<MntTotal>{total}</MntTotal>"),
                format!("Pan {n}-0"),
                "</TED>".into(),
                "</Signature>".into(),
            ] {
                assert!(texto.contains(&parte), "{n}: falta {parte}");
            }
            assert!(texto.ends_with("</DTE>\n"), "{n}");
        }
    }
    let perdidos: i64 = con
        .query_row("SELECT count(*) FROM folios_perdidos", [], |f| f.get(0))
        .unwrap();
    assert_eq!(perdidos, 0);
    for n in entregados.keys() {
        let esta = con
            .prepare("SELECT 1 FROM documentos WHERE clave = ?1")
            .unwrap()
            .exists([format!("k{n}")])
            .unwrap();
        assert!(esta, "se perdió la {n}, ya entregada");
    }
    guardados
}

/// Cuánto ocupa la base cada emisión, de punta a punta. Con `GETFACTURA_TOPE_MS` exige el tope del
/// contrato: vale solo compilado en release y en un disco de verdad.
#[test]
fn cuanto_demora_emitir() {
    let vueltas = cuantos("GETFACTURA_MEDIDAS", 10) as u32;
    let dir = tempfile::tempdir().unwrap();
    let ruta: PathBuf = dir.path().join("datos").join("getfactura.db");
    let empresa = preparar(&ruta);
    let almacen = abrir(&ruta);
    for items in [1, 60] {
        let mut tiempos: Vec<Duration> = (0..vueltas)
            .map(|n| {
                let pedido = emision(items * 10_000 + n, items);
                let antes = Instant::now();
                almacen.emitir(&empresa, &pedido, AHORA).unwrap();
                antes.elapsed()
            })
            .collect();
        tiempos.sort();
        let en = |parte: usize| tiempos[(tiempos.len() - 1) * parte / 100];
        println!(
            "emitir con {items} ítems, {vueltas} veces: mitad {:?}, 95 % {:?}, peor {:?}",
            en(50),
            en(95),
            en(100)
        );
        if let Ok(tope) = std::env::var("GETFACTURA_TOPE_MS") {
            let tope = Duration::from_millis(tope.parse().unwrap());
            assert!(en(95) < tope, "el 95 % debe bajar de {tope:?}");
        }
    }
}
