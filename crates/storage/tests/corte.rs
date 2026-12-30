//! Un proceso escribe sin parar y se mata con SIGKILL: lo confirmado tiene que estar.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use getfactura_storage::{Almacen, TipoSesion};
use rusqlite::Connection;

const AHORA: i64 = 1_798_038_000;
const VARIABLE: &str = "GETFACTURA_PRUEBA_CORTE";

fn token(n: u32) -> [u8; 32] {
    let mut token = [0; 32];
    token[..4].copy_from_slice(&n.to_be_bytes());
    token
}

/// No es una prueba: es el proceso hijo. Sin la variable no hace nada.
#[test]
fn hijo_que_escribe() {
    let Ok(ruta) = std::env::var(VARIABLE) else {
        return;
    };
    let almacen = Almacen::abrir(Path::new(&ruta)).unwrap();
    let id = match almacen.usuario_y_clave("ana").unwrap() {
        Some((ana, _)) => ana.id,
        None => almacen.crear_primer_usuario("ana", "h", AHORA).unwrap().id,
    };
    let mut n = 0;
    loop {
        if almacen.sesion(token(n), AHORA).unwrap().is_none() {
            almacen
                .crear_sesion(&id, TipoSesion::Api, token(n), AHORA, AHORA + 60)
                .unwrap();
            // Solo se avisa lo que ya quedó confirmado.
            println!("ok {n}");
            std::io::stdout().flush().unwrap();
        }
        n += 1;
    }
}

#[test]
fn corte_en_plena_escritura() {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let mut confirmadas = Vec::new();

    for vuelta in 0..6 {
        let mut hijo = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hijo_que_escribe", "--nocapture"])
            .env(VARIABLE, &ruta)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lineas = BufReader::new(hijo.stdout.take().unwrap()).lines();
        let numero = |linea: String| {
            linea
                .rsplit_once("ok ")
                .and_then(|(_, n)| n.parse::<u32>().ok())
        };
        let hasta = confirmadas.len() + 40 + vuelta * 37;
        while confirmadas.len() < hasta {
            let linea = lineas
                .next()
                .expect("el hijo terminó antes de tiempo")
                .unwrap();
            confirmadas.extend(numero(linea));
        }
        // Otro proceso respalda con el programa abierto y escribiendo.
        let respaldo = dir.path().join(format!("copia-{vuelta}.db"));
        Almacen::respaldar_archivo(&ruta, &respaldo).unwrap();

        hijo.kill().unwrap(); // SIGKILL
        hijo.wait().unwrap();
        confirmadas.extend(lineas.map_while(Result::ok).filter_map(numero));

        let almacen = Almacen::abrir(&ruta).unwrap();
        for n in &confirmadas {
            let sesion = almacen.sesion(token(*n), AHORA).unwrap();
            assert!(sesion.is_some(), "se perdió la {n}, ya confirmada");
        }
        drop(almacen);
        let con = Connection::open(&ruta).unwrap();
        let integridad: String = con
            .query_row("PRAGMA integrity_check", [], |f| f.get(0))
            .unwrap();
        assert_eq!(integridad, "ok");
        let rotas = con
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap();
        assert!(!rotas);
    }
}
