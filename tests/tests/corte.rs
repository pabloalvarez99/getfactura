//! Cortes a mitad de guardar, contra el programa real.
//!
//! `matar_el_programa` usa SIGKILL: se pierde el programa, no el sistema. `corte_de_luz` anota
//! cada escritura del programa y arma lo que quedaría en el disco sin lo no asentado.
//! `corte/ordenes.rs` hace lo mismo con `respaldar`, `restaurar` y el cambio de versión.
//! `corte/fallas.rs` no corta: el disco da error en cada paso de `restaurar`.
//! Pocas vueltas por omisión; `herramientas/probar-cortes.sh` corre las de verdad.
//!
//! No cubre: un disco que dice haber asentado y no lo hizo, fallas del sistema de archivos o del
//! cifrado, ni un corte de luz en un Mac: ahí esas pruebas se saltan y lo dicen. Los nombres de una
//! misma carpeta que se asientan en otro orden, solo al restaurar sobre una base dañada. `matar_el_programa` corre también en Mac.

#[path = "corte/disco.rs"]
mod disco;
#[path = "corte/fallas.rs"]
mod fallas;
#[path = "corte/ordenes.rs"]
mod ordenes;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use disco::{Azar, Disco, Paso, Perdida, compilar_capa, leer_bitacora};
use getfactura_pruebas::*;
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;

const BASE: &str = "getfactura.db";
const HILOS: usize = 4;
/// Lo que se hace con cada trabajo: cliente, borrador, dos ediciones y completarlo.
const PASOS: u8 = 5;

fn cuantos(variable: &str, si_no: usize) -> usize {
    let texto = std::env::var(variable).ok();
    texto.map_or(si_no, |t| t.parse().expect("un número"))
}

fn semilla() -> u64 {
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let semilla = cuantos(
        "GETFACTURA_SEMILLA",
        ahora.expect("hora").as_nanos() as usize,
    );
    println!("GETFACTURA_SEMILLA={semilla}");
    semilla as u64 | 1
}

fn rut_de(n: u32) -> String {
    rut(10_000_000 + n)
}

/// Todo el contenido sale de `n` y `v`: basta leer las notas para saber cómo tiene que ser.
fn contenido(n: u32, v: u8) -> Value {
    let mezcla = n * 31 + u32::from(v) * 7;
    let items: Vec<_> = (0..mezcla % 9 + 1)
        .map(|i| {
            let descuento = match i % 3 {
                0 => Value::Null,
                1 => json!({"tipo":"porcentaje","valor":"12.5"}),
                _ => json!({"tipo":"monto","valor":"100"}),
            };
            json!({"descripcion":format!("Cosa {n}/{v}/{i}"),"cantidad":format!("{}", i + 1),
                "precio_unitario":format!("{}", 1000 + mezcla + i),"descuento":descuento,"impuesto":"iva"})
        })
        .collect();
    let relleno = "ñ".repeat((mezcla * 53 % 950) as usize);
    json!({"fecha":format!("2026-12-{:02}", mezcla % 28 + 1),"notas":format!("{n}/{v}/{relleno}"),
        "descuento_global":"5","items":items})
}

#[derive(Clone, Default)]
struct Trabajo {
    cliente: Value,
    borrador: String,
    /// El último paso que el programa respondió como guardado.
    confirmado: u8,
    intentado: u8,
}

/// Un paso que el programa respondió como guardado, y cuánto llevaba la bitácora al saberlo.
struct Confirmado {
    n: u32,
    paso: u8,
    bitacora: u64,
}

/// Lo que se ha pedido al programa y lo que respondió. Sigue entre un corte y otro.
#[derive(Default)]
struct Libro {
    siguiente: AtomicU32,
    trabajos: Mutex<BTreeMap<u32, Trabajo>>,
    confirmados: Mutex<Vec<Confirmado>>,
}

impl Libro {
    /// Un paso. `false` si el programa murió antes de responder.
    fn paso(&self, ana: &Persona, e: &str, n: u32, bitacora: Option<&Path>) -> bool {
        let trabajo = {
            let mut trabajos = self.trabajos.lock().expect("libro");
            let trabajo = trabajos.entry(n).or_default();
            trabajo.intentado = trabajo.confirmado + 1;
            trabajo.clone()
        };
        let paso = trabajo.intentado;
        let ruta = format!("{e}/borradores/{}", trabajo.borrador);
        let guardar = |v: u8| con(&contenido(n, v), "cliente_id", trabajo.cliente.clone());
        let peticion = match paso {
            1 => ana
                .peticion(
                    "POST",
                    &format!("{e}/clientes"),
                    Some(&ficha(&rut_de(n), &format!("Cliente {n}"))),
                )
                .encabezado("Idempotency-Key", &format!("c-{n}")),
            2 => ana
                .peticion("POST", &format!("{e}/borradores"), Some(&guardar(1)))
                .encabezado("Idempotency-Key", &format!("b-{n}")),
            3 | 4 => {
                let cuerpo = con(&guardar(paso - 1), "version", json!(paso - 2));
                ana.peticion("PUT", &ruta, Some(&cuerpo))
            }
            _ => ana.peticion(
                "POST",
                &format!("{ruta}/estado"),
                Some(&json!({"estado":"completo","version":3})),
            ),
        };
        let Ok(respuesta) = peticion.intentar(ana.puerto) else {
            return false;
        };
        let crea = paso <= 2;
        // Al repetir una creación, 200 es «ya estaba».
        assert!(
            respuesta.estado == 200 || crea && respuesta.estado == 201,
            "trabajo {n}, paso {paso}: {} {}",
            respuesta.estado,
            respuesta.texto()
        );
        let cuerpo = respuesta.json(respuesta.estado);
        let bitacora = bitacora.map_or(0, |b| fs::metadata(b).expect("bitácora").len());
        let mut trabajos = self.trabajos.lock().expect("libro");
        let trabajo = trabajos.get_mut(&n).expect("trabajo");
        trabajo.confirmado = paso;
        match paso {
            1 => trabajo.cliente = cuerpo["id"].clone(),
            2 => trabajo.borrador = id(&cuerpo),
            _ => {}
        }
        let mut confirmados = self.confirmados.lock().expect("libro");
        confirmados.push(Confirmado { n, paso, bitacora });
        true
    }

    /// Trabajos nuevos sin parar, hasta ese número o hasta que el programa muera.
    fn trabajar(&self, ana: &Persona, e: &str, tope: u32, bitacora: Option<&Path>) {
        loop {
            let n = self.siguiente.fetch_add(1, Ordering::Relaxed);
            if n >= tope || !(0..PASOS).all(|_| self.paso(ana, e, n, bitacora)) {
                return;
            }
        }
    }

    /// Lo que hay en la base contra lo que respondió el programa. Devuelve cuántos trabajos
    /// quedaron guardados sin que alcanzara a responder, y cuántos pedidos no se guardaron.
    /// Una edición cortada queda como esté en la base; una creación se repite después.
    fn comparar(&self, base: &BTreeMap<u32, u8>) -> (usize, usize) {
        let mut trabajos = self.trabajos.lock().expect("libro");
        for n in base.keys() {
            assert!(trabajos.contains_key(n), "nadie pidió el {n}");
        }
        let (mut sin_avisar, mut sin_guardar) = (0, 0);
        for (n, trabajo) in trabajos.iter_mut() {
            let hay = base.get(n).copied().unwrap_or(0);
            assert!(
                (trabajo.confirmado..=trabajo.intentado).contains(&hay),
                "trabajo {n}: hay {hay}, respondió {} y se pidió {}",
                trabajo.confirmado,
                trabajo.intentado
            );
            sin_avisar += usize::from(hay > trabajo.confirmado);
            sin_guardar += usize::from(hay < trabajo.intentado);
            if trabajo.intentado > 2 {
                (trabajo.confirmado, trabajo.intentado) = (hay, hay);
            }
        }
        (sin_avisar, sin_guardar)
    }
}

/// La base entera, revisada: qué paso tiene cada trabajo. Nada puede estar a medias.
fn leer_base(ruta: &Path) -> BTreeMap<u32, u8> {
    let con = Connection::open(ruta).expect("abrir");
    let uno = |sql: &str| -> String { con.query_row(sql, [], |f| f.get(0)).expect("consulta") };
    assert_eq!(uno("PRAGMA integrity_check"), "ok");
    let mut rotas = con.prepare("PRAGMA foreign_key_check").expect("consulta");
    assert!(!rotas.exists([]).expect("consulta"), "relación rota");

    let mut items: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut consulta = con
        .prepare("SELECT * FROM borrador_items ORDER BY borrador_id, posicion")
        .expect("consulta");
    let mut filas = consulta.query([]).expect("consulta");
    while let Some(f) = filas.next().expect("fila") {
        let texto = |c: &str| f.get::<_, String>(c).expect("texto");
        let tipo: Option<String> = f.get("descuento_tipo").expect("tipo");
        let descuento = tipo.map(|t| json!({"tipo":t,"valor":texto("descuento_valor")}));
        let item = json!({"descripcion":texto("descripcion"),"cantidad":texto("cantidad"),
            "precio_unitario":texto("precio_unitario"),"descuento":descuento,"impuesto":texto("impuesto")});
        items.entry(texto("borrador_id")).or_default().push(item);
    }

    let mut hay = BTreeMap::new();
    let mut nombres = BTreeMap::new();
    let mut consulta = con.prepare("SELECT * FROM clientes").expect("consulta");
    let mut filas = consulta.query([]).expect("consulta");
    while let Some(f) = filas.next().expect("fila") {
        let texto = |c: &str| f.get::<_, String>(c).expect("texto");
        let nombre = texto("nombre");
        let n: u32 = nombre["Cliente ".len()..].parse().expect("número");
        assert_eq!(texto("identificador"), rut_de(n));
        assert_eq!(hay.insert(n, 1), None, "cliente {n} duplicado");
        nombres.insert(texto("id"), n);
    }

    let mut consulta = con.prepare("SELECT * FROM borradores").expect("consulta");
    let mut filas = consulta.query([]).expect("consulta");
    while let Some(f) = filas.next().expect("fila") {
        let texto = |c: &str| f.get::<_, String>(c).expect("texto");
        let notas = texto("notas");
        let mut partes = notas.split('/');
        let mut parte = || partes.next().expect("notas");
        let n: u32 = parte().parse().expect("número");
        let v: u8 = parte().parse().expect("versión");
        let guardado = json!({"fecha":texto("fecha"),"notas":notas,
            "descuento_global":texto("descuento_global"),
            "items":items.remove(&texto("id")).unwrap_or_default()});
        assert_eq!(guardado, contenido(n, v), "borrador {n} a medias");
        assert_eq!(nombres[&texto("cliente_id")], n);
        let paso = match texto("estado").as_str() {
            "borrador" => v + 1,
            _ => PASOS,
        };
        assert_eq!(f.get("version"), Ok(paso - 1), "borrador {n} a medias");
        assert_eq!(hay.insert(n, paso), Some(1), "borrador {n} duplicado");
    }
    assert!(items.is_empty(), "ítems sin borrador");

    // Cada creación deja, junto con lo creado, su clave de repetición.
    let empresas: usize = uno("SELECT CAST(count(*) AS TEXT) FROM empresas")
        .parse()
        .expect("número");
    let creados: usize = hay.values().map(|paso| usize::from(*paso).min(2)).sum();
    let claves = uno("SELECT CAST(count(*) AS TEXT) FROM repeticiones");
    assert_eq!(claves, (empresas + creados).to_string());
    hay
}

/// Lee una copia: abrir la base ya la repara, y eso tiene que hacerlo el programa.
fn leer_copia(datos: &Path) -> BTreeMap<u32, u8> {
    let copia = tempdir().expect("copia");
    for nombre in [BASE.to_string(), format!("{BASE}-wal")] {
        let de = datos.join(&nombre);
        if de.exists() {
            fs::copy(de, copia.path().join(nombre)).expect("copiar");
        }
    }
    leer_base(&copia.path().join(BASE))
}

/// Los archivos de una carpeta, menos el `-shm`, que es memoria y no disco.
fn archivos_de(carpeta: &Path) -> BTreeMap<String, Vec<u8>> {
    let entradas = fs::read_dir(carpeta).expect("carpeta");
    entradas
        .map(|a| a.expect("archivo"))
        .map(|a| (a.file_name().to_string_lossy().into_owned(), a.path()))
        .filter(|(nombre, _)| !nombre.ends_with("-shm"))
        .map(|(nombre, ruta)| (nombre, fs::read(ruta).expect("leer")))
        .collect()
}

/// Cuenta y empresa. Devuelve quién es y la ruta de su empresa.
fn preparar(puerto: u16) -> (Persona, String) {
    let ana = Persona::primera(puerto, "ana");
    let creada = ana
        .crear("/empresas", "e", &empresa("11111111-1", "Ejemplo"))
        .json(201);
    let ruta = format!("/empresas/{}", id(&creada));
    (ana, ruta)
}

#[test]
fn matar_el_programa() {
    let cortes = cuantos("GETFACTURA_CORTES", 8);
    let mut azar = Azar(semilla());
    let carpeta = tempdir().expect("carpeta");
    let datos = carpeta.path();
    let programa = Programa::arrancar(datos);
    let (mut ana, e) = preparar(programa.puerto);
    programa.matar();

    let libro = Arc::new(Libro::default());
    let (mut en_vuelo, mut sin_avisar, mut con_wal, mut al_partir) = (0, 0, 0, 0);
    let inicio = Instant::now();
    for corte in 0..cortes {
        if corte % 4 == 3 {
            // También mientras parte, que es cuando repara lo del corte anterior.
            let mut hijo = orden(datos, &["--puerto", "0"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .expect("lanzar");
            std::thread::sleep(Duration::from_micros(azar.hasta(15_000) as u64));
            hijo.kill().expect("matar");
            hijo.wait().expect("esperar");
            al_partir += 1;
        }
        let programa = Programa::arrancar(datos);
        ana.puerto = programa.puerto;
        // Lo que quedó sin respuesta se pide de nuevo con la misma clave: no se duplica.
        let pendientes: Vec<u32> = {
            let trabajos = libro.trabajos.lock().expect("libro");
            let creando = trabajos
                .iter()
                .filter(|(_, t)| t.intentado > t.confirmado && t.intentado <= 2);
            creando.map(|(n, _)| *n).collect()
        };
        for n in pendientes {
            assert!(libro.paso(&ana, &e, n, None), "murió al repetir el {n}");
        }
        std::thread::scope(|s| {
            for _ in 0..HILOS {
                s.spawn(|| libro.trabajar(&ana, &e, u32::MAX, None));
            }
            std::thread::sleep(Duration::from_micros(azar.hasta(150_000) as u64));
            programa.matar();
        });
        let wal = fs::metadata(datos.join(format!("{BASE}-wal")));
        con_wal += usize::from(wal.is_ok_and(|w| w.len() > 0));
        let (guardados, perdidos) = libro.comparar(&leer_copia(datos));
        en_vuelo += usize::from(guardados + perdidos > 0);
        sin_avisar += usize::from(guardados > 0);
    }

    // Y el programa mismo lo muestra bien.
    let programa = Programa::arrancar(datos);
    ana.puerto = programa.puerto;
    let base = leer_copia(datos);
    libro.comparar(&base);
    for (n, trabajo) in libro.trabajos.lock().expect("libro").iter().rev().take(200) {
        if trabajo.confirmado >= 2 {
            let visto = ana.ver(&format!("{e}/borradores/{}", trabajo.borrador));
            assert_eq!(visto["version"], json!(base[n] - 1));
            assert_eq!(visto["cliente"]["identificador"], json!(rut_de(*n)));
        }
    }
    let confirmados = libro.confirmados.lock().expect("libro").len();
    println!(
        "SIGKILL: {cortes} cortes con {HILOS} hilos escribiendo y {al_partir} más al partir, en {:?}. \
         {confirmados} guardados confirmados, 0 perdidos, 0 a medias. En {en_vuelo} cortes había algo \
         sin responder; en {sin_avisar} ya estaba guardado. {con_wal} dejaron -wal por recuperar.",
        inicio.elapsed()
    );
    assert!(en_vuelo > 0, "ningún corte pilló algo a mitad de guardar");
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: anota las escrituras con LD_PRELOAD"
)]
fn corte_de_luz() {
    let cortes = cuantos("GETFACTURA_APAGONES", 24);
    let trabajos = cuantos("GETFACTURA_TRABAJOS", 100) as u32;
    let mut azar = Azar(semilla());
    let carpeta = tempdir().expect("carpeta");
    let datos = carpeta.path().join("datos");
    fs::create_dir(&datos).expect("datos");
    let bitacora = carpeta.path().join("bitacora");
    let capa = compilar_capa(carpeta.path());

    // El programa real trabaja de principio a fin, y también cierra, con la capa puesta.
    let programa = Programa::lanzar(
        orden(&datos, &["--puerto", "0"])
            .env("LD_PRELOAD", capa)
            .env("CAPA_CARPETA", &datos)
            .env("CAPA_BITACORA", &bitacora),
    )
    .expect("arrancar con la capa");
    let (ana, e) = preparar(programa.puerto);
    let preparado = fs::metadata(&bitacora).expect("bitácora").len();
    let libro = Libro::default();
    std::thread::scope(|s| {
        for _ in 0..HILOS {
            s.spawn(|| libro.trabajar(&ana, &e, trabajos, Some(&bitacora)));
        }
    });
    let (salio, escrito) = programa.cerrar();
    assert_eq!(salio.code(), Some(0), "{escrito}");
    let confirmados = std::mem::take(&mut *libro.confirmados.lock().expect("libro"));
    assert_eq!(confirmados.len(), trabajos as usize * usize::from(PASOS));

    let pasos = leer_bitacora(&fs::read(&bitacora).expect("bitácora"));
    // La capa no se saltó nada: rehacer todos los pasos da los mismos archivos, byte a byte.
    let mut disco = Disco::default();
    let mut pasando_a_la_base = vec![];
    for (i, paso) in pasos.iter().enumerate() {
        disco.aplicar(paso);
        if disco.en_el_aire(BASE) {
            pasando_a_la_base.push(i + 1);
        }
    }
    let rehechos = disco.cortar(Perdida::Nada, &mut azar);
    let reales = archivos_de(&datos);
    assert!(
        rehechos == reales,
        "la capa no anotó todo: {:?}",
        rehechos.keys()
    );
    assert!(
        !pasando_a_la_base.is_empty(),
        "nunca pasó el -wal a la base"
    );

    // Los momentos: al crear la base, justo al responder, pasando el -wal a la base y al azar.
    let hasta = |fin: u64| pasos.partition_point(|p: &Paso| p.fin <= fin);
    let mut momentos: Vec<(usize, &str, Perdida)> = (0..cortes)
        .map(|i| {
            let mezcla = Perdida::alguna(&mut azar);
            match i % 8 {
                0 => (azar.hasta(hasta(preparado) + 1), "al crear", mezcla),
                1..=3 => {
                    let c = &confirmados[azar.hasta(confirmados.len())];
                    (hasta(c.bitacora), "al responder", mezcla)
                }
                4 | 5 => {
                    let cual = azar.hasta(pasando_a_la_base.len());
                    (pasando_a_la_base[cual], "pasando a la base", mezcla)
                }
                _ => (azar.hasta(pasos.len() + 1), "al azar", mezcla),
            }
        })
        .collect();
    momentos.sort_by_key(|m| m.0);

    let inicio = Instant::now();
    let mut disco = Disco::default();
    let (mut aplicados, mut botados) = (0, 0);
    let mut por_momento: BTreeMap<&str, usize> = BTreeMap::new();
    for (momento, nombre, perdida) in momentos {
        for paso in &pasos[aplicados..momento] {
            disco.aplicar(paso);
        }
        aplicados = momento;
        *por_momento.entry(nombre).or_default() += 1;
        let quedo = disco.cortar(perdida, &mut azar);
        botados += usize::from(quedo != disco.cortar(Perdida::Nada, &mut azar));
        let fin = momento.checked_sub(1).map_or(0, |i| pasos[i].fin);
        let respondidos: BTreeMap<u32, u8> = confirmados.iter().filter(|c| c.bitacora <= fin).fold(
            BTreeMap::new(),
            |mut lista, c| {
                let paso = lista.entry(c.n).or_default();
                *paso = c.paso.max(*paso);
                lista
            },
        );
        let donde = format!("corte en el paso {momento} ({nombre}, se pierde {perdida:?})");
        println!("{donde}");
        revisar_apagon(
            &quedo,
            fin >= preparado,
            &respondidos,
            &libro,
            &ana,
            &e,
            &mut azar,
        );
    }
    println!(
        "Corte de luz: {cortes} cortes {por_momento:?} sobre {} operaciones de {} guardados \
         confirmados, en {:?}. {botados} perdieron algo no asentado. 0 confirmados perdidos, \
         0 a medias.",
        pasos.len(),
        confirmados.len(),
        inicio.elapsed()
    );
}

/// Una carpeta con lo que dejó el corte.
fn vuelve_la_luz(quedo: &BTreeMap<String, Vec<u8>>, azar: &mut Azar) -> TempDir {
    use std::os::unix::fs::PermissionsExt;
    let carpeta = tempdir().expect("carpeta");
    let datos = carpeta.path();
    fs::set_permissions(datos, fs::Permissions::from_mode(0o700)).expect("permisos");
    for (nombre, bytes) in quedo {
        fs::write(datos.join(nombre), bytes).expect("escribir");
    }
    if quedo.contains_key(BASE) && azar.hasta(2) == 0 {
        // El -shm nunca se asienta: puede volver con cualquier cosa.
        let basura: Vec<u8> = (0..32768).map(|_| azar.hasta(256) as u8).collect();
        fs::write(datos.join(format!("{BASE}-shm")), basura).expect("escribir");
    }
    carpeta
}

/// Vuelve la luz: el programa abre lo que quedó y está todo lo que había respondido.
fn revisar_apagon(
    quedo: &BTreeMap<String, Vec<u8>>,
    preparado: bool,
    respondidos: &BTreeMap<u32, u8>,
    libro: &Libro,
    ana: &Persona,
    e: &str,
    azar: &mut Azar,
) {
    let carpeta = vuelve_la_luz(quedo, azar);
    let datos = carpeta.path();
    assert!(!preparado || quedo.contains_key(BASE), "se perdió la base");
    let comparar = |base: &BTreeMap<u32, u8>| {
        for (n, paso) in respondidos {
            let hay = base.get(n).copied().unwrap_or(0);
            assert!(
                hay >= *paso,
                "se perdió el {n}: respondió {paso} y hay {hay}"
            );
        }
        let trabajos = libro.trabajos.lock().expect("libro");
        assert!(base.keys().all(|n| trabajos.contains_key(n)));
    };
    let antes = quedo.contains_key(BASE).then(|| leer_copia(datos));
    if let Some(antes) = &antes {
        comparar(antes);
    }

    let programa = Programa::arrancar(datos);
    if preparado {
        let ana = Persona {
            puerto: programa.puerto,
            ..ana.clone()
        };
        assert_eq!(ana.ver(e)["nombre"], "Ejemplo");
        if let Some((n, paso)) = respondidos.iter().rev().find(|(_, paso)| **paso >= 2) {
            let borrador = libro.trabajos.lock().expect("libro")[n].borrador.clone();
            let visto = ana.ver(&format!("{e}/borradores/{borrador}"));
            assert!(visto["version"].as_u64() >= Some(u64::from(paso - 1)));
        }
    }
    let (salio, escrito) = programa.cerrar();
    assert_eq!(salio.code(), Some(0), "{escrito}");
    let despues = leer_copia(datos);
    comparar(&despues);
    assert!(
        antes.is_none_or(|antes| antes == despues),
        "abrir cambió lo guardado"
    );
}
