//! El servidor falso, en su propio proceso. Falla al azar, y a cada línea que le escriben contesta
//! lo que recibió y dijo desde la anterior.
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, stdin};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use getfactura_sii_falso::{Falla, Paso, SiiFalso, Veredicto};

use crate::{Azar, LENTO, acelera, nanos, variable};

pub const SORTEO: &str = "GETFACTURA_PRUEBA_SORTEO";
/// Más de los que alcanza a pedir una base.
const PEDIDOS: usize = 50_000;

/// La misma para los mismos bytes, en cualquiera de los tres procesos.
pub fn huella(bytes: &[u8]) -> u64 {
    let mut huella = DefaultHasher::new();
    bytes.hash(&mut huella);
    huella.finish()
}

pub fn correr() {
    let azar = Mutex::new(Azar(variable(SORTEO).expect("sorteo") | 1));
    let sii = SiiFalso::abrir(0).expect("abrir");
    let sortear = |azar: &mut Azar, paso| {
        let tarde = Falla::Tarde(Duration::from_millis(azar.hasta(80)));
        let mut fallas = vec![
            Falla::CortaAntes,
            Falla::CortaDurante,
            Falla::CortaDespues,
            Falla::CortaDespues,
            Falla::NoContesta,
            tarde.clone(),
            tarde,
            Falla::Cortada,
            Falla::Trunca,
            Falla::Vacia,
            Falla::OtraCodificacion,
            Falla::Codigo(500),
        ];
        // De qué documento habla no lo dice: ajena no se distingue (contrato, sección 4).
        if paso != Paso::EstadoDocumento {
            fallas.push(Falla::DeOtro);
            fallas.push(Falla::DeOtro);
        }
        fallas.swap_remove(azar.hasta(fallas.len() as u64) as usize)
    };
    for (paso, tantas) in [
        (Paso::Semilla, 40),
        (Paso::Token, 40),
        (Paso::Envio, 4),
        (Paso::EstadoEnvio, 5),
        (Paso::EstadoDocumento, 8),
    ] {
        let azar = &mut *azar.lock().expect("azar");
        let fallas = (0..PEDIDOS).map(|_| azar.toca(tantas).then(|| sortear(azar, paso)));
        sii.fallar(paso, fallas.collect::<Vec<_>>());
    }
    let lento = acelera() == LENTO;
    if lento {
        // Dos de cada tres llegan y no quedan: a la hora, el programa los manda de nuevo.
        let azar = &mut *azar.lock().expect("azar");
        let status = (0..PEDIDOS).map(|_| azar.uno(&[0, 3, 5, 9, 5, 0]));
        sii.responder_status(status.collect::<Vec<_>>());
    }
    println!("\nPUERTO {}", sii.puerto());

    let sigue = AtomicBool::new(true);
    thread::scope(|hilos| {
        hilos.spawn(|| {
            let mut van = 0;
            while sigue.load(Ordering::Relaxed) {
                cambiar_de_humor(&sii, &mut azar.lock().expect("azar"), &mut van, lento);
                thread::sleep(Duration::from_millis(2));
            }
        });
        contar(&sii);
        sigue.store(false, Ordering::Relaxed);
    });
}

fn cambiar_de_humor(sii: &SiiFalso, azar: &mut Azar, van: &mut usize, lento: bool) {
    use Veredicto::*;
    let dice = azar.uno(&[
        Aceptado,
        Aceptado,
        Aceptado,
        ConReparos,
        ConReparos,
        Rechazado,
        Rechazado,
        MalEsquema,
        MalaFirma,
        MalaCaratula,
        NuncaTermina,
    ]);
    // Un día de reloj lento es un minuto: sería solo esperar.
    if !(lento && dice == NuncaTermina) {
        sii.veredicto(dice);
    }
    if lento {
        return;
    }
    let ahora = sii.recibidos().len();
    if ahora > *van && azar.toca(8) {
        sii.responder_status([azar.uno(&[1, 2, 3, 5, 6, 7, 8, 9])]);
    }
    *van = ahora;
    if azar.toca(1000) {
        sii.atrasar(azar.hasta(20) as u32);
    }
    let vida = if azar.toca(25) { 0 } else { 3600 };
    sii.duran(Duration::from_secs(vida), Duration::from_secs(vida));
}

/// Hasta que se cierre la entrada.
fn contar(sii: &SiiFalso) {
    let (mut van, mut dichos) = (0, 0);
    let mut secretos = HashSet::new();
    for linea in stdin().lock().lines() {
        linea.expect("línea");
        let recibidos = sii.recibidos();
        for r in &recibidos[van..] {
            println!(
                "\nLLEGO {} {} {} {} {:?} {}",
                r.folio,
                nanos(r.cuando),
                r.status,
                r.track_id.unwrap_or(0),
                r.veredicto,
                huella(&r.sobre)
            );
        }
        van = recibidos.len();
        let preguntados = sii.preguntados();
        for p in &preguntados[dichos..] {
            println!("\nDIJO {} {} {}", p.folio, nanos(p.cuando), p.codigo);
        }
        dichos = preguntados.len();
        for secreto in sii.secretos() {
            if secretos.insert(secreto.clone()) {
                println!("\nSECRETO {secreto}");
            }
        }
        println!("\nESO ES TODO");
    }
}
