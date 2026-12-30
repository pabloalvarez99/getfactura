//! Cuentas, sesiones y limpieza.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use getfactura_storage::{Almacen, ErrorAlmacen, TipoSesion};
use tempfile::TempDir;

const AHORA: i64 = 1_798_038_000;

fn nuevo() -> (TempDir, PathBuf, Almacen) {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let almacen = Almacen::abrir(&ruta).unwrap();
    (dir, ruta, almacen)
}

#[test]
fn se_comparte_entre_hilos() {
    fn exige<T: Send + Sync>() {}
    exige::<Almacen>();
}

#[test]
fn primer_usuario_una_sola_vez() {
    let (_dir, _ruta, almacen) = nuevo();
    assert!(!almacen.hay_usuarios().unwrap());
    let ana = almacen.crear_primer_usuario("Ana", "hash", AHORA).unwrap();
    assert!(almacen.hay_usuarios().unwrap());
    assert_eq!(
        almacen
            .crear_primer_usuario("beto", "h", AHORA)
            .unwrap_err(),
        ErrorAlmacen::YaConfigurado
    );
    assert_eq!(
        almacen.usuario_y_clave("aNA").unwrap(),
        Some((ana, "hash".into()))
    );
    assert_eq!(almacen.usuario_y_clave("beto").unwrap(), None);
}

#[test]
fn primer_usuario_desde_varios_hilos() {
    let (_dir, _ruta, almacen) = nuevo();
    let partida = std::sync::Barrier::new(16);
    let resultados: Vec<_> = std::thread::scope(|hilos| {
        let lista: Vec<_> = (0..16)
            .map(|i| {
                let (almacen, partida) = (&almacen, &partida);
                hilos.spawn(move || {
                    partida.wait();
                    almacen.crear_primer_usuario(&format!("usuario{i}"), "h", AHORA)
                })
            })
            .collect();
        lista.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(resultados.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(
        resultados
            .iter()
            .all(|r| matches!(r, Ok(_) | Err(ErrorAlmacen::YaConfigurado)))
    );
}

#[test]
fn sesiones() {
    let (_dir, _ruta, almacen) = nuevo();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let vence = AHORA + 100;
    almacen
        .crear_sesion(&ana.id, TipoSesion::Pantalla, [1; 32], AHORA, vence)
        .unwrap();
    almacen
        .crear_sesion(&ana.id, TipoSesion::Api, [2; 32], AHORA, vence)
        .unwrap();

    let sesion = almacen.sesion([1; 32], vence - 1).unwrap().unwrap();
    assert_eq!(sesion.usuario, ana);
    assert_eq!(
        (sesion.tipo, sesion.vence_en),
        (TipoSesion::Pantalla, vence)
    );
    assert_eq!(almacen.sesion([1; 32], vence).unwrap(), None, "ya venció");
    assert_eq!(almacen.sesion([9; 32], AHORA).unwrap(), None);

    almacen.cerrar_sesion([1; 32]).unwrap();
    almacen.cerrar_sesion([1; 32]).unwrap();
    assert_eq!(almacen.sesion([1; 32], AHORA).unwrap(), None);
    let otra = almacen.sesion([2; 32], AHORA).unwrap().unwrap();
    assert_eq!(otra.tipo, TipoSesion::Api);

    assert_eq!(
        almacen
            .crear_sesion("no-existe", TipoSesion::Api, [3; 32], AHORA, vence)
            .unwrap_err(),
        ErrorAlmacen::NoEncontrado
    );
}

#[test]
fn cambiar_clave_cierra_las_sesiones() {
    let (_dir, _ruta, almacen) = nuevo();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    almacen
        .crear_sesion(&ana.id, TipoSesion::Api, [1; 32], AHORA, AHORA + 100)
        .unwrap();
    assert_eq!(
        almacen.cambiar_clave("beto", "x").unwrap_err(),
        ErrorAlmacen::NoEncontrado
    );
    assert!(almacen.sesion([1; 32], AHORA).unwrap().is_some());

    almacen.cambiar_clave("ANA", "nuevo").unwrap();
    assert_eq!(almacen.sesion([1; 32], AHORA).unwrap(), None);
    assert_eq!(almacen.usuario_y_clave("ana").unwrap().unwrap().1, "nuevo");
}

#[test]
fn limpiar_solo_lo_viejo() {
    const DIA: i64 = 86_400;
    let (_dir, ruta, almacen) = nuevo();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    for (n, vence) in [(1, AHORA - 1), (2, AHORA), (3, AHORA + 1)] {
        almacen
            .crear_sesion(&ana.id, TipoSesion::Api, [n; 32], AHORA - DIA, vence)
            .unwrap();
    }
    let con = rusqlite::Connection::open(&ruta).unwrap();
    for (clave, creada) in [("vieja", AHORA - 7 * DIA - 1), ("justa", AHORA - 7 * DIA)] {
        con.execute(
            "INSERT INTO repeticiones VALUES (?1, '/ruta', ?2, zeroblob(32), 'r', ?3)",
            rusqlite::params![ana.id, clave, creada],
        )
        .unwrap();
    }

    almacen.limpiar(AHORA).unwrap();

    let sesiones: i64 = con
        .query_row("SELECT count(*) FROM sesiones", [], |f| f.get(0))
        .unwrap();
    assert_eq!(sesiones, 1);
    let queda: String = con
        .query_row("SELECT group_concat(clave) FROM repeticiones", [], |f| {
            f.get(0)
        })
        .unwrap();
    assert_eq!(queda, "justa");
}
