#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;

use getfactura_domain::envio::{DelDocumento, DelEnvio};
use getfactura_fiscal::Tipo;
use tempfile::TempDir;

use super::*;
use crate::pruebas_comun::{AHORA, abrir, carpeta, emision, empresa};
use crate::testigo::Paso;
use crate::testigo::pruebas::{fallando, sacar_foto};

thread_local! {
    static SEMILLA: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Desde aquí, en este hilo, las esperas salen de esa semilla y no del azar del sistema.
fn semilla_de_las_esperas(semilla: u64) {
    SEMILLA.set(Some(semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1));
}

pub(super) fn azar_de_espera() -> Result<u32, ErrorAlmacen> {
    let Some(mut z) = SEMILLA.get() else {
        return Ok(u32::from_le_bytes(al_azar()?));
    };
    z ^= z << 13;
    z ^= z >> 7;
    z ^= z << 17;
    SEMILLA.set(Some(z));
    Ok((z >> 32) as u32)
}

/// Una base de prueba con el programa andando.
struct Mesa {
    _dir: TempDir,
    ruta: PathBuf,
    almacen: Almacen,
    momento: Momento,
}

fn momento(segundos: u64) -> Momento {
    Momento {
        hora: AHORA,
        andando: Duration::from_secs(segundos),
    }
}

fn corte() -> Result<(), ErrorAlmacen> {
    Err(ErrorAlmacen::Interno("corte".into()))
}

const FAU: Hecho = Hecho::DelDocumento(DelDocumento::NoLlego);
const MINUTO: u64 = 60;

impl Mesa {
    fn nueva() -> Mesa {
        let (dir, ruta) = carpeta();
        let almacen = abrir(&ruta);
        for (id, rut) in [("e", "76123456-0"), ("f", "11111111-1")] {
            empresa(&almacen, id, rut);
            for tipo in [Tipo::Factura, Tipo::Boleta] {
                almacen.pedir_folios(id, tipo, 10, AHORA).unwrap();
            }
        }
        Mesa {
            _dir: dir,
            ruta,
            almacen,
            momento: momento(1000),
        }
    }

    fn factura(&self, empresa: &str, clave: &str) -> String {
        let hecho = self
            .almacen
            .emitir(empresa, &emision(clave, Tipo::Factura), AHORA)
            .unwrap();
        hecho.valor.id
    }

    fn pasan(&mut self, segundos: u64) {
        self.momento.andando += Duration::from_secs(segundos);
        self.momento.hora += Duration::from_secs(segundos);
    }

    /// Cierra el programa y lo abre: el reloj parte de otro punto.
    fn reabrir(self, segundos: u64) -> Mesa {
        let Mesa {
            _dir,
            ruta,
            almacen,
            ..
        } = self;
        drop(almacen);
        let almacen = abrir(&ruta);
        Mesa {
            _dir,
            ruta,
            almacen,
            momento: momento(segundos),
        }
    }

    fn pedir(&self, id: &str) {
        self.almacen.pedir_envio("e", id, self.momento).unwrap();
    }

    fn toca(&self) -> Option<Tarea> {
        self.almacen.que_toca(self.momento).unwrap()
    }

    /// Lo próximo, esperando lo que haga falta.
    fn espera_lo_que_toca(&mut self) -> Tarea {
        for _ in 0..200 {
            if let Some(tarea) = self.toca() {
                return tarea;
            }
            self.pasan(MINUTO);
        }
        panic!("no tocó nada");
    }

    fn sale(&self, tarea: &Tarea) -> (Tarea, Vec<u8>) {
        let (tarea, enviable) = self.almacen.salir(tarea, self.momento).unwrap();
        (tarea, enviable.xml().to_vec())
    }

    fn contestan(&self, tarea: &Tarea, hecho: Hecho) -> Seguimiento {
        self.almacen
            .contestaron(tarea, hecho, "lo que dijo", self.momento)
            .unwrap()
    }

    fn va(&self, id: &str) -> Seguimiento {
        self.almacen.envio("e", id).unwrap().0
    }

    fn historia(&self, id: &str) -> Vec<String> {
        let historia = self.almacen.envio("e", id).unwrap().1;
        historia.into_iter().map(|h| h.hecho).collect()
    }

    fn marca(&self) -> [u8; 16] {
        self.almacen
            .con()
            .query_row("SELECT marca FROM base", [], |f| f.get(0))
            .unwrap()
    }

    fn no_deja(&self, sql: &str, por: &str) {
        let error = self.almacen.con().execute(sql, []).expect_err(sql);
        assert!(error.to_string().contains(por), "{sql}: {error}");
    }
}

fn no_se_envia<T: std::fmt::Debug>(hecho: Result<T, ErrorAlmacen>) {
    assert!(
        matches!(hecho, Err(ErrorAlmacen::NoSeEnvia(_))),
        "{hecho:?}"
    );
}

fn recibido(track_id: u64) -> Hecho {
    Hecho::AlEnviar(AlEnviar::Recibido { track_id })
}

/// Al entregar los bytes ya está todo guardado: el sobre exacto, su huella, `enviando`, la marca
/// nueva y el testigo en «listo». Los folios no se mueven.
#[test]
fn se_guarda_todo_antes_de_salir() {
    let m = Mesa::nueva();
    let id = m.factura("e", "1");
    assert_eq!(m.va(&id), Seguimiento::default());
    assert_eq!(m.toca(), None);
    m.pedir(&id);
    let tarea = m.toca().unwrap();
    assert_eq!((tarea.toca, &tarea.documento_id), (Toca::Enviar, &id));
    let (marca, testigo) = (m.marca(), sacar_foto(&m.ruta).unwrap());
    let (_, bytes) = m.sale(&tarea);

    let (estado, sobre, huella): (String, Vec<u8>, Vec<u8>) = m
        .almacen
        .con()
        .query_row("SELECT estado, sobre, huella FROM envios", [], |f| {
            Ok((f.get(0)?, f.get(1)?, f.get(2)?))
        })
        .unwrap();
    assert_eq!((estado.as_str(), &sobre), ("enviando", &bytes));
    assert_eq!(huella, Sha256::digest(&bytes)[..]);
    assert_ne!(m.marca(), marca);
    assert!(sacar_foto(&m.ruta).unwrap() != testigo);
    assert_eq!(
        testigo::mirar(&m.almacen.con(), &m.ruta),
        Ok(Situacion::Sigue)
    );
    assert_eq!(m.historia(&id), ["pedido", "sale"]);
    let siguiente = m.almacen.emitir("e", &emision("2", Tipo::Factura), AHORA);
    assert_eq!(siguiente.unwrap().valor.folio, 2);
}

/// Si algo no se pudo guardar no hay bytes que mandar, y el documento que se veía se sigue viendo.
#[test]
fn si_algo_no_se_guarda_no_sale() {
    for paso in [
        Paso::Preparar,
        Paso::Confirmar,
        Paso::Terminar,
        Paso::Entregar,
    ] {
        for reabre in [false, true] {
            let m = Mesa::nueva();
            let id = m.factura("e", "1");
            m.pedir(&id);
            let tarea = m.toca().unwrap();
            fallando(paso, corte, || {
                m.almacen.salir(&tarea, m.momento).unwrap_err();
                assert_eq!(
                    m.almacen.documentos("e", None, "", 1).unwrap().datos.len(),
                    1
                );
            });
            let confirmo = matches!(paso, Paso::Terminar | Paso::Entregar);
            let m = if reabre { m.reabrir(5) } else { m };
            assert_eq!(m.almacen.pausa().unwrap(), None, "{paso:?}");
            assert_eq!(
                m.almacen.documentos("e", None, "", 1).unwrap().datos.len(),
                1
            );
            let toca = m.toca();
            // Sin reabrir se sabe que nadie abrió la conexión.
            let espera = if reabre && confirmo {
                Estado::SinSaber
            } else {
                Estado::PorEnviar
            };
            assert_eq!(m.va(&id).estado, espera, "{paso:?} {reabre}");
            // No se intenta de nuevo al tiro.
            assert_eq!(toca, None, "{paso:?} {reabre}");
        }
    }
}

/// Se corta con el testigo a medias: al abrir se termina, sin esconder nada ni pausar.
#[test]
fn un_envio_a_medias_no_esconde_ningun_documento() {
    let m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let tarea = m.toca().unwrap();
    let m = fallando(Paso::Terminar, corte, || {
        m.almacen.salir(&tarea, m.momento).unwrap_err();
        let m = m.reabrir(5);
        assert_eq!(
            m.almacen.documentos("e", None, "", 1).unwrap().datos.len(),
            1
        );
        assert_eq!(m.va(&id).estado, Estado::SinSaber);
        m.almacen.que_toca(m.momento).unwrap_err();
        m
    });
    assert_eq!(m.almacen.pausa().unwrap(), None);
    assert_eq!(m.toca(), None);
    m.factura("e", "2");
}

/// Tres veces «no lo tengo» que cubran una hora con el programa andando: una sola vez, y con los
/// mismos bytes. Ni apagarlo ni cambiar la fecha adelantan nada.
#[test]
fn un_solo_reenvio_y_con_los_mismos_bytes() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, bytes) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));

    let tarea = m.espera_lo_que_toca();
    assert_eq!(tarea.toca, Toca::PreguntarPorDocumento);
    m.contestan(&tarea, FAU);
    let partio = m.momento.andando;
    let mut dicho = 1;
    let otra = loop {
        // Dos años después, según la fecha.
        m.momento.hora += time::Duration::days(730);
        let tarea = m.espera_lo_que_toca();
        if tarea.toca == Toca::Enviar {
            break tarea;
        }
        m.contestan(&tarea, FAU);
        dicho += 1;
    };
    assert!(dicho >= 3);
    let andando = m.momento.andando - partio;
    assert!(andando >= Duration::from_hours(1), "{andando:?}");
    let (tarea, otros) = m.sale(&otra);
    assert_eq!(otros, bytes);

    // La segunda vez se detiene.
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
    while m.va(&id).estado == Estado::SinSaber {
        let tarea = m.espera_lo_que_toca();
        m.contestan(&tarea, FAU);
    }
    assert_eq!(m.va(&id).estado, Estado::Detenido(Motivo::NoLlego));
    m.pasan(100 * 24 * 3600);
    assert_eq!(m.toca(), None);

    // La persona sí puede: se pregunta de nuevo, y van los mismos.
    m.pedir(&id);
    let tarea = loop {
        let tarea = m.espera_lo_que_toca();
        if tarea.toca == Toca::Enviar {
            break tarea;
        }
        m.contestan(&tarea, FAU);
    };
    let (tarea, otros) = m.sale(&tarea);
    assert_eq!(otros, bytes);
    assert!(m.va(&id).a_mano);
    m.contestan(&tarea, recibido(u64::MAX));
    assert_eq!(m.va(&id).track_id, Some(u64::MAX));
}

/// Apagar el programa no pierde la cuenta ni la adelanta.
#[test]
fn apagado_no_corre_la_espera() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
    for _ in 0..3 {
        let tarea = m.espera_lo_que_toca();
        m.contestan(&tarea, FAU);
    }
    let antes = m.va(&id);
    assert_eq!((antes.estado, antes.no_llego), (Estado::SinSaber, 3));
    // Le falta esperar casi 8 minutos: abrir muchas veces, con relojes de cualquier hora, no.
    for i in 0..20 {
        m = m.reabrir(i * 1_000_000);
        assert_eq!(m.toca(), None);
        assert_eq!(m.va(&id), antes);
    }
    m.pasan(5 * MINUTO);
    assert_eq!(m.toca(), None);
    // Lo andado se guarda, y al abrir falta el resto.
    m = m.reabrir(0);
    assert_eq!(m.toca(), None);
    m.pasan(3 * MINUTO);
    assert!(m.toca().is_some());
    assert_eq!(
        m.va(&id).desde_no_llego,
        antes.desde_no_llego + Duration::from_mins(8)
    );
}

/// Mientras no salga, cada intento espera más.
#[test]
fn sin_internet_espera_cada_vez_mas() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    for minutos in [1, 2, 4, 8, 16, 32, 60, 60] {
        let tarea = m.toca().unwrap();
        let (tarea, _) = m.sale(&tarea);
        m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoSalio));
        assert_eq!(m.va(&id).estado, Estado::PorEnviar);
        m.pasan(minutos * 48 - 1);
        assert_eq!(m.toca(), None, "{minutos}");
        m.pasan(minutos * 12 + 1);
    }
    assert!(!m.va(&id).duda);
}

#[test]
fn de_a_uno_por_empresa() {
    let mut m = Mesa::nueva();
    let (uno, dos) = (m.factura("e", "1"), m.factura("e", "2"));
    let ajeno = m.factura("f", "3");
    m.pedir(&uno);
    m.pedir(&dos);
    m.almacen.pedir_envio("f", &ajeno, m.momento).unwrap();
    let primera = m.toca().unwrap();
    assert_eq!(primera.documento_id, uno);
    let (en_curso, _) = m.sale(&primera);
    // Con ese en curso, sigue la otra empresa.
    let tarea = m.toca().unwrap();
    assert_eq!(tarea.documento_id, ajeno);
    m.sale(&tarea);
    m.pasan(MINUTO);
    assert_eq!(m.toca(), None);
    let a_la_fuerza = Tarea {
        documento_id: dos.clone(),
        ..primera.clone()
    };
    no_se_envia(m.almacen.salir(&a_la_fuerza, m.momento));
    no_se_envia(m.almacen.salir(&primera, m.momento));
    assert_eq!(m.va(&dos).estado, Estado::PorEnviar);
    m.contestan(&en_curso, recibido(7));
    assert_eq!(m.toca().unwrap().documento_id, dos);
}

/// Una respuesta vale solo para su salida y su pregunta. La que no, queda anotada.
#[test]
fn una_respuesta_tarde_no_cambia_nada() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let primera = m.toca().unwrap();
    let (salida, _) = m.sale(&primera);
    // Esa salida es otra: esta no se abrió.
    assert_eq!(m.contestan(&primera, recibido(1)).estado, Estado::Enviando);
    m.contestan(&salida, Hecho::AlEnviar(AlEnviar::SinSaber));
    let pregunta = m.espera_lo_que_toca();
    assert_eq!(m.contestan(&salida, recibido(2)).estado, Estado::SinSaber);
    m.contestan(&pregunta, Hecho::DelDocumento(DelDocumento::Llego));
    assert_eq!(m.va(&id).estado, Estado::RecibidoSinResultado);
    assert_eq!(
        m.historia(&id),
        ["pedido", "sale", "tarde", "respuesta", "tarde", "respuesta"]
    );
    // Una respuesta de otra cosa es un error del programa.
    let hecho = Hecho::DelEnvio(DelEnvio::Aceptado);
    m.almacen
        .contestaron(&pregunta, hecho, "", m.momento)
        .unwrap_err();
    m.almacen
        .contestaron(&salida, Hecho::NoSeEntendio, "", m.momento)
        .unwrap_err();
}

/// Lo que contradice un resultado final se guarda y no lo pisa.
#[test]
fn el_resultado_final_no_se_pisa() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(77));
    let tarea = m.espera_lo_que_toca();
    assert_eq!(tarea.toca, Toca::PreguntarPorEnvio(77));
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::SinResultado));
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::Aceptado));
    m.pasan(100 * MINUTO);
    assert_eq!(m.toca(), None);
    let tarea = m.almacen.preguntar_ahora("e", &id, m.momento).unwrap();
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::Rechazado));
    assert_eq!(m.va(&id).estado, Estado::Aceptado);
    let historia = m.almacen.envio("e", &id).unwrap().1;
    let ultima = historia.last().unwrap();
    assert_eq!(
        (ultima.hecho.as_str(), ultima.dicho.as_str()),
        ("contradice", "lo que dijo")
    );
    assert_eq!(
        (ultima.estado, ultima.track_id),
        (Estado::Aceptado, Some(77))
    );
    no_se_envia(m.almacen.pedir_envio("e", &id, m.momento));
}

/// Un día en revisión, con el programa andando: deja de preguntar solo, y queda anotado.
#[test]
fn se_demora_una_sola_vez() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(77));
    let tarea = m.espera_lo_que_toca();
    m.pasan(24 * 60 * MINUTO);
    let demorado = Estado::Detenido(Motivo::Demora);
    assert_eq!(m.va(&id).estado, Estado::Recibido);
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::SinResultado));
    assert_eq!(m.va(&id).estado, demorado);
    assert_eq!(m.toca(), None);
    assert_eq!(m.historia(&id), ["pedido", "sale", "respuesta", "demora"]);

    let id = m.factura("e", "2");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(78));
    m.pasan(25 * 60 * MINUTO);
    assert_eq!(m.toca(), None);
    m.pasan(MINUTO);
    assert_eq!(m.toca(), None);
    assert_eq!(m.va(&id).estado, demorado);
    assert_eq!(m.historia(&id), ["pedido", "sale", "respuesta", "demora"]);
}

/// Aunque el código se equivoque, la base no deja borrar ni cambiar lo que pasó.
#[test]
fn la_base_cuida_lo_guardado() {
    let m = Mesa::nueva();
    let id = m.factura("e", "1");
    let otra = m.factura("e", "2");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
    m.no_deja("DELETE FROM envio_historia", "no se borra");
    m.no_deja("UPDATE envio_historia SET dicho = ''", "no se cambia");
    m.no_deja(
        "INSERT OR REPLACE INTO envio_historia SELECT * FROM envio_historia LIMIT 1",
        "no se cambia",
    );
    m.no_deja("DELETE FROM envios", "no se borra");
    m.no_deja(
        "INSERT OR REPLACE INTO envios SELECT * FROM envios",
        "no se reemplaza",
    );
    m.no_deja("UPDATE envios SET sobre = x'00'", "no cambia");
    m.no_deja("UPDATE envios SET sobre = NULL, huella = NULL", "no cambia");
    m.no_deja("UPDATE envios SET huella = zeroblob(32)", "no cambia");
    m.no_deja("UPDATE envios SET duda = 0", "no vuelve");
    m.no_deja(
        &format!("UPDATE envios SET documento_id = '{otra}'"),
        "no cambia de documento",
    );
    m.no_deja("UPDATE base SET andando = -1", "no vuelve");
    m.almacen
        .con()
        .execute("UPDATE envios SET sin_reenvio = 1", [])
        .unwrap();
    m.no_deja("UPDATE envios SET sin_reenvio = 0", "no vuelve");
    m.almacen
        .con()
        .execute("UPDATE envios SET estado = 'aceptado'", [])
        .unwrap();
    m.no_deja("UPDATE envios SET estado = 'por_enviar'", "no cambia");
}

/// Si los bytes guardados ya no son los de su huella, no sale nada.
#[test]
fn un_sobre_cambiado_no_sale() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoSalio));
    m.almacen
        .con()
        .execute_batch("DROP TRIGGER envios_mismos_bytes; UPDATE envios SET huella = zeroblob(32)")
        .unwrap();
    let tarea = m.espera_lo_que_toca();
    let error = m.almacen.salir(&tarea, m.momento).unwrap_err();
    assert_eq!(error, ErrorAlmacen::NoSeEnvia(SOBRE_DANADO));
    assert_eq!(m.va(&id).estado, Estado::Detenido(Motivo::Danado));
}

#[test]
fn ni_boletas_ni_ajenos_ni_una_base_normal() {
    let m = Mesa::nueva();
    let boleta = m
        .almacen
        .emitir("e", &emision("1", Tipo::Boleta), AHORA)
        .unwrap()
        .valor
        .id;
    no_se_envia(m.almacen.pedir_envio("e", &boleta, m.momento));
    m.no_deja(
        "INSERT INTO envios (documento_id, empresa_id, estado, sin_reenvio, duda, a_mano, reintento,
             no_llego, desde_no_llego, en_revision, visto, sigue, intentos)
         SELECT id, empresa_id, 'por_enviar', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 FROM documentos",
        "otro camino",
    );
    let id = m.factura("e", "2");
    let no_esta = Err(ErrorAlmacen::NoEncontrado);
    assert_eq!(m.almacen.pedir_envio("f", &id, m.momento), no_esta);
    no_se_envia(m.almacen.preguntar_ahora("e", &id, m.momento));

    let (_dir, ruta) = carpeta();
    let normal = Almacen::abrir(&ruta).unwrap();
    let es_normal = Err(ErrorAlmacen::BaseNormal);
    assert_eq!(normal.pedir_envio("e", &id, m.momento), es_normal);
    assert_eq!(normal.que_toca(m.momento), Err(ErrorAlmacen::BaseNormal));
    assert_eq!(normal.envio("e", &id), Err(ErrorAlmacen::BaseNormal));
}

/// Lo que se guarda no trae la llave ni nada con que entrar.
#[test]
fn cada_salida_tiene_su_numero_y_ningun_secreto() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let mut salidas = HashSet::new();
    for _ in 0..3 {
        let tarea = m.espera_lo_que_toca();
        let (tarea, bytes) = m.sale(&tarea);
        let texto = String::from_utf8_lossy(&bytes).to_uppercase();
        assert!(!texto.contains("PRIVATE") && !texto.contains("SEMILLA"));
        assert!(salidas.insert(tarea.salida));
        m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoSalio));
    }
}

/// Se preguntó por A y, antes de la respuesta, el documento volvió a salir y tiene otro número: el
/// rechazo de A no cae sobre B.
#[test]
fn una_respuesta_del_envio_anterior_no_toca_al_nuevo() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(100));
    let por_a = m.espera_lo_que_toca();
    let rechazo = Hecho::DelEnvio(DelEnvio::SobreRechazado);
    m.contestan(&por_a, rechazo);
    m.pedir(&id);
    let tarea = m.espera_lo_que_toca();
    m.contestan(&tarea, FAU);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    // Todavía sin número, y después con el suyo.
    assert_eq!(m.contestan(&por_a, rechazo).estado, Estado::Enviando);
    m.contestan(&tarea, recibido(200));
    for hecho in [rechazo, Hecho::DelEnvio(DelEnvio::Rechazado)] {
        let va = m.contestan(&por_a, hecho);
        assert_eq!((va.estado, va.track_id), (Estado::Recibido, Some(200)));
    }
    // Aunque le dieran el mismo número, es otra salida.
    let por_b = m.espera_lo_que_toca();
    let otra_salida = Tarea {
        salida: por_a.salida,
        ..por_b.clone()
    };
    let otro_numero = Tarea {
        toca: por_a.toca,
        ..por_b.clone()
    };
    for mezcla in [otra_salida, otro_numero] {
        assert_eq!(m.contestan(&mezcla, rechazo).estado, Estado::Recibido);
    }
    assert_eq!(m.historia(&id).iter().filter(|h| *h == "tarde").count(), 5);
    let va = m.contestan(&por_b, Hecho::DelEnvio(DelEnvio::Aceptado));
    assert_eq!(va.estado, Estado::Aceptado);
}

fn danar(m: &Mesa, id: &str) {
    let con = m.almacen.con();
    let sql: String = con
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'envios_mismos_bytes'",
            [],
            |f| f.get(0),
        )
        .unwrap();
    con.execute_batch(&format!(
        "DROP TRIGGER envios_mismos_bytes;
         UPDATE envios SET huella = zeroblob(32) WHERE documento_id = '{id}'; {sql}"
    ))
    .unwrap();
}

/// Un sobre dañado detiene a su documento, y salen los demás: de su empresa y de otra.
#[test]
fn uno_danado_no_tapa_a_los_demas() {
    let mut m = Mesa::nueva();
    let (malo, bueno) = (m.factura("e", "1"), m.factura("e", "2"));
    let ajeno = m.factura("f", "3");
    m.pedir(&malo);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoSalio));
    danar(&m, &malo);
    m.pasan(MINUTO);
    let tarea = m.toca().unwrap();
    assert_eq!(tarea.documento_id, malo);
    m.pedir(&bueno);
    m.almacen.pedir_envio("f", &ajeno, m.momento).unwrap();
    no_se_envia(m.almacen.salir(&tarea, m.momento));
    assert_eq!(m.va(&malo).estado, Estado::Detenido(Motivo::Danado));
    assert_eq!(m.historia(&malo).last().unwrap(), "no_sale");
    let dicho = m.almacen.envio("e", &malo).unwrap().1.pop().unwrap().dicho;
    assert!(dicho.contains("dañado"), "{dicho}");
    for id in [&bueno, &ajeno] {
        let tarea = m.toca().unwrap();
        assert_eq!(&tarea.documento_id, id);
        let (tarea, _) = m.sale(&tarea);
        m.contestan(&tarea, recibido(3));
    }
    // Se pide de nuevo: se pregunta antes, y no gira.
    m.pedir(&malo);
    let mut vueltas = 0;
    while m.va(&malo).reintento || m.va(&malo).estado == Estado::PorEnviar {
        vueltas += 1;
        assert!(vueltas < 100);
        let tarea = m.espera_lo_que_toca();
        match tarea.toca {
            Toca::Enviar => no_se_envia(m.almacen.salir(&tarea, m.momento)),
            // Para preguntar no hacen falta esos bytes.
            Toca::PreguntarPorDocumento => {
                m.almacen.sobre(&tarea, m.momento).unwrap();
                m.contestan(&tarea, FAU);
            }
            _ => drop(m.contestan(&tarea, Hecho::NoSeEntendio)),
        }
    }
    assert_eq!(m.va(&malo).estado, Estado::Detenido(Motivo::Danado));
}

/// El dañado es el documento: ni sale, ni se puede preguntar por él. No queda preguntando siempre.
#[test]
fn un_documento_danado_se_detiene() {
    for ya_salio in [false, true] {
        let mut m = Mesa::nueva();
        let id = m.factura("e", "1");
        m.pedir(&id);
        if ya_salio {
            let (tarea, _) = m.sale(&m.toca().unwrap());
            m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
            danar(&m, &id);
        }
        m.almacen
            .con()
            .execute_batch(
                "DROP TRIGGER documentos_no_se_editan;
                 UPDATE documentos SET xml = CAST(replace(CAST(xml AS TEXT), 'Pan', 'Paz') AS BLOB)",
            )
            .unwrap();
        let tarea = m.espera_lo_que_toca();
        let hecho = if ya_salio {
            m.almacen.sobre(&tarea, m.momento).map(drop)
        } else {
            m.almacen.salir(&tarea, m.momento).map(drop)
        };
        assert_eq!(hecho, Err(ErrorAlmacen::NoSeEnvia(DOCUMENTO_DANADO)));
        let va = m.va(&id);
        assert_eq!(
            (va.estado, va.duda),
            (Estado::Detenido(Motivo::Danado), ya_salio)
        );
        m.pasan(100 * MINUTO);
        assert_eq!(m.toca(), None);
    }
}

/// La falla no es del documento: sigue por enviar y espera cada vez más. Los otros van igual.
#[test]
fn si_falla_por_otra_cosa_espera_sin_girar() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    let ajeno = m.factura("f", "2");
    m.pedir(&id);
    m.almacen.pedir_envio("f", &ajeno, m.momento).unwrap();
    // El certificado de esa empresa no se puede abrir.
    m.almacen
        .con()
        .execute_batch("UPDATE certificados SET llave_cifrada = x'00' WHERE empresa_id = 'e'")
        .unwrap();
    let tarea = m.toca().unwrap();
    assert_eq!(tarea.documento_id, id);
    m.almacen.salir(&tarea, m.momento).unwrap_err();
    let tarea = m.toca().unwrap();
    assert_eq!(tarea.documento_id, ajeno);
    let (tarea, _) = m.sale(&tarea);
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoRecibido { status: 5 }));
    let mut intentos = 0;
    for _ in 0..180 {
        while let Some(tarea) = m.toca() {
            intentos += 1;
            assert!(intentos < 100, "gira");
            m.almacen.salir(&tarea, m.momento).unwrap_err();
        }
        m.pasan(MINUTO);
    }
    assert!((4..=9).contains(&intentos), "{intentos}");
    assert_eq!(m.va(&id).estado, Estado::PorEnviar);
}

/// Con el disco malo tampoco gira, y al volver sigue.
#[test]
fn con_el_disco_malo_se_espera() {
    for paso in [
        Paso::Preparar,
        Paso::Confirmar,
        Paso::Terminar,
        Paso::Entregar,
    ] {
        let mut m = Mesa::nueva();
        let id = m.factura("e", "1");
        m.pedir(&id);
        let mut intentos = 0;
        fallando(paso, corte, || {
            for _ in 0..600 {
                match m.almacen.que_toca(m.momento) {
                    Ok(None) => {}
                    Ok(Some(tarea)) => {
                        intentos += 1;
                        m.almacen.salir(&tarea, m.momento).unwrap_err();
                    }
                    Err(_) => intentos += 1,
                }
                m.pasan(1);
            }
        });
        assert!((2..=11).contains(&intentos), "{paso:?} {intentos}");
        let tarea = m.espera_lo_que_toca();
        assert_eq!(tarea.toca, Toca::Enviar);
        m.sale(&tarea);
    }
    // Ni siquiera se puede anotar la espera.
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let tarea = m.toca().unwrap();
    m.almacen
        .con()
        .execute_batch("PRAGMA query_only = 1")
        .unwrap();
    m.almacen.salir(&tarea, m.momento).unwrap_err();
    assert_eq!(m.toca(), None);
    m.almacen
        .con()
        .execute_batch("PRAGMA query_only = 0")
        .unwrap();
    assert_eq!(m.toca(), None);
    m.pasan(MINUTO);
    m.sale(&m.toca().unwrap());
}

/// Pregunta hasta que toque enviar, y siempre dicen que no llegó.
fn hasta_que_salga(m: &mut Mesa) -> Tarea {
    loop {
        let tarea = m.espera_lo_que_toca();
        if tarea.toca == Toca::Enviar {
            return tarea;
        }
        m.contestan(&tarea, FAU);
    }
}

/// Con el sobre rechazado, la persona pide otro: hora nueva, los mismos bytes del documento, y el
/// anterior queda en la historia. Desde ahí el nuevo es el que no cambia.
#[test]
fn otro_sobre_si_rechazaron_el_anterior() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    let otro = |m: &Mesa| m.almacen.pedir_otro_sobre("e", &id, m.momento);
    no_se_envia(otro(&m));
    m.pedir(&id);
    no_se_envia(otro(&m));
    let (tarea, primero) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(1));
    no_se_envia(otro(&m));
    let tarea = m.espera_lo_que_toca();
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::SobreRechazado));

    // Sin pedirlo así, van los de siempre.
    m.pedir(&id);
    let tarea = hasta_que_salga(&mut m);
    no_se_envia(otro(&m));
    let (tarea, igual) = m.sale(&tarea);
    assert_eq!(igual, primero);
    m.contestan(&tarea, recibido(2));
    let tarea = m.espera_lo_que_toca();
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::SobreRechazado));

    // También si ya había pedido reintentar. Se pregunta antes.
    m.pedir(&id);
    otro(&m).unwrap();
    otro(&m).unwrap();
    let tarea = m.espera_lo_que_toca();
    assert_eq!(tarea.toca, Toca::PreguntarPorDocumento);
    let tarea = hasta_que_salga(&mut m);
    m.momento.hora += time::Duration::days(3);
    // Falla al salir: no se perdió que era otro.
    fallando(Paso::Confirmar, corte, || {
        m.almacen.salir(&tarea, m.momento).unwrap_err();
    });
    let tarea = hasta_que_salga(&mut m);
    let (tarea, nuevo) = m.sale(&tarea);
    assert_ne!(nuevo, primero);
    let documento = |bytes: &[u8]| {
        let texto = String::from_utf8_lossy(bytes).into_owned();
        let (desde, hasta) = (texto.find("<DTE").unwrap(), texto.find("</DTE>").unwrap());
        texto[desde..hasta].to_string()
    };
    assert_eq!(documento(&nuevo), documento(&primero));
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoSalio));
    let viejos: Vec<Vec<u8>> = {
        let con = m.almacen.con();
        let sql = "SELECT sobre FROM envio_historia WHERE sobre IS NOT NULL";
        let mut consulta = con.prepare(sql).unwrap();
        let filas = consulta.query_map([], |f| f.get(0)).unwrap();
        filas.map(Result::unwrap).collect()
    };
    assert_eq!(viejos, [primero]);
    // El nuevo ya no cambia.
    m.no_deja("UPDATE envios SET sobre = x'00'", "no cambia");
    let tarea = m.espera_lo_que_toca();
    let (_, otra_vez) = m.sale(&tarea);
    assert_eq!(otra_vez, nuevo);
}

/// Pidió otro sobre y se notó una copia: desde ahí son los mismos bytes, salvo que lo pida de nuevo.
#[test]
fn una_copia_olvida_que_era_otro_sobre() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, primero) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(1));
    let tarea = m.espera_lo_que_toca();
    m.contestan(&tarea, Hecho::DelEnvio(DelEnvio::SobreRechazado));
    m.almacen.pedir_otro_sobre("e", &id, m.momento).unwrap();
    crate::escribir_en(&mut m.almacen.con(), |tx| cambiar_por_copia(tx, AHORA)).unwrap();
    m.almacen
        .con()
        .execute_batch("UPDATE base SET copia_anotada = 0")
        .unwrap();
    assert_eq!(m.va(&id).estado, Estado::EnvioRechazado);
    m.pedir(&id);
    let tarea = hasta_que_salga(&mut m);
    assert_eq!(m.sale(&tarea).1, primero);
}

/// Dos hilos miran el reloj y guardan en el otro orden: ese rato no se cuenta dos veces.
#[test]
fn un_reloj_desordenado_no_cuenta_dos_veces() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
    let tarea = m.espera_lo_que_toca();
    m.contestan(&tarea, FAU);
    let antes = m.momento;
    m.pasan(10 * MINUTO);
    let despues = m.momento;
    for momento in [despues, antes, despues, antes, despues] {
        m.momento = momento;
        m.contestan(&tarea, Hecho::NoSeEntendio);
    }
    assert_eq!(m.va(&id).desde_no_llego, Duration::from_mins(10));
}

/// Lo que dicen no llena la base.
#[test]
fn lo_que_dicen_se_corta() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
    let tarea = m.espera_lo_que_toca();
    let largo = format!("TOKEN=[tapado] {}", "ñ".repeat(10_000_000));
    m.almacen
        .contestaron(
            &tarea,
            Hecho::DelDocumento(DelDocumento::Llego),
            &largo,
            m.momento,
        )
        .unwrap();
    assert_eq!(m.va(&id).estado, Estado::RecibidoSinResultado);
    let dicho = m.almacen.envio("e", &id).unwrap().1.pop().unwrap().dicho;
    assert_eq!(dicho.chars().count(), 16_000);
    assert!(largo.starts_with(&dicho));
}

#[path = "pruebas_envios_azar.rs"]
mod azar;
#[path = "pruebas_envios_copias.rs"]
mod copias;
#[path = "pruebas_envios_fallas.rs"]
mod fallas;
