//! Mil envíos con el programa muerto de verdad. Contrato del envío, secciones 5, 6 y 8 (E3).
//!
//! Son tres procesos: el programa que envía, el servidor falso y esta prueba, que mata al primero
//! con SIGKILL en cualquier momento, pone copias encima y revisa. El programa y el servidor son
//! este mismo ejecutable, corrido otra vez.
//!
//! `GETFACTURA_ENVIOS` dice cuántos, y `GETFACTURA_LENTOS` cuántos más con el reloj lento, donde se
//! ve la regla de la hora. `GETFACTURA_SEMILLA` repite los sorteos, aunque no el instante exacto de
//! cada muerte. Los mil, a mano, tardan unos cinco minutos:
//! `GETFACTURA_ENVIOS=1000 GETFACTURA_LENTOS=80 cargo test --locked -p getfactura-envio --test matar -- --nocapture`
#![cfg(unix)]

#[path = "matar/programa.rs"]
mod programa;
#[path = "matar/servidor.rs"]
mod servidor;
#[path = "matar/tanda.rs"]
mod tanda;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use time::OffsetDateTime;
use time::macros::datetime;

const AHORA: OffsetDateTime = datetime!(2026-12-24 15:00 -3);
const EMISOR: &str = "76123456-0";
/// Cuánto más rápido anda el reloj del programa. El servidor y la prueba miden con el del equipo.
///
/// Con el rápido, una hora son 300 milésimas: caben muchas muertes y un día entero de revisión,
/// pero tres preguntas ya suman horas, y la regla de esperar una no se ve. Para eso están las bases
/// lentas, donde son 2,4 segundos y casi todo sobre hay que mandarlo de nuevo.
const RAPIDO: u32 = 12_000;
const LENTO: u32 = 1_500;
const ACELERA: &str = "GETFACTURA_PRUEBA_ACELERA";
/// Los documentos de cada base, y cuántas se prueban a la vez.
const TANDA: u64 = 20;
const HILOS: u64 = 4;

/// Quién es este proceso: sin esto, la prueba.
const PAPEL: &str = "GETFACTURA_PRUEBA_PAPEL";

struct Azar(u64);

impl Azar {
    fn hasta(&mut self, tope: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % tope
    }

    /// Una de cada `tantas`.
    fn toca(&mut self, tantas: u64) -> bool {
        self.hasta(tantas) == 0
    }

    fn uno<T: Copy>(&mut self, de: &[T]) -> T {
        de[self.hasta(de.len() as u64) as usize]
    }
}

fn nanos(cuando: SystemTime) -> u64 {
    let desde = cuando.duration_since(UNIX_EPOCH).expect("hora");
    desde.as_nanos().try_into().expect("hora")
}

fn variable(nombre: &str) -> Option<u64> {
    Some(std::env::var(nombre).ok()?.parse().expect("número"))
}

#[test]
fn matar_el_programa_no_duplica_ni_pierde() {
    match std::env::var(PAPEL).as_deref() {
        Ok("programa") => return programa::correr(),
        Ok("servidor") => return servidor::correr(),
        _ => {}
    }
    let semilla = variable("GETFACTURA_SEMILLA").unwrap_or_else(|| nanos(SystemTime::now()));
    let envios = variable("GETFACTURA_ENVIOS").unwrap_or(60);
    println!("GETFACTURA_SEMILLA={semilla}");
    let empieza = Instant::now();
    let certificado = tanda::certificado();
    // Primero las lentas, que duran más.
    let lentas = variable("GETFACTURA_LENTOS").unwrap_or(40).div_ceil(TANDA);
    let tandas = lentas + envios.div_ceil(TANDA);
    let turno = AtomicU64::new(0);
    let mut cuenta = tanda::Cuenta::default();
    std::thread::scope(|hilos| {
        let trabajar = || {
            let mut suya = tanda::Cuenta::default();
            loop {
                let n = turno.fetch_add(1, Ordering::Relaxed);
                if n >= tandas {
                    return suya;
                }
                let sorteo = semilla.wrapping_add((n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let rapida = n.checked_sub(lentas);
                let modo = tanda::Modo {
                    lento: rapida.is_none(),
                    // En la mitad nunca vuelve una copia: ahí se usa el reenvío solo.
                    copias: rapida.is_some_and(|n| n.is_multiple_of(2)),
                    // En memoria casi no se ve el paso entre la base y el testigo.
                    en_disco: rapida.is_some_and(|n| n.is_multiple_of(5)),
                };
                suya.sumar(&tanda::correr(sorteo, modo, &certificado));
            }
        };
        let hilos: Vec<_> = (0..HILOS).map(|_| hilos.spawn(trabajar)).collect();
        for hilo in hilos {
            cuenta.sumar(&hilo.join().expect("una base falló: arriba está su sorteo"));
        }
    });
    println!(
        "{} envíos en {:.0?}\n{cuenta}",
        tandas * TANDA,
        empieza.elapsed()
    );
    cuenta.se_probo_de_verdad(envios >= 1000);
}

fn acelera() -> u32 {
    let cuanto = variable(ACELERA).expect("reloj");
    cuanto.try_into().expect("reloj")
}
