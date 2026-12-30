//! Corte de luz durante `respaldar`, `restaurar` y el paso de la base de la versión 1 a la 2.
//! Al volver está todo lo de antes o todo lo nuevo, y lo anterior sigue con su otro nombre.
use super::disco::Que;
use super::*;
use rusqlite::types::ValueRef;

pub const RESPALDO: &str = "mi-respaldo.db";

/// Versión y filas de cada tabla. Las sesiones van aparte: restaurar las borra.
#[derive(PartialEq, Debug, Clone)]
pub struct Foto {
    pub version: u32,
    pub tablas: BTreeMap<String, Vec<String>>,
}

impl Foto {
    /// Para comparar dos cambios de versión: cada uno le pone a la base su número y su marca, al
    /// azar, y su hora. Lo demás de esa fila tiene que ser lo de una base normal y sin pausa.
    pub fn sin_lo_propio(mut self) -> Foto {
        if let Some(filas) = self.tablas.get_mut("base") {
            assert_eq!(filas.len(), 1, "{filas:?}");
            assert!(
                filas[0].starts_with("[Integer(1), Integer(0), Blob(")
                    && filas[0].contains("), Integer(0), Integer("),
                "{filas:?}"
            );
            filas.clear();
        }
        self
    }
}

/// `v1.respaldo` con sus repeticiones al día. Al arrancar, el programa borra las de más de 7 días,
/// y las de ese archivo tienen fecha fija: sin esto, lo que se compara cambia según cuándo se corra.
pub fn v1_al_dia() -> Vec<u8> {
    let carpeta = tempdir().expect("carpeta");
    let base = carpeta.path().join(BASE);
    let v1 = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/storage/tests/respaldos/v1.respaldo"
    );
    fs::copy(v1, &base).expect("copiar");
    let con = Connection::open(&base).expect("abrir");
    let cuantas = con.execute("UPDATE repeticiones SET creada_en = unixepoch()", []);
    assert!(cuantas.expect("repeticiones") > 0);
    drop(con);
    fs::read(base).expect("leer")
}

/// Todo lo que tiene esa base, leído de una copia, y cuántas sesiones.
pub fn foto(carpeta: &Path, nombre: &str) -> (Foto, usize) {
    let copia = tempdir().expect("copia");
    for sufijo in ["", "-wal", "-journal"] {
        let nombre = format!("{nombre}{sufijo}");
        let de = carpeta.join(&nombre);
        if de.exists() {
            fs::copy(de, copia.path().join(nombre)).expect("copiar");
        }
    }
    let con = Connection::open(copia.path().join(nombre)).expect("abrir");
    let sana: String = con
        .query_row("PRAGMA integrity_check", [], |f| f.get(0))
        .expect("integridad");
    assert_eq!(sana, "ok", "{nombre}");
    let version = con
        .query_row("PRAGMA user_version", [], |f| f.get(0))
        .expect("versión");
    let nombres: Vec<String> = con
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .expect("tablas")
        .query_map([], |f| f.get(0))
        .expect("tablas")
        .collect::<Result<_, _>>()
        .expect("tablas");
    let mut tablas: BTreeMap<String, Vec<String>> = nombres
        .into_iter()
        .map(|tabla| {
            let mut consulta = con
                .prepare(&format!("SELECT * FROM {tabla}"))
                .expect("tabla");
            let columnas = consulta.column_count();
            let filas = consulta.query_map([], |f| {
                let valores = (0..columnas).map(|i| f.get_ref(i));
                Ok(format!(
                    "{:?}",
                    valores.collect::<Result<Vec<ValueRef>, _>>()?
                ))
            });
            let filas = filas.expect("filas").collect::<Result<_, _>>();
            let mut filas: Vec<String> = filas.expect("filas");
            filas.sort();
            (tabla, filas)
        })
        .collect();
    let sesiones = tablas.remove("sesiones").expect("sesiones").len();
    (Foto { version, tablas }, sesiones)
}

/// Deja en la carpeta una base usada y cortada con SIGKILL: parte está solo en su `-wal`.
pub fn usar(datos: &Path, trabajos: u32) {
    let programa = Programa::arrancar(datos);
    let (ana, e) = preparar(programa.puerto);
    Libro::default().trabajar(&ana, &e, trabajos, None);
    programa.matar();
    let wal = fs::metadata(datos.join(format!("{BASE}-wal"))).expect("wal");
    assert!(wal.len() > 0);
}

/// Si traía su huella o, si lo rechaza, lo que dijo.
pub fn restaurar(datos: &Path, respaldo: &Path) -> Result<bool, String> {
    let salida = correr(datos, &["restaurar", respaldo.to_str().expect("ruta")], "");
    let codigo = salida.status.code();
    assert!(matches!(codigo, Some(0 | 1)), "{salida:?}");
    let dicho = String::from_utf8_lossy(&salida.stdout);
    if codigo == Some(0) {
        Ok(!dicho.contains("no trae huella"))
    } else {
        Err(String::from_utf8_lossy(&salida.stderr).into_owned())
    }
}

/// Le da ese archivo a `restaurar` en un computador limpio. Si lo acepta, tiene que ser igual, y
/// traer su huella si es de los que la llevan. Si no, lo que dijo.
fn aceptado(respaldo: &Path, completo: &Foto, con_huella: bool) -> Result<(), String> {
    let limpio = tempdir().expect("limpio");
    let la_trae = restaurar(limpio.path(), respaldo)?;
    assert_eq!(la_trae, con_huella, "{respaldo:?}");
    let recuperado = foto(limpio.path(), BASE).0;
    assert!(recuperado == *completo, "aceptó {respaldo:?} a medias");
    Ok(())
}

/// Lo que quedó sin terminar nunca se acepta. Devuelve cuántos había.
fn a_medias_rechazados(datos: &Path) -> usize {
    let nombres = archivos_de(datos).into_keys();
    let a_medias = nombres.filter(|n| n.ends_with(".a-medias"));
    a_medias
        .map(|nombre| {
            let limpio = tempdir().expect("limpio");
            let rechazo = restaurar(limpio.path(), &datos.join(&nombre));
            assert!(rechazo.is_err(), "aceptó {nombre}");
            assert!(!limpio.path().join(BASE).exists(), "{nombre}");
        })
        .count()
}

/// Las copias de la base anterior que haya, sin sus archivos de al lado ni las a medio hacer.
pub fn anteriores(datos: &Path, sufijo: &str) -> Vec<String> {
    let inicio = format!("{BASE}{sufijo}");
    let nombres = archivos_de(datos).into_keys();
    nombres
        .filter(|n| n.starts_with(&inicio) && !n.contains(".a-medias") && !n.ends_with("-journal"))
        .collect()
}

/// Corre `tarea` con la capa puesta y le da a `revisar` lo que queda con cortes al azar.
/// El último es justo al terminar: `revisar` recibe `true` y tiene que estar todo.
/// Devuelve si usó algún enlace duro.
fn cortar(
    nombre: &str,
    datos: &Path,
    tarea: impl FnOnce(&dyn Fn(&mut std::process::Command)),
    mut revisar: impl FnMut(&Path, bool),
) -> bool {
    let cortes = cuantos("GETFACTURA_APAGONES_ORDENES", 12);
    let mut azar = Azar(semilla());
    let fuera = tempdir().expect("carpeta");
    let bitacora = fuera.path().join("bitacora");
    let capa = compilar_capa(fuera.path());
    let antes = archivos_de(datos);
    tarea(&|orden| {
        orden
            .env("LD_PRELOAD", &capa)
            .env("CAPA_CARPETA", datos)
            .env("CAPA_BITACORA", &bitacora);
    });
    let pasos = leer_bitacora(&fs::read(&bitacora).expect("bitácora"));

    // Al azar; en los últimos pasos, donde lo nuevo reemplaza a lo anterior; y justo antes de
    // asentar lo escrito, sin un sector, cuando el archivo ya parece completo.
    let escritos: Vec<_> = (0..pasos.len())
        .filter(|i| pasos[*i].que == Que::Escribe)
        .collect();
    let por_asentar = |escrito: usize| {
        let despues = pasos[escrito..].iter();
        escrito + despues.take_while(|p| p.que != Que::Asienta).count()
    };
    let final_ = pasos.len().min(30);
    let mut momentos: Vec<_> = (0..cortes)
        .map(|i| match i % 3 {
            0 => (azar.hasta(pasos.len() + 1), Perdida::alguna(&mut azar)),
            1 => (
                por_asentar(escritos[azar.hasta(escritos.len())]),
                Perdida::UnSector,
            ),
            _ => (pasos.len() - azar.hasta(final_), Perdida::alguna(&mut azar)),
        })
        .collect();
    momentos.sort_by_key(|m| m.0);
    let mut disco = Disco::con(&antes);
    let mut aplicados = 0;
    let mut botados = 0;
    let mut a_medias = 0;
    let al_terminar = (pasos.len(), Perdida::Todo);
    for (i, (momento, perdida)) in momentos.into_iter().chain([al_terminar]).enumerate() {
        for paso in &pasos[aplicados..momento] {
            disco.aplicar(paso);
        }
        aplicados = momento;
        let termino = i == cortes;
        println!("corte en el paso {momento} ({nombre}, se pierde {perdida:?})");
        let quedo = disco.cortar(perdida, &mut azar);
        botados += usize::from(quedo != disco.cortar(Perdida::Nada, &mut azar));
        let carpeta = vuelve_la_luz(&quedo, &mut azar);
        a_medias += a_medias_rechazados(carpeta.path());
        revisar(carpeta.path(), termino);
    }
    let rehechos = disco.cortar(Perdida::Nada, &mut azar);
    assert!(rehechos == archivos_de(datos), "la capa no anotó todo");
    println!(
        "Corte al {nombre}: {} cortes sobre {} operaciones; {botados} perdieron algo no asentado. \
         {a_medias} dejaron un .a-medias, rechazado.",
        cortes + 1,
        pasos.len()
    );
    pasos.iter().any(|p| p.que == Que::Enlaza)
}

pub fn terminar_bien(orden: &mut std::process::Command) {
    let salida = orden.output().expect("correr");
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
}

/// El programa abre y cierra, sin cambiar nada de lo que había.
pub fn abre_igual(datos: &Path, esperada: &Foto) {
    let (salio, escrito) = Programa::arrancar(datos).cerrar();
    assert_eq!(salio.code(), Some(0), "{escrito}");
    assert!(foto(datos, BASE).0 == *esperada, "abrir cambió lo guardado");
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: anota las escrituras con LD_PRELOAD"
)]
fn corte_al_respaldar() {
    respaldar_con_cortes("respaldar", true);
}

/// Como en un pendrive FAT.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: anota las escrituras con LD_PRELOAD"
)]
fn corte_al_respaldar_en_un_disco_sin_enlaces() {
    respaldar_con_cortes("respaldar sin enlaces", false);
}

fn respaldar_con_cortes(nombre: &str, con_enlaces: bool) {
    let carpeta = tempdir().expect("carpeta");
    let datos = carpeta.path();
    usar(datos, 40);
    let base = foto(datos, BASE).0;
    let destino = datos.join(RESPALDO);
    let (mut sin_archivo, mut rechazados, mut buenos) = (0, 0, 0);
    let enlazo = cortar(
        nombre,
        datos,
        |con_capa| {
            let mut orden = orden(datos, &["respaldar", destino.to_str().expect("ruta")]);
            con_capa(&mut orden);
            if !con_enlaces {
                orden.env("CAPA_SIN_ENLACES", "1");
            }
            terminar_bien(&mut orden);
        },
        |datos, termino| {
            assert!(foto(datos, BASE).0 == base, "respaldar cambió la base");
            let respaldo = datos.join(RESPALDO);
            let estado = if respaldo.exists() {
                aceptado(&respaldo, &base, true)
            } else {
                Err("no está".into())
            };
            assert!(
                estado.is_ok() || !termino,
                "dijo que estaba listo y no sirve: {estado:?}"
            );
            match (respaldo.exists(), estado) {
                (false, _) => sin_archivo += 1,
                (_, Err(_)) => rechazados += 1,
                _ => buenos += 1,
            }
            abre_igual(datos, &base);
            // Lo que quedó a medias no estorba para respaldar de nuevo.
            let otro = datos.join("otro.db");
            terminar_bien(&mut orden(
                datos,
                &["respaldar", otro.to_str().expect("ruta")],
            ));
            assert_eq!(aceptado(&otro, &base, true), Ok(()));
        },
    );
    assert_eq!(enlazo, con_enlaces);
    println!("  el respaldo: {sin_archivo} no estaba, {rechazados} rechazado, {buenos} completo");
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: anota las escrituras con LD_PRELOAD"
)]
fn corte_al_restaurar() {
    let [actual, otra] = [30, 45].map(|trabajos| {
        let carpeta = tempdir().expect("carpeta");
        usar(carpeta.path(), trabajos);
        carpeta
    });
    let datos = actual.path();
    let respaldo = otra.path().join(RESPALDO);
    let texto = respaldo.to_str().expect("ruta");
    terminar_bien(&mut orden(otra.path(), &["respaldar", texto]));
    let (antes, nueva) = (foto(datos, BASE).0, foto(otra.path(), BASE).0);
    assert!(antes != nueva);
    let (mut quedo_antes, mut quedo_nueva) = (0, 0);
    cortar(
        "restaurar",
        datos,
        |con_capa| {
            let mut orden = orden(datos, &["restaurar", texto]);
            con_capa(&mut orden);
            terminar_bien(&mut orden);
        },
        |datos, termino| {
            assert!(datos.join(BASE).exists(), "se perdió la base");
            let (hay, sesiones) = foto(datos, BASE);
            let guardadas = anteriores(datos, ".antes-de-restaurar-");
            for guardada in &guardadas {
                // Puede haber quedado a medias: solo importa que no se acepte así.
                let _ = aceptado(&datos.join(guardada), &antes, false);
            }
            if hay == nueva {
                assert_eq!(sesiones, 0);
                assert_eq!(guardadas.len(), 1, "{guardadas:?}");
                assert!(
                    foto(datos, &guardadas[0]).0 == antes,
                    "se perdió la anterior"
                );
                quedo_nueva += 1;
            } else {
                assert!(hay == antes, "una mezcla");
                assert!(!termino, "dijo que estaba y no está");
                quedo_antes += 1;
            }
            abre_igual(datos, &hay);
            // Lo que quedó a medias no estorba para restaurar de nuevo.
            assert_eq!(restaurar(datos, &respaldo), Ok(true));
            assert!(foto(datos, BASE).0 == nueva);
        },
    );
    println!("  la base: {quedo_antes} como antes, {quedo_nueva} como el respaldo");
}

/// La base está dañada y su `-wal` queda hasta el final. Los nombres se asientan en cualquier
/// orden: el `-wal` viejo nunca puede quedar junto a la base nueva, ni perderse la anterior.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: anota las escrituras con LD_PRELOAD"
)]
fn corte_al_restaurar_sobre_una_base_danada() {
    let [actual, otra] = [30, 5].map(|trabajos| {
        let carpeta = tempdir().expect("carpeta");
        usar(carpeta.path(), trabajos);
        carpeta
    });
    let datos = actual.path();
    let mut danada = fs::read(datos.join(BASE)).expect("leer");
    danada[..100].fill(b'x');
    fs::write(datos.join(BASE), &danada).expect("dañar");
    let wal = format!("{BASE}-wal");
    let respaldo = otra.path().join(RESPALDO);
    let texto = respaldo.to_str().expect("ruta");
    terminar_bien(&mut orden(otra.path(), &["respaldar", texto]));
    let nueva = foto(otra.path(), BASE).0;

    let fuera = tempdir().expect("carpeta");
    let bitacora = fuera.path().join("bitacora");
    let antes = archivos_de(datos);
    let mut orden = orden(datos, &["restaurar", texto]);
    orden
        .env("LD_PRELOAD", compilar_capa(fuera.path()))
        .env("CAPA_CARPETA", datos)
        .env("CAPA_BITACORA", &bitacora);
    terminar_bien(&mut orden);
    let pasos = leer_bitacora(&fs::read(&bitacora).expect("bitácora"));

    let mut azar = Azar(semilla());
    let mut disco = Disco::con(&antes);
    let mut vistos = std::collections::BTreeSet::new();
    let (mut cortes, mut como_antes) = (0, 0);
    for (i, paso) in pasos.iter().enumerate() {
        disco.aplicar(paso);
        // Mientras solo se escribe o se asienta contenido, los nombres son los mismos.
        if matches!(paso.que, Que::Escribe | Que::Trunca | Que::Asienta) {
            continue;
        }
        for quedo in disco.con_los_nombres_sueltos() {
            cortes += 1;
            // Repetir uno igual no dice nada nuevo.
            if !vistos.insert(quedo.clone()) {
                continue;
            }
            let donde = format!("paso {}: {:?}", i + 1, quedo.keys());
            let es_la_anterior = |nombre: &str| {
                quedo.get(nombre) == Some(&danada)
                    && quedo.get(&format!("{nombre}-wal")) == antes.get(&wal)
            };
            let guardada = quedo
                .keys()
                .any(|n| n.contains(".antes-de-restaurar-") && es_la_anterior(n));
            assert!(
                guardada || es_la_anterior(BASE),
                "se perdió la anterior, {donde}"
            );
            let carpeta = vuelve_la_luz(&quedo, &mut azar);
            if quedo.get(BASE) == Some(&danada) {
                como_antes += 1;
            } else {
                assert!(
                    !quedo.contains_key(&wal),
                    "el -wal viejo sobre la nueva, {donde}"
                );
                assert!(foto(carpeta.path(), BASE).0 == nueva, "una mezcla, {donde}");
            }
            assert_eq!(restaurar(carpeta.path(), &respaldo), Ok(true), "{donde}");
            assert!(foto(carpeta.path(), BASE).0 == nueva, "{donde}");
        }
    }
    println!(
        "Corte al restaurar sobre una base dañada: {cortes} cortes, {} distintos sobre {} \
         operaciones; {como_antes} dejan la base como antes.",
        vistos.len(),
        pasos.len()
    );
    assert!(como_antes > 0 && como_antes < vistos.len());
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: anota las escrituras con LD_PRELOAD"
)]
fn corte_al_cambiar_de_version() {
    let carpeta = tempdir().expect("carpeta");
    let datos = carpeta.path();
    // Más datos, y una parte solo en el -wal, como la deja un corte.
    let taller = tempdir().expect("taller");
    let base = taller.path().join(BASE);
    fs::write(&base, v1_al_dia()).expect("copiar");
    let con = Connection::open(&base).expect("abrir");
    con.execute_batch("PRAGMA journal_mode = wal; PRAGMA wal_autocheckpoint = 0;")
        .expect("wal");
    for n in 0..150 {
        let notas = format!("{n} {}", "ñ".repeat(n * 53 % 950));
        let sql = "INSERT INTO borradores SELECT 'b' || ?1, empresa_id, cliente_id, estado, fecha,
            ?2, descuento_global, version, creado_en, actualizado_en FROM borradores LIMIT 1";
        con.execute(sql, (n as i64, notas)).expect("insertar");
    }
    for nombre in [BASE.to_string(), format!("{BASE}-wal")] {
        fs::copy(taller.path().join(&nombre), datos.join(nombre)).expect("copiar");
    }
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(datos, fs::Permissions::from_mode(0o700)).expect("permisos");

    let antes = foto(datos, BASE).0;
    assert_eq!((antes.version, antes.tablas["borradores"].len()), (1, 151));
    let mut nueva = antes.clone();
    nueva.version = 5;
    for tabla in [
        "borrador_inicial",
        "base",
        "empresa_actividades",
        "autoridades_prueba",
        "certificados",
        "cafs",
        "documentos",
        "documento_referencias",
        "folios_perdidos",
        "envios",
        "envio_historia",
        "planillas",
        "planilla_borradores",
    ] {
        nueva.tablas.insert(tabla.into(), vec![]);
    }
    let (mut quedo_antes, mut quedo_nueva) = (0, 0);
    cortar(
        "cambiar de versión",
        datos,
        |con_capa| {
            let mut orden = orden(datos, &["--puerto", "0"]);
            con_capa(&mut orden);
            let programa = Programa::lanzar(&mut orden).expect("arrancar");
            assert_eq!(programa.cerrar().0.code(), Some(0));
        },
        |datos, termino| {
            assert!(datos.join(BASE).exists(), "se perdió la base");
            let hay = foto(datos, BASE).0;
            let revisar_copias = |tiene_que_haber: bool| {
                let guardadas = anteriores(datos, ".antes-de-v5");
                let estados: Vec<_> = guardadas
                    .iter()
                    .map(|g| aceptado(&datos.join(g), &antes, true))
                    .collect();
                assert!(
                    estados.iter().any(Result::is_ok) || !tiene_que_haber,
                    "sin la copia previa: {estados:?}"
                );
            };
            if hay.clone().sin_lo_propio() == nueva {
                revisar_copias(true);
                quedo_nueva += 1;
            } else {
                assert!(hay == antes, "una mezcla");
                assert!(!termino, "atendió y no estaba");
                revisar_copias(false);
                quedo_antes += 1;
            }
            if hay == antes {
                let (salio, escrito) = Programa::arrancar(datos).cerrar();
                assert_eq!(salio.code(), Some(0), "{escrito}");
                assert!(foto(datos, BASE).0.sin_lo_propio() == nueva, "al abrir");
            } else {
                abre_igual(datos, &hay);
            }
            revisar_copias(true);
        },
    );
    println!("  la base: {quedo_antes} en la versión 1, {quedo_nueva} en la 3");
}
