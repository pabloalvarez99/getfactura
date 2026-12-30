//! Recuperar un respaldo, reanudar, volver una copia con `cp` y perder el testigo: desde esa copia
//! nada sale solo. Contrato del envío, sección 5, punto 6.
#![allow(clippy::unwrap_used)]

use std::fs;

use getfactura_domain::envio::DelEnvio;

use super::*;
use crate::UltimoFolio;
use crate::testigo::{Motivo as DePausa, TESTIGO};

const SIN_NADA: [Estado; 5] = [
    Estado::Aceptado,
    Estado::Recibido,
    Estado::SinSaber,
    Estado::SinSaber,
    Estado::SinSaber,
];

/// Uno aceptado, uno recibido, uno sin saber, uno por enviar y uno que nadie pidió.
fn con_de_todo() -> (Mesa, Vec<String>) {
    let mut m = Mesa::nueva();
    let ids: Vec<String> = ["1", "2", "3", "4", "5"].map(|c| m.factura("e", c)).into();
    for id in &ids[..3] {
        m.pedir(id);
        let (tarea, _) = m.sale(&m.toca().unwrap());
        let hecho = if *id == ids[2] {
            Hecho::AlEnviar(AlEnviar::SinSaber)
        } else {
            recibido(77)
        };
        m.contestan(&tarea, hecho);
        if *id == ids[0] {
            let tarea = m.espera_lo_que_toca();
            m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::Aceptado));
        }
    }
    m.pedir(&ids[3]);
    (m, ids)
}

fn estados(m: &Mesa, ids: &[String]) -> Vec<Estado> {
    ids.iter().map(|id| m.va(id).estado).collect()
}

fn copias(m: &Mesa) -> u32 {
    let sql = "SELECT count(*) FROM envio_historia WHERE hecho = 'copia'";
    m.almacen.con().query_row(sql, [], |f| f.get(0)).unwrap()
}

fn anotada(m: &Mesa) -> bool {
    let sql = "SELECT copia_anotada FROM base";
    m.almacen.con().query_row(sql, [], |f| f.get(0)).unwrap()
}

fn reanudar(m: &Mesa) {
    let pausa = m.almacen.pausa().unwrap().unwrap();
    let usados: Vec<UltimoFolio> = pausa.conocidos.into_iter().map(|c| c.ultimo).collect();
    m.almacen.reanudar(&usados, AHORA).unwrap();
}

/// En pausa se pregunta y no se envía. Con la respuesta sigue su camino.
fn solo_pregunta(m: &mut Mesa, ids: &[String]) {
    assert_eq!(estados(m, ids), SIN_NADA);
    for id in &ids[1..] {
        let va = m.va(id);
        assert!(va.sin_reenvio && va.duda, "{va:?}");
    }
    assert_eq!(
        m.almacen.pedir_envio("e", &ids[4], m.momento),
        Err(ErrorAlmacen::EnPausa)
    );
    for _ in 0..5 {
        let tarea = m.espera_lo_que_toca();
        assert_ne!(tarea.toca, Toca::Enviar);
        assert_eq!(
            m.almacen.salir(&tarea, m.momento).unwrap_err(),
            ErrorAlmacen::EnPausa
        );
        // También del que nunca salió se puede armar lo que se pregunta.
        m.almacen.sobre(&tarea, m.momento).unwrap();
        m.contestan(&tarea, Hecho::NoSeEntendio);
    }
}

/// Dicen siempre que no llegó: ninguno sale solo, y cada uno se detiene.
fn ninguno_sale_solo(m: &mut Mesa, ids: &[String]) {
    let mut vueltas = 0;
    while m.va(&ids[4]).estado == Estado::SinSaber || m.va(&ids[3]).estado == Estado::SinSaber {
        vueltas += 1;
        assert!(vueltas < 200);
        let tarea = m.espera_lo_que_toca();
        assert_ne!(tarea.toca, Toca::Enviar);
        let hecho = match tarea.toca {
            Toca::PreguntarPorDocumento => FAU,
            _ => Hecho::NoSeEntendio,
        };
        m.contestan(&tarea, hecho);
    }
    let detenido = Estado::Detenido(Motivo::NoLlego);
    assert_eq!(estados(m, &ids[3..]), [detenido, detenido]);
}

#[test]
fn recuperar_un_respaldo_y_reanudar() {
    let (mut m, ids) = con_de_todo();
    let respaldo = m.ruta.with_extension("respaldo");
    m.almacen.respaldar(&respaldo).unwrap();
    let ruta = m.ruta.clone();
    drop(m.almacen);
    Almacen::restaurar_prueba(&respaldo, &ruta, AHORA.unix_timestamp()).unwrap();
    m.almacen = abrir(&ruta);
    m.momento = momento(3);
    assert_eq!(copias(&m), 4);
    solo_pregunta(&mut m, &ids);
    // Abrir de nuevo, o seguir en pausa, no lo repite.
    let mut m = m.reabrir(4);
    m.toca();
    assert_eq!((copias(&m), anotada(&m)), (4, true));
    reanudar(&m);
    assert_eq!((copias(&m), anotada(&m)), (4, false));
    assert_eq!(estados(&m, &ids), SIN_NADA);
    ninguno_sale_solo(&mut m, &ids);
    // La persona lo pide, y se pregunta antes.
    m.pedir(&ids[4]);
    // Puede tocarle antes a otro: la espera es al azar.
    let tarea = loop {
        let tarea = m.espera_lo_que_toca();
        if tarea.documento_id == ids[4] {
            break tarea;
        }
        m.contestan(&tarea, Hecho::NoSeEntendio);
    };
    assert_eq!(tarea.toca, Toca::PreguntarPorDocumento);
}

/// El respaldo se hizo en una pausa que ya había anotado el cambio: al recuperarlo es otra copia.
#[test]
fn un_respaldo_hecho_en_pausa_cambia_de_nuevo() {
    let (mut m, ids) = con_de_todo();
    let ruta = m.ruta.clone();
    drop(m.almacen);
    fs::remove_file(con_testigo(&ruta)).unwrap();
    m.almacen = abrir(&ruta);
    assert!(anotada(&m));
    let respaldo = ruta.with_extension("respaldo");
    m.almacen.respaldar(&respaldo).unwrap();
    drop(m.almacen);
    Almacen::restaurar_prueba(&respaldo, &ruta, AHORA.unix_timestamp()).unwrap();
    let antes: bool = rusqlite::Connection::open(&ruta)
        .unwrap()
        .query_row("SELECT copia_anotada FROM base", [], |f| f.get(0))
        .unwrap();
    assert!(!antes);
    m.almacen = abrir(&ruta);
    assert!(anotada(&m));
    assert_eq!(estados(&m, &ids), SIN_NADA);
}

fn con_testigo(ruta: &std::path::Path) -> PathBuf {
    PathBuf::from(format!("{}{TESTIGO}", ruta.display())).join("testigo")
}

/// La copia con `cp` se hizo con uno por enviar, y ese salió después.
#[test]
fn volver_una_copia_con_cp() {
    let (mut m, ids) = con_de_todo();
    let ruta = m.ruta.clone();
    drop(m.almacen);
    let copia = fs::read(&ruta).unwrap();
    m.almacen = abrir(&ruta);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(5));
    assert_eq!(m.va(&ids[3]).estado, Estado::Recibido);
    drop(m.almacen);
    // Encima, en el mismo archivo.
    fs::write(&ruta, copia).unwrap();
    m.almacen = abrir(&ruta);
    m.momento = momento(3);
    assert!(m.almacen.pausa().unwrap().is_some());
    solo_pregunta(&mut m, &ids);
    reanudar(&m);
    assert_eq!(copias(&m), 4);
    ninguno_sale_solo(&mut m, &ids);
}

/// Falta el testigo y vuelve: la pausa termina sin reanudar y lo anotado se borra. Si falta otra
/// vez, el cambio se hace de nuevo.
#[test]
fn si_vuelve_el_testigo_la_proxima_pausa_cambia_de_nuevo() {
    let (mut m, ids) = con_de_todo();
    let ruta = m.ruta.clone();
    let (testigo, aparte) = (con_testigo(&ruta), ruta.with_extension("aparte"));
    let quinta = ids[4].clone();
    for vuelta in 1..=2 {
        drop(m.almacen);
        fs::rename(&testigo, &aparte).unwrap();
        m.almacen = abrir(&ruta);
        assert_eq!(estados(&m, &ids[3..4]), [Estado::SinSaber]);
        assert!(anotada(&m));
        drop(m.almacen);
        fs::rename(&aparte, &testigo).unwrap();
        m.almacen = abrir(&ruta);
        assert_eq!(m.almacen.pausa().unwrap(), None);
        assert!(!anotada(&m));
        // Sin pausa, uno nuevo parte limpio, y en la segunda también cambia.
        if vuelta == 1 {
            let nuevo = m.factura("e", "6");
            m.pedir(&nuevo);
            assert_eq!(m.va(&nuevo).estado, Estado::PorEnviar);
        }
    }
    assert_eq!(copias(&m), 5);
    assert_eq!(m.va(&quinta).estado, Estado::SinSaber);
}

/// Sin la llave no es una copia: no se envía, y al volver la llave todo sigue como estaba.
#[test]
fn sin_la_llave_no_cambia_nada() {
    let (mut m, ids) = con_de_todo();
    let ruta = m.ruta.clone();
    let antes: Vec<Seguimiento> = ids.iter().map(|id| m.va(id)).collect();
    drop(m.almacen);
    let llave = PathBuf::from(format!("{}.llave", ruta.display()));
    let aparte = ruta.with_extension("aparte");
    fs::rename(&llave, &aparte).unwrap();
    m.almacen = abrir(&ruta);
    assert!(m.almacen.pausa().unwrap().is_some());
    m.momento = momento(1);
    let tarea = m.espera_lo_que_toca();
    assert_ne!(tarea.toca, Toca::Enviar);
    assert_eq!((copias(&m), anotada(&m)), (0, false));
    drop(m.almacen);
    fs::rename(&aparte, &llave).unwrap();
    m.almacen = abrir(&ruta);
    let despues: Vec<Seguimiento> = ids.iter().map(|id| m.va(id)).collect();
    assert_eq!(
        despues
            .iter()
            .map(|s| (s.estado, s.sin_reenvio))
            .collect::<Vec<_>>(),
        antes
            .iter()
            .map(|s| (s.estado, s.sin_reenvio))
            .collect::<Vec<_>>()
    );
}

/// Con un envío en curso se nota que es una copia: queda sin saber, y si contestan después con su
/// número, vale. Aunque la base que pusieron sea de antes de esa salida.
#[test]
fn la_respuesta_llega_despues_de_notar_la_copia() {
    for (anterior, hecho, espera) in [
        (false, recibido(9), Estado::Recibido),
        (true, recibido(9), Estado::Recibido),
        (false, Hecho::AlEnviar(AlEnviar::NoSalio), Estado::SinSaber),
        (
            true,
            Hecho::AlEnviar(AlEnviar::NoRecibido { status: 5 }),
            Estado::SinSaber,
        ),
    ] {
        let (mut m, ids) = con_de_todo();
        let (tarea, _) = m.sale(&m.toca().unwrap());
        assert_eq!(tarea.documento_id, ids[3]);
        if anterior {
            m.almacen
                .con()
                .execute_batch(
                    "DROP TRIGGER envios_no_se_borran;
                     DELETE FROM envios WHERE estado = 'enviando';
                     UPDATE base SET marca = randomblob(16)",
                )
                .unwrap();
        } else {
            fs::remove_file(con_testigo(&m.ruta)).unwrap();
        }
        assert_eq!(m.contestan(&tarea, hecho).estado, espera, "{anterior}");
        assert!(anotada(&m));
        let pausa = m.almacen.prueba().unwrap().estado().pausa;
        let motivo = if anterior {
            DePausa::BaseVieja
        } else {
            DePausa::SinTestigo
        };
        assert_eq!(pausa, Some(motivo));
        m.pasan(MINUTO);
        let tarea = m.espera_lo_que_toca();
        assert_ne!(tarea.toca, Toca::Enviar);
    }
}

/// Emitir nota la copia antes que nadie, y se reanuda en el mismo programa.
#[test]
fn reanudar_hace_el_cambio_si_faltaba() {
    let (m, ids) = con_de_todo();
    fs::remove_file(con_testigo(&m.ruta)).unwrap();
    let hecho = m.almacen.emitir("e", &emision("9", Tipo::Factura), AHORA);
    assert_eq!(hecho.unwrap_err(), ErrorAlmacen::EnPausa);
    assert_eq!(copias(&m), 0);
    reanudar(&m);
    assert_eq!((copias(&m), anotada(&m)), (4, false));
    assert_eq!(estados(&m, &ids), SIN_NADA);
}

/// Reanudar se corta: al abrir sigue en pausa, y nada sale.
#[test]
fn reanudar_a_medias_no_suelta_nada() {
    let (mut m, ids) = con_de_todo();
    let ruta = m.ruta.clone();
    drop(m.almacen);
    fs::remove_file(con_testigo(&ruta)).unwrap();
    m.almacen = abrir(&ruta);
    let pausa = m.almacen.pausa().unwrap().unwrap();
    let usados: Vec<UltimoFolio> = pausa.conocidos.into_iter().map(|c| c.ultimo).collect();
    fallando(Paso::Terminar, corte, || {
        m.almacen.reanudar(&usados, AHORA).unwrap_err();
    });
    m = m.reabrir(8);
    assert!(m.almacen.pausa().unwrap().is_some());
    solo_pregunta(&mut m, &ids);
    assert_eq!(copias(&m), 4);
}

/// Se pierde el testigo con el programa abierto y una tarea ya entregada: no sale.
#[test]
fn con_el_programa_abierto_tambien_se_nota() {
    let (mut m, ids) = con_de_todo();
    let tarea = m.toca().unwrap();
    assert_eq!(tarea.toca, Toca::Enviar);
    fs::remove_file(con_testigo(&m.ruta)).unwrap();
    let hecho = m.almacen.salir(&tarea, m.momento);
    assert_eq!(hecho.unwrap_err(), ErrorAlmacen::EnPausa);
    assert!(m.almacen.pausa().unwrap().is_some() && anotada(&m));
    solo_pregunta(&mut m, &ids);
}
