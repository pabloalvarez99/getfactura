//! El disco da error a la mitad de `restaurar`, en cada una de sus operaciones. `disco/falla.c`.
use std::collections::BTreeSet;
use std::thread;

use super::disco::compilar;
use super::ordenes::*;
use super::*;

/// Una base usada y cortada, con parte solo en su `-wal`, y un respaldo de otra.
struct Escena {
    _otra: TempDir,
    _fuera: TempDir,
    respaldo: PathBuf,
    capa: PathBuf,
    antes: BTreeMap<String, Vec<u8>>,
    vieja: Foto,
    nueva: Foto,
}

/// Lo que hizo una corrida de `restaurar` con la capa puesta.
struct Corrida {
    datos: TempDir,
    bien: bool,
    dicho: String,
    pasos: Vec<String>,
}

fn escena() -> Escena {
    let [actual, otra] = [3, 5].map(|trabajos| {
        let carpeta = tempdir().expect("carpeta");
        usar(carpeta.path(), trabajos);
        carpeta
    });
    let respaldo = otra.path().join(RESPALDO);
    let texto = respaldo.to_str().expect("ruta");
    terminar_bien(&mut orden(otra.path(), &["respaldar", texto]));
    let fuera = tempdir().expect("carpeta");
    Escena {
        capa: compilar(fuera.path(), "disco/falla.c"),
        antes: archivos_de(actual.path()),
        vieja: foto(actual.path(), BASE).0,
        nueva: foto(otra.path(), BASE).0,
        respaldo,
        _otra: otra,
        _fuera: fuera,
    }
}

impl Escena {
    /// Restaura sobre una copia de la base. Fallan las operaciones de `desde` a `hasta`, y `otra`.
    fn restaurar(&self, desde: usize, hasta: usize, otra: usize) -> Corrida {
        let datos = vuelve_la_luz(&self.antes, &mut Azar(1));
        let fuera = tempdir().expect("carpeta");
        let cuenta = fuera.path().join("cuenta");
        let respaldo = self.respaldo.to_str().expect("ruta");
        let mut orden = orden(datos.path(), &["restaurar", respaldo]);
        let salida = orden
            .env("LD_PRELOAD", &self.capa)
            .env("FALLA_BASE", datos.path())
            .env("FALLA_CUENTA", &cuenta)
            .env("FALLA_DESDE", desde.to_string())
            .env("FALLA_HASTA", hasta.to_string())
            .env("FALLA_OTRA", otra.to_string())
            .output()
            .expect("correr");
        let codigo = salida.status.code();
        assert!(matches!(codigo, Some(0 | 1)), "falla {desde}: {salida:?}");
        let pasos = fs::read_to_string(&cuenta).expect("cuenta");
        Corrida {
            datos,
            bien: codigo == Some(0),
            dicho: String::from_utf8_lossy(&salida.stderr).into_owned(),
            pasos: pasos.lines().map(str::to_string).collect(),
        }
    }

    /// Las operaciones de una corrida sin fallas.
    fn pasos(&self) -> Vec<String> {
        let corrida = self.restaurar(0, 0, 0);
        assert!(corrida.bien, "{}", corrida.dicho);
        for que in ["open", "pread64", "pwrite64", "fsync", "linkat", "rename"] {
            assert!(
                corrida.pasos.iter().any(|p| p.starts_with(que)),
                "sin {que}"
            );
        }
        corrida.pasos
    }

    /// Si la base de antes está entera junto a la otra.
    fn vieja_al_lado(&self, datos: &Path) -> bool {
        let guardadas = anteriores(datos, ".antes-de-restaurar-");
        guardadas.iter().any(|g| foto(datos, g).0 == self.vieja)
    }

    /// Si nombra una copia donde la base de antes está entera.
    fn dice_donde(&self, datos: &Path, dicho: &str) -> bool {
        let guardadas = anteriores(datos, ".antes-de-restaurar-");
        guardadas.iter().any(|g| {
            let ruta = format!("'{}'", datos.join(g).display());
            dicho.contains(&ruta) && foto(datos, g).0 == self.vieja
        })
    }
}

/// Hace `cada` con los números de 1 a `total`, repartidos entre varios hilos.
fn repartir(total: usize, cada: impl Fn(usize) + Sync) {
    let hilos = thread::available_parallelism().map_or(1, |n| n.get());
    let siguiente = AtomicU32::new(1);
    thread::scope(|s| {
        for _ in 0..hilos {
            s.spawn(|| {
                loop {
                    let n = siguiente.fetch_add(1, Ordering::Relaxed) as usize;
                    if n > total {
                        return;
                    }
                    cada(n);
                }
            });
        }
    });
}

/// Un tropiezo de una sola operación, y un disco que se muere y no vuelve. En los dos, al volver el
/// disco la base es la de antes o la del respaldo, entera, y la de antes está en alguna parte.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn el_disco_falla_en_cada_paso_de_restaurar() {
    let escena = escena();
    let (vieja, nueva) = (&escena.vieja, &escena.nueva);
    assert!(vieja != nueva);
    let pasos = escena.pasos();
    let vistos = Mutex::new(BTreeSet::new());
    for (modo, muere) in [("tropieza", false), ("se muere", true)] {
        let quedaron = Mutex::new((0, 0, 0));
        repartir(pasos.len(), |desde| {
            let hasta = if muere { i32::MAX as usize } else { desde };
            let corrida = escena.restaurar(desde, hasta, 0);
            let donde = format!("{modo} en {desde}, {}: {}", pasos[desde - 1], corrida.dicho);
            let datos = corrida.datos.path();
            assert!(datos.join(BASE).exists(), "se perdió la base, {donde}");
            let hay = foto(datos, BASE).0;
            if hay == *nueva {
                assert!(
                    escena.vieja_al_lado(datos),
                    "se perdió la anterior, {donde}"
                );
                // Si ya cambió la base, no puede decir solo que no se pudo.
                assert!(
                    corrida.bien || corrida.dicho.contains("El respaldo ya está puesto"),
                    "cambió la base y no lo dijo, {donde}"
                );
                let mut quedaron = quedaron.lock().expect("cuenta");
                quedaron.1 += 1;
                quedaron.2 += usize::from(!corrida.bien);
            } else {
                assert!(hay == *vieja, "una mezcla, {donde}");
                assert!(!corrida.bien, "dijo que estaba y no está, {donde}");
                quedaron.lock().expect("cuenta").0 += 1;
            }
            // Si quedó igual que en otra falla, lo que sigue ya se probó.
            if !vistos.lock().expect("vistos").insert(archivos_de(datos)) {
                return;
            }
            abre_igual(datos, &hay);
            assert_eq!(restaurar(datos, &escena.respaldo), Ok(true), "{donde}");
            assert!(foto(datos, BASE).0 == *nueva, "{donde}");
        });
        let (como_antes, como_respaldo, avisos) = quedaron.into_inner().expect("cuenta");
        println!(
            "El disco {modo} al restaurar, en cada una de {} operaciones: {como_antes} como \
             antes, {como_respaldo} como el respaldo, {avisos} de ellas con aviso.",
            pasos.len()
        );
        assert!(como_antes > 0 && como_respaldo > 0, "{modo}");
    }
}

/// Dos fallas separadas: una en cualquier paso que no impida seguir, y otra en cada paso desde que
/// el `-wal` se empieza a quitar hasta poner la base nueva. La segunda es un tropiezo, o el disco
/// se muere ahí. La base queda como la de antes o como el respaldo, entera; si el disco no dejó
/// ninguna de las dos, el error dice dónde está la de antes.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn el_disco_falla_dos_veces_al_restaurar() {
    let escena = escena();
    let (quita, pone) = (format!("unlink /{BASE}-wal"), format!("rename /{BASE}"));
    let cuenta = Mutex::new(BTreeMap::<_, usize>::new());
    let malos = Mutex::new(vec![]);
    let revisar = |primera: usize, segunda: usize, muere: bool, paso: &str| {
        let hasta = if muere { i32::MAX as usize } else { segunda };
        let dos = escena.restaurar(segunda, hasta, primera);
        let datos = dos.datos.path();
        let hay = std::panic::catch_unwind(|| foto(datos, BASE).0).ok();
        let queda = if hay.as_ref() == Some(&escena.vieja) && !dos.bien {
            "como antes"
        } else if hay.as_ref() == Some(&escena.nueva) && dos.bien && escena.vieja_al_lado(datos) {
            "como el respaldo"
        } else if !dos.bien && escena.dice_donde(datos, &dos.dicho) && muere {
            "dice dónde está la de antes"
        } else {
            let donde = format!(
                "{primera} y {segunda}, {paso}, muere: {muere}, {}",
                dos.dicho
            );
            malos.lock().expect("malos").push(donde);
            "mal"
        };
        *cuenta
            .lock()
            .expect("cuenta")
            .entry((muere, queda))
            .or_default() += 1;
    };
    repartir(escena.pasos().len(), |primera| {
        // Con la primera falla cambian los números: se busca dónde quedaron los demás pasos.
        let una = escena.restaurar(primera, primera, 0).pasos;
        let despues = |paso: &str| {
            let hallado = una.iter().skip(primera).position(|p| *p == paso);
            hallado.map(|i| i + primera)
        };
        let Some(hasta) = despues(&pone) else {
            return;
        };
        let desde = despues(&quita).unwrap_or(hasta);
        for (i, paso) in una.iter().enumerate().take(hasta + 1).skip(desde) {
            revisar(primera, i + 1, false, paso);
            revisar(primera, i + 1, true, paso);
        }
    });
    let malos = malos.into_inner().expect("malos");
    let cuenta = cuenta.into_inner().expect("cuenta");
    println!("Dos fallas del disco al restaurar (si muere, cómo queda): {cuenta:?}");
    assert!(malos.is_empty(), "{} mal: {:?}", malos.len(), malos.first());
    assert!(cuenta.contains_key(&(true, "dice dónde está la de antes")));
}

/// Corre `tarea` sobre una copia de esa carpeta. Fallan las operaciones de `desde` a `hasta`.
fn con_fallas<T>(
    antes: &BTreeMap<String, Vec<u8>>,
    capa: &Path,
    (desde, hasta): (usize, usize),
    tarea: impl FnOnce(&Path, &dyn Fn(&mut std::process::Command)) -> T,
) -> (TempDir, Vec<String>, T) {
    let datos = vuelve_la_luz(antes, &mut Azar(1));
    let fuera = tempdir().expect("carpeta");
    let cuenta = fuera.path().join("cuenta");
    let hecho = tarea(datos.path(), &|orden| {
        orden
            .env("LD_PRELOAD", capa)
            .env("FALLA_BASE", datos.path())
            .env("FALLA_CUENTA", &cuenta)
            .env("FALLA_DESDE", desde.to_string())
            .env("FALLA_HASTA", hasta.to_string());
    });
    let pasos = fs::read_to_string(&cuenta).expect("cuenta");
    (datos, pasos.lines().map(str::to_string).collect(), hecho)
}

/// Un respaldo con su nombre está entero, haya dicho lo que haya dicho; y la base no cambia.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn el_disco_falla_en_cada_paso_de_respaldar() {
    let escena = escena();
    let respaldar = |rango| {
        con_fallas(&escena.antes, &escena.capa, rango, |datos, capa| {
            let destino = datos.join(RESPALDO);
            let mut orden = orden(datos, &["respaldar", destino.to_str().expect("ruta")]);
            capa(&mut orden);
            orden.output().expect("correr")
        })
    };
    let pasos = respaldar((0, 0)).1;
    let malos = Mutex::new(vec![]);
    let listos = AtomicU32::new(0);
    repartir(pasos.len() * 2, |n| {
        let (desde, muere) = (n.div_ceil(2), n % 2 == 0);
        let hasta = if muere { i32::MAX as usize } else { desde };
        let (datos, _, salida) = respaldar((desde, hasta));
        let datos = datos.path();
        let bien = salida.status.code() == Some(0);
        let destino = datos.join(RESPALDO);
        listos.fetch_add(u32::from(bien), Ordering::Relaxed);
        let limpio = tempdir().expect("limpio");
        let entero = destino.exists()
            && restaurar(limpio.path(), &destino) == Ok(true)
            && foto(limpio.path(), BASE).0 == escena.vieja;
        if foto(datos, BASE).0 != escena.vieja || (bien || destino.exists()) && !entero {
            let paso = &pasos[desde - 1];
            malos
                .lock()
                .expect("malos")
                .push(format!("{desde} {paso} {muere}: {salida:?}"));
        }
    });
    let malos = malos.into_inner().expect("malos");
    println!(
        "Respaldar: {} operaciones, {listos:?} de {} quedaron listos",
        pasos.len(),
        pasos.len() * 2
    );
    assert!(malos.is_empty(), "{} mal: {:?}", malos.len(), malos.first());
}

/// La base queda en la versión 1 o en la 4, entera; y si quedó en la 4, está la copia previa.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn el_disco_falla_en_cada_paso_de_cambiar_de_version() {
    let v1 = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/storage/tests/respaldos/v1.respaldo"
    );
    let antes = BTreeMap::from([(BASE.to_string(), fs::read(v1).expect("leer"))]);
    let fuera = tempdir().expect("carpeta");
    let capa = compilar(fuera.path(), "disco/falla.c");
    let abrir = |rango| {
        con_fallas(&antes, &capa, rango, |datos, capa| {
            let mut orden = orden(datos, &["--puerto", "0"]);
            capa(&mut orden);
            Programa::lanzar(&mut orden).map(|programa| programa.matar())
        })
    };
    let (sana, pasos, _) = abrir((0, 0));
    let nueva = foto(sana.path(), BASE).0.sin_lo_propio();
    let vieja = foto(vuelve_la_luz(&antes, &mut Azar(1)).path(), BASE).0;
    assert_eq!((vieja.version, nueva.version), (1, 5));
    let malos = Mutex::new(vec![]);
    let cuenta = Mutex::new(BTreeMap::<_, usize>::new());
    repartir(pasos.len() * 2, |n| {
        let (desde, muere) = (n.div_ceil(2), n % 2 == 0);
        let hasta = if muere { i32::MAX as usize } else { desde };
        let (datos, _, abrio) = abrir((desde, hasta));
        let datos = datos.path();
        let hay = foto(datos, BASE).0.sin_lo_propio();
        let con_copia = anteriores(datos, ".antes-de-v5")
            .iter()
            .any(|g| foto(datos, g).0 == vieja);
        *cuenta
            .lock()
            .expect("cuenta")
            .entry((hay.version, abrio.is_ok(), con_copia))
            .or_default() += 1;
        if !(hay == vieja && abrio.is_err() || hay == nueva && con_copia) {
            let paso = &pasos[desde - 1];
            malos.lock().expect("malos").push(format!(
                "{desde} {paso} {muere} v{} copia {con_copia}: {abrio:?}",
                hay.version
            ));
        }
    });
    let malos = malos.into_inner().expect("malos");
    println!(
        "Cambiar de versión, {} operaciones (versión, abrió, con copia): {:?}",
        pasos.len(),
        cuenta.into_inner().expect("cuenta")
    );
    assert!(malos.is_empty(), "{} mal: {:#?}", malos.len(), malos);
}

/// Una falla del disco no es un nombre libre: si no se sabe, no se escribe.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn si_no_se_puede_mirar_un_nombre_no_se_pisa() {
    let mut escena = escena();
    escena.antes.insert(RESPALDO.into(), b"ajeno".to_vec());
    // No deja mirar el destino ni enlazarlo: solo quedaría cambiarle el nombre encima.
    let fallan = format!("statx /{RESPALDO}\nlinkat /{RESPALDO}\n");
    let (datos, pasos, salida) = con_fallas(&escena.antes, &escena.capa, (0, 0), |datos, capa| {
        let destino = datos.join(RESPALDO);
        let mut orden = orden(datos, &["respaldar", destino.to_str().expect("ruta")]);
        capa(&mut orden);
        orden
            .env("FALLA_SIEMPRE", &fallan)
            .output()
            .expect("correr")
    });
    assert!(pasos.contains(&format!("statx /{RESPALDO}")), "{pasos:?}");
    let quedo = fs::read(datos.path().join(RESPALDO)).expect("leer");
    assert!(quedo == b"ajeno", "pisó un archivo: {salida:?}");
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
}

/// La base está tras un enlace, y su candado va junto a la de verdad. Si no se puede ver que es un
/// enlace, no se abre: con otro candado, dos programas usarían la misma base.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn si_no_se_puede_mirar_la_base_no_se_abre_con_otro_candado() {
    let escena = escena();
    let verdadera = vuelve_la_luz(&escena.antes, &mut Azar(1));
    let sin_nada = BTreeMap::new();
    let (datos, _, abrio) = con_fallas(&sin_nada, &escena.capa, (0, 0), |datos, capa| {
        std::os::unix::fs::symlink(verdadera.path().join(BASE), datos.join(BASE)).expect("enlace");
        let mut orden = orden(datos, &["--puerto", "0"]);
        capa(&mut orden);
        orden.env("FALLA_SIEMPRE", format!("statx /{BASE}\n"));
        Programa::lanzar(&mut orden).map(|programa| programa.matar())
    });
    assert!(abrio.is_err(), "abrió sin saber");
    assert!(!datos.path().join(format!("{BASE}.candado")).exists());
}

/// El disco cambia el nombre y dice que falló: la base ya es la del respaldo. Lo de antes no se le
/// puede devolver, y si el cambio quedó asentado no se dice que no se pudo.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn el_cambio_de_nombre_se_hizo_y_el_disco_dijo_que_no() {
    let escena = escena();
    let recuperar = |primera: usize, desde: usize, hecha: bool| {
        let hasta = i32::MAX as usize;
        let respaldo = escena.respaldo.to_str().expect("ruta");
        con_fallas(
            &escena.antes,
            &escena.capa,
            (desde, hasta),
            |datos, capa| {
                let mut orden = orden(datos, &["restaurar", respaldo]);
                capa(&mut orden);
                orden.env("FALLA_OTRA", primera.to_string());
                if hecha {
                    orden.env("FALLA_HECHA", datos.join(BASE));
                }
                orden.output().expect("correr")
            },
        )
    };
    let nunca = i32::MAX as usize;
    let con_wal = AtomicU32::new(0);
    // Sin otra falla, y con cada una que deja el `-wal` sin juntar: ese es el que no puede volver.
    repartir(escena.pasos().len() + 1, |n| {
        let primera = n - 1;
        let pasos = recuperar(primera, nunca, false).1;
        let copia_wal = |p: &String| p.starts_with("linkat") && p.ends_with("-wal");
        let pone = pasos.iter().rposition(|p| *p == format!("rename /{BASE}"));
        let Some(pone) = pone.filter(|_| primera == 0 || pasos.iter().any(copia_wal)) else {
            return;
        };
        con_wal.fetch_add(u32::from(primera > 0), Ordering::Relaxed);
        // Después el disco sigue bien, no deja mirar qué pasó, o no deja asentarlo.
        for (desde, dice) in [
            (nunca, ""),
            (pone + 2, "no se sabe si el respaldo quedó puesto"),
            (pone + 3, "El respaldo ya está puesto"),
        ] {
            let (datos, _, salida) = recuperar(primera, desde, true);
            let datos = datos.path();
            let donde = format!("{primera} y {desde}: {salida:?}");
            assert!(
                foto(datos, BASE).0 == escena.nueva,
                "no es la nueva, {donde}"
            );
            assert!(
                escena.vieja_al_lado(datos),
                "se perdió la anterior, {donde}"
            );
            let dicho = String::from_utf8_lossy(&salida.stderr);
            if dice.is_empty() {
                assert_eq!(salida.status.code(), Some(0), "{donde}");
            } else {
                assert_eq!(salida.status.code(), Some(1), "{donde}");
                assert!(dicho.contains(dice), "{donde}");
                assert!(escena.dice_donde(datos, &dicho), "no dice dónde, {donde}");
            }
        }
    });
    assert!(con_wal.into_inner() > 0, "ninguna dejó el -wal sin juntar");
}

/// Si el disco no deja juntar el `-wal`, se para ahí: ni siquiera se copia la base al lado.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: el disco falla con LD_PRELOAD"
)]
fn si_no_se_puede_juntar_el_wal_no_se_toca_nada() {
    let escena = escena();
    let pasos = escena.pasos();
    // Al terminar de juntarlo, SQLite lo borra.
    let junto = pasos
        .iter()
        .position(|p| *p == format!("unlink /{BASE}-wal"));
    let juntan: Vec<_> = (1..=junto.expect("que lo junte"))
        .filter(|n| {
            ["pwrite64", "fsync"]
                .map(|que| format!("{que} /{BASE}"))
                .contains(&pasos[n - 1])
        })
        .collect();
    assert!(juntan.len() > 1, "{pasos:?}");
    repartir(juntan.len(), |i| {
        let n = juntan[i - 1];
        let corrida = escena.restaurar(n, n, 0);
        let (datos, paso) = (corrida.datos.path(), &pasos[n - 1]);
        assert!(!corrida.bien, "siguió como si nada, {n} {paso}");
        assert!(
            corrida.dicho.contains("No se pudo usar el disco"),
            "{}",
            corrida.dicho
        );
        assert!(
            anteriores(datos, ".antes-de-restaurar-").is_empty(),
            "{n} {paso}"
        );
        assert!(foto(datos, BASE).0 == escena.vieja, "{n} {paso}");
    });
}
