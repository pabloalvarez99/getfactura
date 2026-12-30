#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use getfactura_fiscal::Tipo::{self, Boleta, Factura};
use tempfile::TempDir;

use super::*;
use crate::pruebas_comun::*;
use crate::testigo::pruebas::{como_de_otro_equipo, fallando, mirar_testigo};
use crate::testigo::{Paso, TESTIGO};
use crate::{Emision, ErrorAlmacen};

const RUT: &str = "76123456-0";

fn sin_espacio() -> ErrorAlmacen {
    ErrorAlmacen::SinEspacio("lleno".into())
}

fn lleno() -> Result<(), ErrorAlmacen> {
    Err(sin_espacio())
}

/// Una base con folios y `n` boletas, cerrada.
fn con_boletas(n: u32) -> (TempDir, PathBuf) {
    let (dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", RUT);
    almacen.pedir_folios("e", Boleta, 100, AHORA).unwrap();
    emitir_hasta(&almacen, n);
    (dir, ruta)
}

fn boleta(n: u32) -> Emision {
    emision(&n.to_string(), Boleta)
}

fn emitir_hasta(almacen: &Almacen, n: u32) {
    for n in 1..=n {
        assert_eq!(emitir(almacen, n), Ok((n, false)));
    }
}

/// Folio y si era repetido.
fn emitir(almacen: &Almacen, n: u32) -> Result<(u32, bool), ErrorAlmacen> {
    let hecho = almacen.emitir("e", &boleta(n), AHORA)?;
    Ok((hecho.valor.folio, hecho.repetido))
}

fn listados(almacen: &Almacen) -> Vec<u32> {
    let pagina = almacen.documentos("e", None, "", 1).unwrap();
    pagina.datos.iter().map(|d| d.folio).collect()
}

fn usado(tipo: Tipo, folio: u32) -> UltimoFolio {
    UltimoFolio {
        rut: RUT.into(),
        tipo,
        folio,
    }
}

fn perdidos(almacen: &Almacen) -> Vec<(u32, u32, u32, String)> {
    let con = almacen.con();
    let mut consulta = con
        .prepare("SELECT tipo, desde, hasta, motivo FROM folios_perdidos ORDER BY tipo, desde")
        .unwrap();
    let filas = consulta.query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)));
    filas.unwrap().map(Result::unwrap).collect()
}

fn al_lado(ruta: &Path, sufijo: &str) -> PathBuf {
    PathBuf::from(format!("{}{sufijo}", ruta.display()))
}

/// Está en pausa: lo dice, se ve todo y no se emite. Devuelve lo conocido.
fn en_pausa(almacen: &Almacen, pista: &str) -> Vec<UltimoFolio> {
    let pausa = almacen.pausa().unwrap().expect("pausa");
    assert!(pausa.mensaje.contains("Dinos el último folio"), "{pausa:?}");
    assert!(pausa.mensaje.contains(pista), "{pausa:?}");
    assert_eq!(emitir(almacen, 9999), Err(ErrorAlmacen::EnPausa));
    let mas = almacen.pedir_folios("e", Boleta, 5, AHORA);
    assert_eq!(mas, Err(ErrorAlmacen::EnPausa));
    let id = &almacen.documentos("e", None, "", 1).unwrap().datos[0].id;
    assert!(!almacen.documento_xml("e", id).unwrap().is_empty());
    usados_en(&pausa)
}

/// Lo conocido, sin de quién es ni lo que no se ha usado.
fn usados_en(pausa: &Pausa) -> Vec<UltimoFolio> {
    let ultimos = pausa.conocidos.iter().map(|c| c.ultimo.clone());
    ultimos.filter(|u| u.folio > 0).collect()
}

/// El disco se llena en cada escritura del testigo, y en cada punto se corta y se abre de nuevo.
#[test]
fn cortes_y_disco_lleno_en_cada_paso() {
    for paso in [
        Paso::Preparar,
        Paso::Confirmar,
        Paso::Terminar,
        Paso::Entregar,
    ] {
        for reabre in [false, true] {
            let (dir, ruta) = con_boletas(2);
            let mut almacen = abrir(&ruta);
            let confirmo = matches!(paso, Paso::Terminar | Paso::Entregar);
            let error = fallando(paso, lleno, || emitir(&almacen, 3)).unwrap_err();
            if !confirmo {
                assert_eq!(error, sin_espacio());
            } else {
                assert_eq!(error, ErrorAlmacen::SinTerminar("lleno".into()));
                // Mientras el disco siga lleno, ese documento no existe para nadie.
                fallando(Paso::Terminar, lleno, || {
                    assert_eq!(listados(&almacen), [2, 1]);
                    let id = testigo::ultimo_documento(&almacen.con()).unwrap().unwrap();
                    let nada = ErrorAlmacen::NoEncontrado;
                    assert_eq!(almacen.documento("e", &id).unwrap_err(), nada);
                    assert_eq!(almacen.documento_xml("e", &id).unwrap_err(), nada);
                    for n in [3, 4] {
                        let error = emitir(&almacen, n).unwrap_err();
                        assert!(matches!(error, ErrorAlmacen::SinTerminar(_)), "{error:?}");
                    }
                    let respaldo = dir.path().join("r.respaldo");
                    let error = almacen.respaldar(&respaldo).unwrap_err();
                    assert!(matches!(error, ErrorAlmacen::SinTerminar(_)), "{error:?}");
                    assert!(!respaldo.exists());
                });
            }
            if reabre {
                drop(almacen);
                if paso == Paso::Terminar {
                    assert_eq!(mirar_testigo(&ruta), Some((true, true, vec![3])));
                    // Abre también con el disco todavía lleno.
                    let abierta = fallando(paso, lleno, || {
                        let almacen = abrir(&ruta);
                        assert_eq!(almacen.pausa().unwrap(), None);
                        assert_eq!(listados(&almacen), [2, 1]);
                        almacen
                    });
                    assert_eq!(listados(&abierta), [3, 2, 1]);
                }
                almacen = abrir(&ruta);
            }
            assert_eq!(almacen.pausa().unwrap(), None, "{paso:?}");
            // La misma clave: el que quedó, o uno nuevo con el folio que seguía libre.
            assert_eq!(emitir(&almacen, 3), Ok((3, confirmo)), "{paso:?}");
            assert_eq!(emitir(&almacen, 4), Ok((4, false)));
            assert_eq!(listados(&almacen), [4, 3, 2, 1]);
            assert_eq!(mirar_testigo(&ruta), Some((true, false, vec![4])));
            assert_eq!(perdidos(&almacen), []);
        }
    }
}

#[test]
fn una_base_vieja_en_el_mismo_archivo_pausa() {
    let (_dir, ruta) = con_boletas(2);
    let vieja = fs::read(&ruta).unwrap();
    let almacen = abrir(&ruta);
    emitir(&almacen, 3).unwrap();
    drop(almacen);
    let nueva = fs::read(&ruta).unwrap();
    // `write` conserva el archivo, y con él su inodo.
    fs::write(&ruta, vieja).unwrap();
    let almacen = abrir(&ruta);
    assert_eq!(en_pausa(&almacen, ""), [usado(Boleta, 3)]);
    // Las claves de antes siguen respondiendo.
    assert_eq!(emitir(&almacen, 2), Ok((2, true)));
    drop(almacen);
    // Y al volver la buena, sigue.
    fs::write(&ruta, nueva).unwrap();
    let almacen = abrir(&ruta);
    assert_eq!(almacen.pausa().unwrap(), None);
    assert_eq!(emitir(&almacen, 4), Ok((4, false)));
}

/// Reanudar también cambia la marca: la misma copia vieja, puesta de nuevo, no pasa por buena.
#[test]
fn volver_a_la_copia_que_ya_se_reanudo_pausa_de_nuevo() {
    let (_dir, ruta) = con_boletas(2);
    let vieja = fs::read(&ruta).unwrap();
    emitir(&abrir(&ruta), 3).unwrap();
    fs::write(&ruta, &vieja).unwrap();
    let almacen = abrir(&ruta);
    almacen.reanudar(&[usado(Boleta, 3)], AHORA).unwrap();
    drop(almacen);
    fs::write(&ruta, &vieja).unwrap();
    assert_eq!(en_pausa(&abrir(&ruta), ""), [usado(Boleta, 3)]);
}

#[test]
fn una_carpeta_copiada_pausa_y_la_original_sigue() {
    let (dir, ruta) = con_boletas(2);
    let copia = dir.path().join("copia").join("g.db");
    fs::create_dir_all(al_lado(&copia, TESTIGO)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let privada = fs::Permissions::from_mode(0o700);
        fs::set_permissions(copia.parent().unwrap(), privada).unwrap();
    }
    for parte in ["", ".llave", ".testigo/testigo"] {
        fs::copy(al_lado(&ruta, parte), al_lado(&copia, parte)).unwrap();
    }
    let otra = abrir(&copia);
    let conocidos = en_pausa(&otra, "si la otra copia todavía se usa");
    assert_eq!(conocidos, [usado(Boleta, 2)]);
    let almacen = abrir(&ruta);
    assert_eq!(almacen.pausa().unwrap(), None);
    assert_eq!(emitir(&almacen, 3), Ok((3, false)));
    // Aunque la original ya no exista: lo dice la persona.
    otra.reanudar(&[usado(Boleta, 3)], AHORA).unwrap();
    assert_eq!(emitir(&otra, 4), Ok((4, false)));
}

#[test]
fn sin_testigo_danado_o_de_otro_equipo_pausa() {
    type Cambio = fn(&Path);
    let casos: [(&str, Cambio); 4] = [
        ("falta", |r| {
            fs::remove_dir_all(al_lado(r, TESTIGO)).unwrap()
        }),
        ("dañado", |r| {
            let archivo = al_lado(r, TESTIGO).join("testigo");
            let mut bytes = fs::read(&archivo).unwrap();
            bytes[30] ^= 1;
            fs::write(archivo, bytes).unwrap();
        }),
        ("otro equipo", como_de_otro_equipo),
        ("otro archivo", |r| {
            let nueva = al_lado(r, ".otra");
            fs::copy(r, &nueva).unwrap();
            fs::rename(nueva, r).unwrap();
        }),
    ];
    for (nombre, cambiar) in casos {
        let (_dir, ruta) = con_boletas(2);
        cambiar(&ruta);
        let almacen = abrir(&ruta);
        let conocidos = en_pausa(&almacen, "No sigas si la otra copia");
        assert_eq!(conocidos, [usado(Boleta, 2)], "{nombre}");
        // Abrir de nuevo no la quita: solo reanudar.
        drop(almacen);
        let almacen = abrir(&ruta);
        en_pausa(&almacen, "");
        almacen.reanudar(&[usado(Boleta, 2)], AHORA).unwrap();
        assert_eq!(emitir(&almacen, 3), Ok((3, false)), "{nombre}");
        drop(almacen);
        assert_eq!(abrir(&ruta).pausa().unwrap(), None, "{nombre}");
    }
}

/// Si borran la base, sus folios no vuelven a salir en la que se cree después.
#[test]
fn una_base_nueva_donde_habia_otra_no_repite_sus_folios() {
    let (_dir, ruta) = con_boletas(3);
    fs::remove_file(&ruta).unwrap();
    let almacen = abrir(&ruta);
    let pausa = almacen.pausa().unwrap().unwrap();
    assert_eq!(usados_en(&pausa), [usado(Boleta, 3)]);
    // El RUT todavía no tiene empresa en esta base.
    almacen.reanudar(&[usado(Boleta, 3)], AHORA).unwrap();
    empresa(&almacen, "e", RUT);
    let rango = almacen.pedir_folios("e", Boleta, 10, AHORA).unwrap();
    assert_eq!((rango.desde, rango.hasta), (4, 13));
    assert_eq!(emitir(&almacen, 1), Ok((4, false)));
}

#[test]
fn reanudar_pide_lo_que_se_sabe_y_anota_lo_que_salta() {
    let (_dir, ruta) = con_boletas(2);
    let almacen = abrir(&ruta);
    let error = almacen.reanudar(&[], AHORA).unwrap_err();
    assert!(error.to_string().contains("No hay nada que reanudar"));
    almacen.pedir_folios("e", Boleta, 50, AHORA).unwrap();
    almacen.pedir_folios("e", Factura, 10, AHORA).unwrap();
    drop(almacen);
    fs::remove_dir_all(al_lado(&ruta, TESTIGO)).unwrap();

    let almacen = abrir(&ruta);
    for (dichos, pista) in [
        (vec![], "boleta del RUT 76123456-0 tiene que ser 2 o más"),
        (vec![usado(Boleta, 1)], "2 o más"),
        (vec![usado(Factura, 5)], "2 o más"),
        (vec![usado(Boleta, 1_000_000_000)], "demasiado grande"),
    ] {
        let error = almacen.reanudar(&dichos, AHORA).unwrap_err();
        assert!(matches!(error, ErrorAlmacen::Invalido(_)), "{error:?}");
        assert!(error.to_string().contains(pista), "{error}");
        en_pausa(&almacen, "");
        assert_eq!(perdidos(&almacen), []);
    }
    // Boletas: del 3 al 110, que toma un pedazo del segundo rango. Facturas: más allá del último.
    let dichos = [usado(Boleta, 110), usado(Factura, 25)];
    almacen.reanudar(&dichos, AHORA).unwrap();
    let motivo = || "sin_testigo".to_string();
    assert_eq!(
        perdidos(&almacen),
        [
            (33, 1, 10, motivo()),
            (33, 11, 25, motivo()),
            (39, 3, 100, motivo()),
            (39, 101, 110, motivo()),
        ]
    );
    assert_eq!(emitir(&almacen, 3), Ok((111, false)));
    let rango = almacen.pedir_folios("e", Factura, 10, AHORA).unwrap();
    assert_eq!(rango.desde, 26);
}

/// Se corta entre confirmar la base y escribir el testigo: vuelve a la pausa, y se puede repetir.
#[test]
fn un_corte_a_mitad_de_reanudar_vuelve_a_pausar() {
    for reabre in [false, true] {
        let (_dir, ruta) = con_boletas(2);
        fs::remove_dir_all(al_lado(&ruta, TESTIGO)).unwrap();
        let mut almacen = abrir(&ruta);
        let dichos = [usado(Boleta, 5)];
        let error = fallando(Paso::Terminar, lleno, || almacen.reanudar(&dichos, AHORA));
        assert_eq!(error, Err(ErrorAlmacen::SinTerminar("lleno".into())));
        if reabre {
            drop(almacen);
            almacen = abrir(&ruta);
        }
        assert_eq!(en_pausa(&almacen, ""), dichos);
        almacen.reanudar(&dichos, AHORA).unwrap();
        assert_eq!(perdidos(&almacen).len(), 1);
        assert_eq!(emitir(&almacen, 3), Ok((6, false)));
    }
}

/// Recuperar siempre pausa. Lo que sabía la base reemplazada cuenta, también si el testigo falta.
#[test]
fn recuperar_un_respaldo_pausa_y_recuerda_la_base_reemplazada() {
    for con_testigo in [true, false] {
        let (dir, ruta) = con_boletas(2);
        let respaldo = dir.path().join("r.respaldo");
        let almacen = abrir(&ruta);
        almacen.respaldar(&respaldo).unwrap();
        emitir(&almacen, 3).unwrap();
        emitir(&almacen, 4).unwrap();
        drop(almacen);
        if !con_testigo {
            fs::remove_dir_all(al_lado(&ruta, TESTIGO)).unwrap();
        }
        let ahora = AHORA.unix_timestamp();
        Almacen::restaurar_prueba(&respaldo, &ruta, ahora).unwrap();
        // De nuevo, sin haber abierto: lo sabido no se olvida.
        let hecho = Almacen::restaurar_prueba(&respaldo, &ruta, ahora).unwrap();
        fs::remove_file(hecho.anterior.unwrap()).unwrap();
        let almacen = abrir(&ruta);
        assert_eq!(en_pausa(&almacen, ""), [usado(Boleta, 4)]);
        assert_eq!(listados(&almacen), [2, 1]);
        almacen.reanudar(&[usado(Boleta, 4)], AHORA).unwrap();
        assert_eq!(perdidos(&almacen), [(39, 3, 4, "respaldo".into())]);
        assert_eq!(emitir(&almacen, 5), Ok((5, false)));
        drop(almacen);
        assert_eq!(abrir(&ruta).pausa().unwrap(), None);
    }
}

/// Aunque no haya cambiado nada desde el respaldo, y aunque la base de ahora esté dañada.
#[test]
fn recuperar_pausa_tambien_sin_cambios_o_con_la_base_danada() {
    let (dir, ruta) = con_boletas(2);
    let respaldo = dir.path().join("r.respaldo");
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    let ahora = AHORA.unix_timestamp();
    Almacen::restaurar_prueba(&respaldo, &ruta, ahora).unwrap();
    let almacen = abrir(&ruta);
    assert_eq!(en_pausa(&almacen, ""), [usado(Boleta, 2)]);
    almacen.reanudar(&[usado(Boleta, 2)], AHORA).unwrap();
    assert_eq!(emitir(&almacen, 3), Ok((3, false)));
    drop(almacen);
    let mut bytes = fs::read(&ruta).unwrap();
    bytes[4096..].fill(0xFF);
    fs::write(&ruta, bytes).unwrap();
    Almacen::restaurar_prueba(&respaldo, &ruta, ahora).unwrap();
    // Lo sabe el testigo.
    assert_eq!(en_pausa(&abrir(&ruta), ""), [usado(Boleta, 3)]);
}

/// Ni un respaldo ni la copia de `restaurar` llevan un documento que no se había podido entregar
/// sin completarlo antes.
#[test]
fn las_copias_completan_antes_lo_pendiente() {
    let cortar = || {
        let (dir, ruta) = con_boletas(2);
        let sano = dir.path().join("sano.respaldo");
        Almacen::respaldar_archivo(&ruta, &sano).unwrap();
        let almacen = abrir(&ruta);
        fallando(Paso::Terminar, lleno, || emitir(&almacen, 3)).unwrap_err();
        (dir, ruta, sano, almacen)
    };
    let preparando = |ruta: &Path| mirar_testigo(ruta).unwrap().1;

    // Con el programa cerrado, `respaldar` lo completa.
    let (dir, ruta, _, almacen) = cortar();
    drop(almacen);
    let respaldo = dir.path().join("r.respaldo");
    let error = fallando(Paso::Terminar, lleno, || {
        Almacen::respaldar_archivo(&ruta, &respaldo).unwrap_err()
    });
    assert_eq!(error, sin_espacio());
    assert!(!respaldo.exists() && preparando(&ruta));
    Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();
    assert!(respaldo.exists() && !preparando(&ruta));

    // Con el programa abierto, espera a que él lo haga.
    let (dir, ruta, _, almacen) = cortar();
    let respaldo = dir.path().join("r.respaldo");
    std::thread::scope(|hilos| {
        let otro = hilos.spawn(|| Almacen::respaldar_archivo(&ruta, &respaldo));
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(!respaldo.exists() && !otro.is_finished());
        assert_eq!(listados(&almacen), [3, 2, 1]);
        otro.join().unwrap().unwrap();
    });
    assert!(respaldo.exists());

    // `restaurar`: si no puede, no cambia nada.
    let (_dir, ruta, sano, almacen) = cortar();
    drop(almacen);
    let antes = fs::read(&ruta).unwrap();
    let ahora = AHORA.unix_timestamp();
    let error = fallando(Paso::Terminar, lleno, || {
        Almacen::restaurar_prueba(&sano, &ruta, ahora).unwrap_err()
    });
    assert_eq!(error, sin_espacio());
    assert_eq!(fs::read(&ruta).unwrap(), antes);
    let anterior = Almacen::restaurar_prueba(&sano, &ruta, ahora)
        .unwrap()
        .anterior;
    assert!(anterior.is_some() && !preparando(&ruta));
    assert_eq!(en_pausa(&abrir(&ruta), ""), [usado(Boleta, 3)]);
}

/// Otro equipo, o la llave perdida: se ve todo, y al reanudar se empieza con llaves nuevas.
#[test]
fn sin_su_llave_se_pausa_y_se_sigue_con_otras() {
    for ajena in [false, true] {
        let (_dir, ruta) = con_boletas(2);
        let archivo = al_lado(&ruta, ".llave");
        let suya = fs::read(&archivo).unwrap();
        fs::remove_file(&archivo).unwrap();
        if ajena {
            fs::write(&archivo, [7; 32]).unwrap();
        }
        let almacen = abrir(&ruta);
        assert_eq!(
            en_pausa(&almacen, "no abre lo que había"),
            [usado(Boleta, 2)]
        );
        // Con la suya de vuelta, no se perdió nada.
        drop(almacen);
        fs::remove_file(&archivo).ok();
        fs::write(&archivo, suya).unwrap();
        assert_eq!(abrir(&ruta).pausa().unwrap(), None);

        // Una dañada no se da por perdida.
        fs::write(&archivo, [1; 5]).unwrap();
        let almacen = abrir(&ruta);
        let dichos = [usado(Boleta, 2)];
        let error = almacen.reanudar(&dichos, AHORA).unwrap_err().to_string();
        assert!(error.contains("está dañada"), "{error}");
        fs::remove_file(&archivo).unwrap();
        if ajena {
            fs::write(&archivo, [7; 32]).unwrap();
        }
        almacen.reanudar(&dichos, AHORA).unwrap();
        assert_eq!(perdidos(&almacen), [(39, 3, 100, "sin_llave".into())]);
        assert_eq!(emitir(&almacen, 3), Err(ErrorAlmacen::SinFolios(Boleta)));
        let rango = almacen.pedir_folios("e", Boleta, 10, AHORA).unwrap();
        assert_eq!(rango.desde, 101);
        assert_eq!(emitir(&almacen, 3), Ok((101, false)));
        assert_eq!(fs::read(&archivo).unwrap() == [7; 32], ajena);
        // Las de antes quedan sin su llave privada, y sus documentos se ven.
        let (viejas, con_llave): (i64, i64) = almacen
            .con()
            .query_row(
                "SELECT sum(vigente = 0), sum(llave_cifrada IS NOT NULL) FROM autoridades_prueba",
                [],
                |f| Ok((f.get(0)?, f.get(1)?)),
            )
            .unwrap();
        assert_eq!((viejas, con_llave), (1, 1));
        assert_eq!(listados(&almacen), [101, 2, 1]);
        drop(almacen);
        assert_eq!(abrir(&ruta).pausa().unwrap(), None);
    }
}

/// Un disco de verdad, chico, que se llena justo antes de la segunda escritura.
#[cfg(target_os = "linux")]
#[test]
fn un_disco_lleno_de_verdad_en_la_segunda_escritura() {
    const VARIABLE: &str = "GETFACTURA_DISCO_CHICO";
    let Some(disco) = std::env::var_os(VARIABLE) else {
        // Se corre a sí misma dentro de un disco en memoria que existe solo para ella.
        let carpeta = tempfile::tempdir().unwrap();
        let montar =
            format!(r#"mount -t tmpfs -o size=4m,mode=700 chico "${VARIABLE}" && exec "$@""#);
        let salida = std::process::Command::new("unshare")
            .args([
                "--user",
                "--map-root-user",
                "--mount",
                "sh",
                "-c",
                &montar,
                "sh",
            ])
            .arg(std::env::current_exe().unwrap())
            .args(["un_disco_lleno_de_verdad", "--nocapture"])
            .env(VARIABLE, carpeta.path())
            .output()
            .unwrap();
        let dicho = String::from_utf8_lossy(&salida.stdout);
        let sirvio = salida.status.success() && dicho.contains("1 passed");
        assert!(sirvio, "{dicho}{}", String::from_utf8_lossy(&salida.stderr));
        return;
    };
    let disco = PathBuf::from(disco);
    let ruta = disco.join("datos").join("g.db");
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", RUT);
    almacen.pedir_folios("e", Boleta, 100, AHORA).unwrap();
    emitir_hasta(&almacen, 2);

    let llenar = || {
        use std::io::Write;
        let disco = PathBuf::from(std::env::var_os(VARIABLE).unwrap());
        let mut relleno = fs::File::create(disco.join("relleno")).unwrap();
        for trozo in [4096, 1] {
            while relleno.write_all(&vec![1; trozo]).is_ok() {}
        }
        Ok(())
    };
    let error = fallando(Paso::Terminar, llenar, || emitir(&almacen, 3)).unwrap_err();
    let ErrorAlmacen::SinTerminar(detalle) = &error else {
        panic!("{error:?}");
    };
    assert!(detalle.contains("os error 28"), "{detalle}");
    // Sigue lleno: ni ese ni otro, y no se ve.
    for n in [3, 4] {
        assert!(matches!(
            emitir(&almacen, n),
            Err(ErrorAlmacen::SinTerminar(_))
        ));
    }
    assert_eq!(listados(&almacen), [2, 1]);
    fs::remove_file(disco.join("relleno")).unwrap();
    assert_eq!(emitir(&almacen, 3), Ok((3, true)));
    // Lleno desde antes de empezar: no queda nada, y el folio sigue libre.
    let falla = fallando(Paso::Preparar, llenar, || emitir(&almacen, 4)).unwrap_err();
    assert!(matches!(falla, ErrorAlmacen::SinEspacio(_)), "{falla:?}");
    fs::remove_file(disco.join("relleno")).unwrap();
    assert_eq!(emitir(&almacen, 4), Ok((4, false)));
    assert_eq!(listados(&almacen), [4, 3, 2, 1]);
}

/// Lo que deja un `cp` de la base vieja encima, con el `-wal` de la última vez al lado.
#[test]
fn una_base_vieja_con_un_wal_mas_nuevo_no_repite() {
    for cuantos in [3, 60, 150, 300, 450] {
        // Al volver el programa sigue abierto y cierra bien, o se mató.
        for cierra_bien in [false, true] {
            let (_dir, ruta) = carpeta();
            llenar(&ruta, 1000, cuantos, 6000);
            let vieja = fs::read(&ruta).unwrap();
            let factura = |almacen: &Almacen, clave: &str| {
                let hecho = almacen.emitir("e", &emision(clave, Factura), AHORA)?;
                Ok::<_, ErrorAlmacen>(hecho.valor.folio)
            };
            assert_eq!(factura(&abrir(&ruta), "f"), Ok(cuantos + 1));
            let almacen = abrir(&ruta);
            assert_eq!(emitir(&almacen, 1), Ok((cuantos + 1, false)));
            if cierra_bien {
                fs::write(&ruta, &vieja).unwrap();
                drop(almacen);
            } else {
                let wal = fs::read(al_lado(&ruta, "-wal")).unwrap();
                drop(almacen);
                fs::write(&ruta, &vieja).unwrap();
                fs::write(al_lado(&ruta, "-wal"), wal).unwrap();
            }
            let llavero = crate::ArchivoDeLlave::junto_a(&ruta).unwrap();
            let caso = format!("{cuantos}, {cierra_bien}");
            match Almacen::abrir_prueba(&ruta, Box::new(llavero)) {
                Ok(almacen) => {
                    let Some(pausa) = almacen.pausa().unwrap() else {
                        // El `-wal` traía todo lo que faltaba: no quedó vieja.
                        assert!(cuantos < 60, "{caso}");
                        assert_eq!(factura(&almacen, "g"), Ok(cuantos + 2), "{caso}");
                        continue;
                    };
                    let sabido = [usado(Factura, cuantos + 1), usado(Boleta, cuantos + 1)];
                    assert_eq!(usados_en(&pausa), sabido, "{caso}");
                    assert_eq!(factura(&almacen, "g"), Err(ErrorAlmacen::EnPausa), "{caso}");
                }
                Err(error) => assert!(error.to_string().contains("dañad"), "{caso}: {error}"),
            }
        }
    }
}

/// `cp -r copia/. datos/`: escribe en los mismos archivos, y con ellos se quedan sus inodos.
#[test]
fn una_carpeta_vieja_copiada_encima_pausa() {
    let (_dir, ruta) = con_boletas(1);
    let partes = ["", ".llave", ".testigo/testigo"].map(|parte| al_lado(&ruta, parte));
    let copia = partes.each_ref().map(|parte| fs::read(parte).unwrap());
    let encima = || {
        for (parte, bytes) in partes.iter().zip(&copia) {
            fs::write(parte, bytes).unwrap();
        }
    };
    // Sin nada nuevo entre medio, es la misma.
    encima();
    let almacen = abrir(&ruta);
    assert_eq!(almacen.pausa().unwrap(), None);
    assert_eq!(emitir(&almacen, 2), Ok((2, false)));
    drop(almacen);
    encima();
    let almacen = abrir(&ruta);
    assert_eq!(
        en_pausa(&almacen, "No sigas si la otra copia"),
        [usado(Boleta, 1)]
    );
    almacen.reanudar(&[usado(Boleta, 2)], AHORA).unwrap();
    assert_eq!(emitir(&almacen, 3), Ok((3, false)));
}

/// Lo de todos los días no pausa: cerrar y abrir, un corte, respaldar, o mover la carpeta.
#[test]
fn lo_normal_no_pausa() {
    let (dir, ruta) = con_boletas(2);
    let mut sigue = 3;
    let mut sin_pausa = |ruta: &Path| {
        let almacen = abrir(ruta);
        assert_eq!(almacen.pausa().unwrap(), None);
        assert_eq!(emitir(&almacen, sigue), Ok((sigue, false)));
        sigue += 1;
        almacen
    };
    let almacen = sin_pausa(&ruta);
    almacen.respaldar(&dir.path().join("a.respaldo")).unwrap();
    Almacen::respaldar_archivo(&ruta, &dir.path().join("b.respaldo")).unwrap();
    // Un corte: el `-wal` que queda es suyo.
    let [base, wal] = ["", "-wal"].map(|parte| fs::read(al_lado(&ruta, parte)).unwrap());
    assert!(!wal.is_empty());
    drop(almacen);
    fs::write(&ruta, base).unwrap();
    fs::write(al_lado(&ruta, "-wal"), wal).unwrap();
    drop(sin_pausa(&ruta));
    Almacen::respaldar_archivo(&ruta, &dir.path().join("c.respaldo")).unwrap();
    drop(sin_pausa(&ruta));
    let movida = dir.path().join("movida");
    fs::rename(ruta.parent().unwrap(), &movida).unwrap();
    drop(sin_pausa(&movida.join("g.db")));
}

/// Le copian encima una base vieja, o le sacan el testigo, con el programa abierto.
#[test]
fn si_cambian_los_archivos_con_el_programa_abierto_no_emite() {
    let (_dir, ruta) = con_boletas(2);
    let almacen = abrir(&ruta);
    let testigo = al_lado(&ruta, TESTIGO).join("testigo");
    let viejo = fs::read(&testigo).unwrap();
    emitir(&almacen, 3).unwrap();
    fs::write(&testigo, viejo).unwrap();
    assert_eq!(emitir(&almacen, 4), Err(ErrorAlmacen::EnPausa));
    en_pausa(&almacen, "");
}

#[test]
fn reanudar_rechaza_un_rut_escrito_de_otra_forma() {
    let (_dir, ruta) = con_boletas(0);
    fs::remove_dir_all(al_lado(&ruta, TESTIGO)).unwrap();
    let almacen = abrir(&ruta);
    for rut in ["76.123.456-0", "76123456", "76123456-1", " 76123456-0", ""] {
        let dicho = UltimoFolio {
            rut: rut.into(),
            ..usado(Boleta, 30)
        };
        let error = almacen.reanudar(&[dicho], AHORA).unwrap_err();
        assert!(matches!(error, ErrorAlmacen::Invalido(_)), "{error:?}");
        assert!(almacen.pausa().unwrap().is_some());
    }
    almacen.reanudar(&[usado(Boleta, 30)], AHORA).unwrap();
    assert_eq!(emitir(&almacen, 1), Ok((31, false)));
}

#[test]
fn si_queda_la_llave_la_base_nueva_nace_en_pausa() {
    for (con_testigo, folios) in [(false, 2), (true, 0)] {
        let (_dir, ruta) = con_boletas(folios);
        fs::remove_file(&ruta).unwrap();
        if !con_testigo {
            fs::remove_dir_all(al_lado(&ruta, TESTIGO)).unwrap();
        }
        let almacen = abrir(&ruta);
        assert_eq!(almacen.pausa().unwrap().unwrap().conocidos, []);
        empresa(&almacen, "e", RUT);
        let pedir = || almacen.pedir_folios("e", Boleta, 5, AHORA);
        assert_eq!(pedir(), Err(ErrorAlmacen::EnPausa));
        almacen.reanudar(&[usado(Boleta, 2)], AHORA).unwrap();
        assert_eq!(pedir().unwrap().desde, 3);
    }
}

/// Sin permiso para el testigo, sus folios se olvidarían: no se cambia nada.
#[cfg(unix)]
#[test]
fn restaurar_se_detiene_si_no_puede_anotar_los_folios() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, ruta) = con_boletas(1);
    let respaldo = dir.path().join("r.respaldo");
    let almacen = abrir(&ruta);
    almacen.respaldar(&respaldo).unwrap();
    emitir(&almacen, 2).unwrap();
    drop(almacen);
    let carpeta = al_lado(&ruta, TESTIGO);
    let testigo = carpeta.join("testigo");
    let modo = |ruta: &Path, modo| {
        fs::set_permissions(ruta, fs::Permissions::from_mode(modo)).unwrap();
    };
    let restaurar = || Almacen::restaurar_prueba(&respaldo, &ruta, AHORA.unix_timestamp());
    let antes = fs::read(&ruta).unwrap();
    // El testigo está, pero no se deja leer.
    modo(&testigo, 0o000);
    if fs::read(&testigo).is_ok() {
        return; // Quien corre esto puede todo: no hay permisos que probar.
    }
    no_se_puede(restaurar(), "permisos");
    modo(&testigo, 0o600);
    // Falta, y no se deja crear.
    fs::remove_file(&testigo).unwrap();
    modo(&carpeta, 0o500);
    no_se_puede(restaurar(), "permisos");
    assert_eq!(fs::read(&ruta).unwrap(), antes);
    modo(&carpeta, 0o700);
    restaurar().unwrap();
    assert_eq!(en_pausa(&abrir(&ruta), ""), [usado(Boleta, 2)]);
}

/// De quién es cada folio lo dice quién lo pidió, no el RUT.
#[test]
fn la_pausa_dice_que_empresa_pidio_cada_folio() {
    let (_dir, ruta) = con_boletas(2);
    let almacen = abrir(&ruta);
    empresa(&almacen, "gemela", RUT);
    empresa(&almacen, "otra", "77654321-7");
    almacen.pedir_folios("e", Factura, 10, AHORA).unwrap();
    almacen.pedir_folios("otra", Boleta, 10, AHORA).unwrap();
    let respaldo = ruta.with_file_name("r.respaldo");
    almacen.respaldar(&respaldo).unwrap();
    emitir(&almacen, 3).unwrap();
    drop(almacen);
    let conocido = |empresa: Option<&str>, rut: &str, tipo, folio| Conocido {
        empresa_id: empresa.map(Into::into),
        ultimo: UltimoFolio {
            rut: rut.into(),
            tipo,
            folio,
        },
    };
    let conocidos = |ruta: &Path| abrir(ruta).pausa().unwrap().unwrap().conocidos;
    let ahora = AHORA.unix_timestamp();
    Almacen::restaurar_prueba(&respaldo, &ruta, ahora).unwrap();
    let e = Some("e");
    assert_eq!(
        conocidos(&ruta),
        [
            conocido(e, RUT, Factura, 0),
            conocido(e, RUT, Boleta, 3),
            conocido(Some("otra"), "77654321-7", Boleta, 0),
        ]
    );
    // Decir el 0 también vale.
    let almacen = abrir(&ruta);
    let dichos = almacen.pausa().unwrap().unwrap().conocidos;
    let dichos: Vec<_> = dichos.into_iter().map(|c| c.ultimo).collect();
    almacen.reanudar(&dichos, AHORA).unwrap();
    assert_eq!(emitir(&almacen, 4), Ok((4, false)));
    drop(almacen);

    // Una base sin nada: nadie de aquí los pidió, aunque alguien tenga ese RUT.
    fs::remove_file(&ruta).unwrap();
    let almacen = abrir(&ruta);
    empresa(&almacen, "nueva", RUT);
    drop(almacen);
    assert_eq!(conocidos(&ruta), [conocido(None, RUT, Boleta, 4)]);

    // El respaldo de otra base, donde ese RUT es de otra empresa.
    let (_dir, ajena) = carpeta();
    let almacen = abrir(&ajena);
    empresa(&almacen, "ajena", RUT);
    empresa(&almacen, "suya", "77654321-7");
    almacen.pedir_folios("ajena", Boleta, 10, AHORA).unwrap();
    almacen.pedir_folios("suya", Boleta, 10, AHORA).unwrap();
    let respaldo = ajena.with_file_name("r.respaldo");
    almacen.respaldar(&respaldo).unwrap();
    Almacen::restaurar_prueba(&respaldo, &ruta, ahora).unwrap();
    assert_eq!(
        conocidos(&ruta),
        [
            conocido(None, RUT, Boleta, 4),
            conocido(Some("suya"), "77654321-7", Boleta, 0),
        ]
    );
}

/// Si el testigo está y no se deja leer, no se sabe el mínimo: se dice, y no se reanuda.
#[cfg(unix)]
#[test]
fn reanudar_se_detiene_si_no_puede_leer_el_testigo() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, ruta) = con_boletas(1);
    let vieja = fs::read(&ruta).unwrap();
    emitir(&abrir(&ruta), 2).unwrap();
    fs::write(&ruta, vieja).unwrap();
    let carpeta = al_lado(&ruta, TESTIGO);
    for (donde, bien) in [(carpeta.join("testigo"), 0o600), (carpeta, 0o700)] {
        let modo = |modo| {
            fs::set_permissions(&donde, fs::Permissions::from_mode(modo)).unwrap();
        };
        modo(0o000);
        if fs::read_dir(&donde).is_ok() || fs::read(&donde).is_ok() {
            modo(bien);
            return; // Quien corre esto puede todo: no hay permisos que probar.
        }
        let almacen = abrir(&ruta);
        let pausa = almacen.pausa().unwrap().unwrap();
        let hecho = almacen.reanudar(&[usado(Boleta, 1)], AHORA);
        modo(bien);
        assert_eq!(hecho, Err(ErrorAlmacen::TestigoNoSeLee));
        assert!(pausa.mensaje.contains("permisos"), "{pausa:?}");
        assert_eq!(perdidos(&almacen), []);
        assert_eq!(en_pausa(&almacen, ""), [usado(Boleta, 2)]);
    }
    let almacen = abrir(&ruta);
    almacen.reanudar(&[usado(Boleta, 2)], AHORA).unwrap();
    assert_eq!(emitir(&almacen, 3), Ok((3, false)));
}

/// Dos reanudan a la vez: a la que llega después ya no le queda nada que reanudar.
#[test]
fn reanudar_sin_pausa_es_un_error_de_los_folios() {
    let (_dir, ruta) = con_boletas(1);
    let hecho = abrir(&ruta).reanudar(&[usado(Boleta, 1)], AHORA);
    let Err(ErrorAlmacen::Invalido(error)) = hecho else {
        panic!("{hecho:?}");
    };
    assert_eq!(error.codigo, "folios");
}
