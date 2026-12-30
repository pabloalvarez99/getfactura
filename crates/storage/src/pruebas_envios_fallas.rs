//! Contrato del envío, sección 5, punto 9: falle lo que falle, el ciclo nunca repite sin pausa, y
//! uno que falla no tapa a los demás.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use super::*;

const TOKEN: &str = "ESTADO: 001\nGLOSA: Falta TOKEN= en la cookie";

/// Uno que ya salió y no se sabe si llegó.
fn sin_saber(m: &Mesa, empresa: &str, clave: &str) -> String {
    let id = m.factura(empresa, clave);
    m.almacen.pedir_envio(empresa, &id, m.momento).unwrap();
    let tarea = m.toca().unwrap();
    assert_eq!(tarea.documento_id, id);
    let (tarea, _) = m.sale(&tarea);
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
    id
}

/// Hace fallar todo lo que se guarde de ese documento, sin tocar su base.
fn no_se_guarda(m: &Mesa, tabla: &str, id: &str) {
    let mut sql = String::new();
    for cuando in ["INSERT", "UPDATE"] {
        sql += &format!(
            "CREATE TEMP TRIGGER falla_{cuando} BEFORE {cuando} ON main.{tabla}
             WHEN NEW.documento_id = '{id}' BEGIN SELECT RAISE(ABORT, 'a propósito'); END;"
        );
    }
    m.almacen.con().execute_batch(&sql).unwrap();
}

fn ya_se_guarda(m: &Mesa) {
    let sql = "DROP TRIGGER falla_INSERT; DROP TRIGGER falla_UPDATE;";
    m.almacen.con().execute_batch(sql).unwrap();
}

/// La respuesta se guarda, con su `TRACKID`; lo que sigue a `TOKEN=`, no.
#[test]
fn una_respuesta_con_token_se_guarda_tapada() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    let dicho = "STATUS 0 TRACKID 77; Cookie: TOKEN=SECRETO9; fin";
    let va = m
        .almacen
        .contestaron(&tarea, recibido(77), dicho, m.momento)
        .unwrap();
    assert_eq!((va.estado, va.track_id), (Estado::Recibido, Some(77)));
    let ultimo = || m.almacen.envio("e", &id).unwrap().1.pop().unwrap().dicho;
    let espera = "STATUS 0 TRACKID 77; Cookie: TOKEN=[tapado]; fin";
    assert_eq!(ultimo(), espera);

    for (dicho, espera) in [
        ("token=SECRETO9", "token=[tapado]"),
        ("x ToKeN \t=\n  SECRETO9 y", "x ToKeN \t=\n  [tapado] y"),
        ("TOKEN=\"SECRETO9\"", "TOKEN=\"[tapado]\""),
        ("TOKEN=[SECRETO9]<b>", "TOKEN=[tapado]<b>"),
        ("TOKEN=[tapado]SECRETO9", "TOKEN=[tapado]"),
        (
            "TOKEN=[tapado] TOKEN=SECRETO9",
            "TOKEN=[tapado] TOKEN=[tapado]",
        ),
        ("TOKEN=a+/b==SECRETO9&x", "TOKEN=[tapado]&x"),
        ("ÑTOKEN=ñSECRETO9 ñ", "ÑTOKEN=[tapado] ñ"),
        (TOKEN, "ESTADO: 001\nGLOSA: Falta TOKEN= [tapado] la cookie"),
        ("TOKEN\"=SECRETO9", "TOKEN\"=[tapado]"),
        ("'token' = 'SECRETO9'", "'token' = '[tapado]'"),
        ("TOKEN= ", "TOKEN= "),
        ("el token no vale", "el token no vale"),
    ] {
        assert_eq!(tapar_token(dicho), espera);
        assert_eq!(tapar_token(espera), espera, "taparlo dos veces da lo mismo");
    }
    let en_disco = ["", "-wal"].iter().any(|sufijo| {
        let archivo = format!("{}{sufijo}", m.ruta.display());
        let bytes = std::fs::read(archivo).unwrap_or_default();
        bytes.windows(8).any(|parte| parte == b"SECRETO9")
    });
    assert!(!en_disco);

    // Preguntando tampoco gira.
    let tarea = m.espera_lo_que_toca();
    m.almacen
        .contestaron(&tarea, Hecho::NoSeEntendio, TOKEN, m.momento)
        .unwrap();
    assert_eq!(m.toca(), None);
}

/// Diez minutos, a diez vueltas por segundo, con el disco que no deja guardar la respuesta.
#[test]
fn si_la_respuesta_no_se_guarda_se_espera() {
    let mut m = Mesa::nueva();
    let id = sin_saber(&m, "e", "1");
    m.pasan(2 * MINUTO);
    m.toca().unwrap();
    let con = |sql: &str| m.almacen.con().execute_batch(sql).unwrap();
    con("PRAGMA query_only = 1");
    let mut preguntas = 0;
    let mut momento = m.momento;
    for _ in 0..6000 {
        if let Ok(Some(tarea)) = m.almacen.que_toca(momento) {
            preguntas += 1;
            let hecho = m.almacen.contestaron(&tarea, FAU, "", momento);
            hecho.unwrap_err();
        }
        momento.andando += Duration::from_millis(100);
    }
    assert!((1..=4).contains(&preguntas), "{preguntas}");
    con("PRAGMA query_only = 0");
    m.momento = momento;
    let tarea = m.espera_lo_que_toca();
    assert_eq!(tarea.documento_id, id);
    assert_eq!(m.contestan(&tarea, FAU).no_llego, 1);
}

/// Lo que contestaron al enviar no se pudo guardar: se guarda después, con su `TRACKID`, y mientras
/// tanto la otra empresa sigue.
#[test]
fn el_trackid_que_no_se_pudo_guardar_no_se_pierde() {
    for tabla in ["envios", "envio_historia"] {
        let mut m = Mesa::nueva();
        let (id, hermano) = (m.factura("e", "1"), m.factura("e", "2"));
        let ajeno = m.factura("f", "3");
        m.pedir(&id);
        m.pedir(&hermano);
        let (tarea, _) = m.sale(&m.toca().unwrap());
        no_se_guarda(&m, tabla, &id);
        let dicho = "TRACKID 88 TOKEN=SECRETO9";
        for _ in 0..2 {
            let hecho = m
                .almacen
                .contestaron(&tarea, recibido(88), dicho, m.momento);
            hecho.unwrap_err();
        }
        m.almacen.pedir_envio("f", &ajeno, m.momento).unwrap();
        let otra = m.espera_lo_que_toca();
        assert_eq!(otra.documento_id, ajeno);
        let (otra, _) = m.sale(&otra);
        m.contestan(&otra, recibido(5));

        ya_se_guarda(&m);
        let va = m.va(&id);
        assert_eq!((va.estado, va.track_id), (Estado::Recibido, Some(88)));
        assert_eq!(m.historia(&id), ["pedido", "sale", "respuesta"]);
        let dicho = m.almacen.envio("e", &id).unwrap().1.pop().unwrap().dicho;
        assert_eq!(dicho, "TRACKID 88 TOKEN=[tapado]");
        // Llega otra vez, y ya no vale. Y sigue el de su empresa.
        m.contestan(&tarea, recibido(99));
        assert_eq!(m.va(&id).track_id, Some(88));
        assert_eq!(m.espera_lo_que_toca().documento_id, hermano);
    }
}

/// Una respuesta que no es de esa pregunta es un error de quien llama, y tampoco deja girando ni
/// tapada a la empresa.
#[test]
fn una_respuesta_que_no_calza_no_gira() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    let mal = |m: &Mesa, tarea: &Tarea| {
        let hecho =
            m.almacen
                .contestaron(tarea, Hecho::DelEnvio(DelEnvio::Aceptado), "", m.momento);
        assert!(matches!(hecho, Err(ErrorAlmacen::Interno(_))));
    };
    mal(&m, &tarea);
    assert_eq!(m.va(&id).estado, Estado::SinSaber);
    let tarea = m.espera_lo_que_toca();
    mal(&m, &tarea);
    assert_eq!(m.toca(), None);
}

/// La espera de uno que falló también queda en la base: cerrar el programa no la salta.
#[test]
fn cerrar_el_programa_no_salta_la_espera() {
    let mut m = Mesa::nueva();
    let id = sin_saber(&m, "e", "1");
    let tarea = m.espera_lo_que_toca();
    no_se_guarda(&m, "envio_historia", &id);
    let llego = Hecho::DelDocumento(DelDocumento::Llego);
    let hecho = m.almacen.contestaron(&tarea, llego, "", m.momento);
    hecho.unwrap_err();
    let mut m = m.reabrir(5);
    assert_eq!(m.toca(), None);
    m.pasan(80);
    assert_eq!(m.toca(), None);
    m.pasan(40);
    assert_eq!(m.toca().unwrap().documento_id, id);
}

/// Al guardar una respuesta que lo cambia, la cuenta parte de nuevo.
#[test]
fn lo_que_costo_antes_no_alarga_lo_que_sigue() {
    let mut m = Mesa::nueva();
    let id = sin_saber(&m, "e", "1");
    no_se_guarda(&m, "envios", &id);
    for _ in 0..6 {
        let tarea = m.espera_lo_que_toca();
        let hecho = m.almacen.contestaron(&tarea, FAU, "", m.momento);
        hecho.unwrap_err();
    }
    ya_se_guarda(&m);
    let tarea = hasta_que_salga(&mut m);
    let (tarea, _) = m.sale(&tarea);
    m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoSalio));
    m.pasan(MINUTO);
    assert_eq!(m.toca().unwrap().toca, Toca::Enviar);
}

/// Murió enviando, y su fila está ilegible: no frena a nadie.
#[test]
fn uno_ilegible_a_medio_enviar_no_tapa_a_la_otra_empresa() {
    let m = Mesa::nueva();
    let (malo, hermano) = (m.factura("e", "1"), m.factura("e", "2"));
    let ajeno = m.factura("f", "3");
    m.pedir(&malo);
    m.pedir(&hermano);
    m.sale(&m.toca().unwrap());
    let sql = format!("UPDATE envios SET track_id = 'x' WHERE documento_id = '{malo}'");
    m.almacen.con().execute_batch(&sql).unwrap();
    let m = m.reabrir(5);
    m.almacen.pedir_envio("f", &ajeno, m.momento).unwrap();
    for id in [&hermano, &ajeno] {
        let tarea = m.toca().unwrap();
        assert_eq!((tarea.toca, &tarea.documento_id), (Toca::Enviar, id));
        let (tarea, _) = m.sale(&tarea);
        m.contestan(&tarea, recibido(5));
    }
    assert_eq!(m.almacen.envios_ilegibles("e").unwrap(), [malo.as_str()]);
    // Y si se repara, no se cree que no salió.
    arreglar(&m);
    let va = m.va(&malo);
    assert_eq!(va.estado, Estado::SinSaber);
    assert!(va.sin_reenvio && va.duda);
}

fn danar(m: &Mesa, id: &str) {
    let sql = format!("UPDATE envios SET track_id = 'x' WHERE documento_id = '{id}'");
    m.almacen.con().execute_batch(&sql).unwrap();
}

fn arreglar(m: &Mesa) {
    let sql = "UPDATE envios SET track_id = NULL WHERE track_id = 'x'";
    m.almacen.con().execute_batch(sql).unwrap();
}

/// La base pasa a ser una copia, y uno no se puede leer. Los demás hacen el cambio, se pregunta por
/// ellos y se puede reanudar y emitir. El ilegible se dice, y no sale solo aunque se repare.
#[test]
fn en_una_copia_uno_ilegible_no_frena_a_nadie() {
    // Con la semilla fija, al reanudar toca preguntar por otro antes de enviar el nuevo.
    super::semilla_de_las_esperas(2);
    for como in ["por_enviar", "enviando", "sin_saber", "reintento"] {
        let m = Mesa::nueva();
        let otros = [m.factura("e", "2"), sin_saber(&m, "f", "3")];
        let malo = m.factura("e", "1");
        m.pedir(&malo);
        if como != "por_enviar" {
            let (tarea, _) = m.sale(&m.toca().unwrap());
            if como == "sin_saber" {
                m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::SinSaber));
            } else if como == "reintento" {
                m.contestan(&tarea, Hecho::AlEnviar(AlEnviar::NoRecibido { status: 6 }));
                m.pedir(&malo);
            }
        }
        danar(&m, &malo);
        let testigo = PathBuf::from(format!("{}{}", m.ruta.display(), crate::testigo::TESTIGO));
        let Mesa {
            _dir,
            ruta,
            almacen,
            ..
        } = m;
        drop(almacen);
        std::fs::remove_file(testigo.join("testigo")).unwrap();
        let mut m = Mesa {
            almacen: abrir(&ruta),
            _dir,
            ruta,
            momento: momento(5),
        };
        let mut preguntas = BTreeMap::new();
        for _ in 0..600 {
            if let Some(tarea) = m.toca() {
                assert_eq!(tarea.toca, Toca::PreguntarPorDocumento, "{como}");
                *preguntas.entry(tarea.documento_id.clone()).or_insert(0) += 1;
                m.contestan(&tarea, Hecho::NoSeEntendio);
            }
            m.pasan(MINUTO);
        }
        assert_eq!(preguntas.len(), 2, "{como}");
        for id in &otros {
            assert!((13..=20).contains(&preguntas[id]), "{como}: {preguntas:?}");
        }
        assert_eq!(m.almacen.envios_ilegibles("e").unwrap(), [malo.as_str()]);
        assert!(m.almacen.envios_ilegibles("f").unwrap().is_empty());

        let pausa = m.almacen.pausa().unwrap().unwrap();
        let usados: Vec<_> = pausa.conocidos.into_iter().map(|c| c.ultimo).collect();
        m.almacen.reanudar(&usados, AHORA).unwrap();
        let nuevo = m.factura("e", "9");
        m.pedir(&nuevo);
        // Las preguntas pendientes de los otros pueden tocar antes: cuándo, depende del azar.
        let tarea = loop {
            let tarea = m.espera_lo_que_toca();
            if tarea.toca == Toca::Enviar {
                break tarea;
            }
            assert!(otros.contains(&tarea.documento_id), "{como}");
            m.contestan(&tarea, Hecho::NoSeEntendio);
        };
        let (tarea, _) = m.sale(&tarea);
        assert_eq!(tarea.documento_id, nuevo, "{como}");
        m.contestan(&tarea, recibido(5));

        arreglar(&m);
        assert!(m.almacen.envios_ilegibles("e").unwrap().is_empty());
        let va = m.va(&malo);
        assert!(va.sin_reenvio && va.duda && !va.reintento, "{como}: {va:?}");
        for _ in 0..600 {
            if let Some(tarea) = m.toca() {
                assert_ne!(tarea.toca, Toca::Enviar, "{como}");
                if tarea.documento_id == malo {
                    m.contestan(&tarea, FAU);
                } else {
                    m.contestan(&tarea, Hecho::NoSeEntendio);
                }
            }
            m.pasan(MINUTO);
        }
    }
}

/// Contestaron, y su fila quedó ilegible: lo que dijeron queda en la historia y nadie espera.
#[test]
fn lo_que_contestaron_a_uno_ilegible_queda_en_la_historia() {
    let mut m = Mesa::nueva();
    let (malo, hermano) = (m.factura("e", "1"), m.factura("e", "2"));
    m.pedir(&malo);
    m.pedir(&hermano);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    danar(&m, &malo);
    let hecho = m
        .almacen
        .contestaron(&tarea, recibido(88), "TRACKID 88", m.momento);
    hecho.unwrap_err();
    assert_eq!(m.espera_lo_que_toca().documento_id, hermano);
    arreglar(&m);
    let (va, historia) = m.almacen.envio("e", &malo).unwrap();
    assert_eq!(va.estado, Estado::SinSaber);
    let ultimo = historia.last().unwrap();
    assert_eq!(
        (ultimo.hecho.as_str(), ultimo.dicho.as_str()),
        ("respuesta", "TRACKID 88")
    );
}

/// Se le acaban las 24 horas a uno y no se deja anotar: los demás siguen, y al volver se anota.
#[test]
fn la_demora_que_no_se_anota_no_tapa_a_los_demas() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let (tarea, _) = m.sale(&m.toca().unwrap());
    m.contestan(&tarea, recibido(5));
    let otros = [sin_saber(&m, "e", "2"), sin_saber(&m, "f", "3")];
    no_se_guarda(&m, "envios", &id);
    m.pasan(25 * 3600);
    let mut preguntas = BTreeMap::new();
    for _ in 0..600 {
        while let Some(tarea) = m.toca() {
            *preguntas.entry(tarea.documento_id.clone()).or_insert(0) += 1;
            m.contestan(&tarea, Hecho::NoSeEntendio);
        }
        m.pasan(MINUTO);
    }
    assert_eq!(preguntas.len(), 2);
    for otro in &otros {
        assert!((13..=20).contains(&preguntas[otro]), "{preguntas:?}");
    }
    ya_se_guarda(&m);
    m.pasan(2 * 3600);
    while let Some(tarea) = m.toca() {
        m.contestan(&tarea, Hecho::NoSeEntendio);
    }
    assert_eq!(m.va(&id).estado, Estado::Detenido(Motivo::Demora));
    assert_eq!(m.historia(&id).last().unwrap(), "demora");
}

/// «No salió» vale para esa vez. Si después sale de verdad, ya no: se creería que no llegó, y
/// saldría dos veces.
#[test]
fn lo_que_no_salio_se_olvida_al_usarlo() {
    let mut m = Mesa::nueva();
    let (id, malo) = (m.factura("e", "1"), m.factura("f", "2"));
    m.almacen.pedir_envio("f", &malo, m.momento).unwrap();
    m.sale(&m.toca().unwrap());
    // El otro queda en `enviando` y no se deja guardar.
    no_se_guarda(&m, "envios", &malo);
    m.almacen.prueba().unwrap().estado().en_curso.clear();
    m.pedir(&id);
    let tarea = m.espera_lo_que_toca();
    assert_eq!(tarea.documento_id, id);
    fallando(Paso::Terminar, corte, || {
        m.almacen.salir(&tarea, m.momento).unwrap_err();
    });
    let tarea = m.espera_lo_que_toca();
    assert_eq!((tarea.toca, &tarea.documento_id), (Toca::Enviar, &id));
    let (tarea, _) = m.sale(&tarea);
    let no_calza = Hecho::DelEnvio(DelEnvio::Aceptado);
    let hecho = m.almacen.contestaron(&tarea, no_calza, "", m.momento);
    hecho.unwrap_err();
    assert_eq!(m.va(&id).estado, Estado::SinSaber);
}

/// Y mientras no se pueda usar, no se olvida: no hay por qué dudar de uno que no salió.
#[test]
fn lo_que_no_salio_espera_a_que_se_guarde() {
    let mut m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let tarea = m.toca().unwrap();
    fallando(Paso::Terminar, corte, || {
        m.almacen.salir(&tarea, m.momento).unwrap_err();
    });
    no_se_guarda(&m, "envios", &id);
    for _ in 0..3 {
        assert_eq!(m.toca(), None);
        m.pasan(MINUTO);
    }
    ya_se_guarda(&m);
    let va = m.va(&id);
    assert_eq!((va.estado, va.duda), (Estado::PorEnviar, false));
}

/// Lo mismo si entre medio se notó que la base es una copia.
#[test]
fn lo_que_no_salio_se_olvida_en_una_copia() {
    let m = Mesa::nueva();
    let id = m.factura("e", "1");
    m.pedir(&id);
    let tarea = m.toca().unwrap();
    m.sale(&tarea);
    let prueba = m.almacen.prueba().unwrap();
    {
        let mut estado = prueba.estado();
        estado.en_curso.clear();
        estado.no_salio = Some(id.clone());
        estado.pausa = Some(crate::testigo::Motivo::SinTestigo);
    }
    assert_eq!(m.va(&id).estado, Estado::SinSaber);
    assert_eq!(prueba.estado().no_salio, None);
}

/// Quien llama quiere enviar con una pregunta: es un error suyo, y tampoco gira.
#[test]
fn salir_con_una_pregunta_no_gira() {
    let mut m = Mesa::nueva();
    let ids = [sin_saber(&m, "e", "1"), sin_saber(&m, "f", "2")];
    m.pasan(2 * MINUTO);
    let mut cuantas = [0; 2];
    for _ in 0..6000 {
        if let Some(tarea) = m.toca() {
            if tarea.documento_id == ids[0] {
                cuantas[0] += 1;
                no_se_envia(m.almacen.salir(&tarea, m.momento));
            } else {
                cuantas[1] += 1;
                m.contestan(&tarea, Hecho::NoSeEntendio);
            }
        }
        m.momento.andando += Duration::from_millis(100);
    }
    assert!(cuantas.iter().all(|n| (1..=4).contains(n)), "{cuantas:?}");
    // Una pregunta de antes tampoco sirve cuando ya le toca salir.
    let nuevo = m.factura("f", "9");
    m.almacen.pedir_envio("f", &nuevo, m.momento).unwrap();
    let tarea = Tarea {
        toca: Toca::PreguntarPorDocumento,
        ..m.toca().unwrap()
    };
    assert_eq!(tarea.documento_id, nuevo);
    no_se_envia(m.almacen.salir(&tarea, m.momento));
    assert_eq!(
        m.almacen.envio("f", &nuevo).unwrap().0.estado,
        Estado::PorEnviar
    );
}

/// Los minutos que deja el contrato entre una pregunta y la siguiente, menos el azar.
fn minimo(van: u32) -> Duration {
    Duration::from_secs(48 * 2_u64.pow(van.min(6)).min(60))
}

/// Cuándo se preguntó o se quiso enviar cada uno, sin que cambiara de estado.
#[derive(Default)]
struct Cuenta {
    estado: Option<(Estado, u32)>,
    seguidas: u32,
    ultima: Option<Duration>,
    total: u32,
}

impl Cuenta {
    fn otra(&mut self, estado: Estado, ahora: Duration, que: &str) {
        // `van` parte de nuevo cuando cambia de estado.
        if self.estado.map(|(e, _)| e) != Some(estado) {
            *self = Cuenta {
                estado: Some((estado, 0)),
                total: self.total,
                ..Cuenta::default()
            };
        }
        if let Some(ultima) = self.ultima {
            let paso = ahora.saturating_sub(ultima);
            let espera = minimo(self.seguidas - 1);
            assert!(
                paso >= espera,
                "{que}: después de {} van {paso:?} y debía esperar {espera:?}",
                self.seguidas
            );
        }
        self.seguidas += 1;
        self.total += 1;
        self.ultima = Some(ahora);
    }
}

/// Uno falla siempre, cada vez de otra forma. En diez horas pregunta lo que deja el contrato, y
/// los otros dos, uno de su empresa, preguntan igual que si nada.
#[test]
fn uno_que_falla_siempre_ni_gira_ni_tapa() {
    std::thread::scope(|hilos| {
        for falla in [
            "envios", "historia", "ilegible", "token", "preparar", "nada",
        ] {
            hilos.spawn(move || uno_falla(falla));
        }
    });
}

fn uno_falla(falla: &str) {
    let mut m = Mesa::nueva();
    let malo = sin_saber(&m, "e", "1");
    let otros = [sin_saber(&m, "e", "2"), sin_saber(&m, "f", "3")];
    match falla {
        "envios" => no_se_guarda(&m, "envios", &malo),
        "historia" => no_se_guarda(&m, "envio_historia", &malo),
        "ilegible" => {
            let sql = format!("UPDATE envios SET track_id = 'x' WHERE documento_id = '{malo}'");
            m.almacen.con().execute_batch(&sql).unwrap();
        }
        _ => {}
    }
    let mut cuentas: BTreeMap<String, Cuenta> = BTreeMap::new();
    let inicio = m.momento.andando;
    while m.momento.andando < inicio + Duration::from_secs(10 * 3600) {
        // Lo que sigue solo se pide varias veces por segundo: aquí, dos por vuelta.
        for _ in 0..2 {
            let Ok(Some(tarea)) = m.almacen.que_toca(m.momento) else {
                continue;
            };
            let id = &tarea.documento_id;
            let cuenta = cuentas.entry(id.clone()).or_default();
            cuenta.otra(Estado::SinSaber, m.momento.andando, falla);
            if *id != malo {
                m.contestan(&tarea, Hecho::NoSeEntendio);
            } else if falla == "preparar" {
                let sql = "PRAGMA query_only";
                m.almacen
                    .con()
                    .execute_batch(&format!("{sql} = 1"))
                    .unwrap();
                m.almacen.sobre(&tarea, m.momento).unwrap_err();
                m.almacen
                    .con()
                    .execute_batch(&format!("{sql} = 0"))
                    .unwrap();
            } else {
                let hecho = match falla {
                    "historia" => Hecho::DelDocumento(DelDocumento::Llego),
                    _ => Hecho::NoSeEntendio,
                };
                let _ = m.almacen.contestaron(&tarea, hecho, TOKEN, m.momento);
            }
        }
        m.pasan(10);
    }
    let total = |id: &String| cuentas.get(id).map_or(0, |c| c.total);
    for id in &otros {
        assert!((13..=20).contains(&total(id)), "{falla}: {}", total(id));
    }
    let espera = if falla == "ilegible" { 0..=0 } else { 13..=20 };
    assert!(espera.contains(&total(&malo)), "{falla}: {}", total(&malo));
}

/// Seis documentos de dos empresas y diez horas, con fallas al azar en cada función del ciclo.
/// Ninguno se intenta antes de lo que deja el contrato, y cuando todo vuelve, todos terminan.
#[test]
fn diez_horas_con_fallas_al_azar() {
    let semilla = std::env::var("GETFACTURA_SEMILLA").map_or(23, |s| s.parse::<u64>().unwrap());
    println!("GETFACTURA_SEMILLA={semilla}");
    // La primera va dos veces: la semilla repite la corrida entera.
    let otra_vez = std::thread::spawn(move || diez_horas(semilla, 0));
    let tandas: Vec<_> = (0..8)
        .map(|tanda| std::thread::spawn(move || diez_horas(semilla, tanda)))
        .collect();
    let mut contadas = [0; 5];
    let mut hechas = Vec::new();
    for tanda in tandas {
        let (suyas, paso_a_paso) = tanda.join().unwrap();
        for (suma, n) in contadas.iter_mut().zip(suyas) {
            *suma += n;
        }
        hechas.push(paso_a_paso);
    }
    assert!(
        otra_vez.join().unwrap().1 == hechas[0],
        "la semilla no repite"
    );
    println!(
        "sin salir {}, sin preguntar {}, guardadas {}, sin guardar {}, terminados {}",
        contadas[0], contadas[1], contadas[2], contadas[3], contadas[4]
    );
    assert!(contadas.iter().all(|n| *n > 10), "{contadas:?}");
}

/// Un documento por su lugar, cuándo le tocó y cómo iba.
type PasoAPaso = Vec<(usize, Duration, Estado)>;

fn diez_horas(semilla: u64, tanda: u64) -> ([u32; 5], PasoAPaso) {
    let mut contadas = [0; 5];
    let mut paso_a_paso = Vec::new();
    semilla_de_las_esperas(semilla + tanda);
    let mut z = (semilla + tanda) * 104_729 + 1;
    let mut azar = move |tope: u64| {
        z ^= z << 13;
        z ^= z >> 7;
        z ^= z << 17;
        (z >> 11) % tope
    };
    let mut m = Mesa::nueva();
    let mut ids = Vec::new();
    for i in 0..6 {
        let empresa = ["e", "f"][i % 2];
        let id = m.factura(empresa, &i.to_string());
        m.almacen.pedir_envio(empresa, &id, m.momento).unwrap();
        ids.push((empresa, id));
    }
    let query_only = |m: &Mesa, si: bool| {
        let sql = format!("PRAGMA query_only = {}", i32::from(si));
        m.almacen.con().execute_batch(&sql).unwrap();
    };
    let mut cuentas: BTreeMap<String, Cuenta> = BTreeMap::new();
    let inicio = m.momento.andando;
    let mut malo_hasta = Duration::ZERO;
    let mut malo = false;
    while m.momento.andando < inicio + Duration::from_secs(10 * 3600) {
        // El disco falla a ratos, de segundos a una hora.
        if m.momento.andando >= malo_hasta {
            malo = !malo && azar(2) == 0;
            query_only(&m, malo);
            malo_hasta = m.momento.andando + Duration::from_secs(1 + azar(3600));
        }
        for _ in 0..2 {
            let Ok(Some(tarea)) = m.almacen.que_toca(m.momento) else {
                continue;
            };
            let (ahora, de) = (m.momento.andando, tarea.empresa_id.as_str());
            let estado = m.almacen.envio(de, &tarea.documento_id).unwrap().0.estado;
            let lugar = ids.iter().position(|(_, id)| *id == tarea.documento_id);
            paso_a_paso.push((lugar.unwrap(), ahora, estado));
            let cuenta = cuentas.entry(tarea.documento_id.clone()).or_default();
            cuenta.otra(estado, ahora, &format!("semilla {semilla}, tanda {tanda}"));
            let tarea = if tarea.toca == Toca::Enviar {
                let paso = [
                    Paso::Preparar,
                    Paso::Confirmar,
                    Paso::Terminar,
                    Paso::Entregar,
                ];
                let hecho = if azar(3) == 0 {
                    let paso = paso[azar(4) as usize];
                    fallando(paso, corte, || m.almacen.salir(&tarea, m.momento))
                } else {
                    m.almacen.salir(&tarea, m.momento)
                };
                let Ok((tarea, _)) = hecho else {
                    contadas[0] += 1;
                    continue;
                };
                tarea
            } else {
                let justo = !malo && azar(5) == 0;
                if justo {
                    query_only(&m, true);
                }
                let sobre = m.almacen.sobre(&tarea, m.momento);
                if justo {
                    query_only(&m, false);
                }
                if sobre.is_err() {
                    contadas[1] += 1;
                    continue;
                }
                tarea
            };
            // Falla justo al guardar lo que contestaron.
            let justo = !malo && azar(4) == 0;
            if justo {
                query_only(&m, true);
            }
            let hecho = match (tarea.toca, azar(6)) {
                (Toca::Enviar, 0) => Hecho::AlEnviar(AlEnviar::NoSalio),
                (Toca::Enviar, 1) => recibido(7),
                (Toca::Enviar, _) => Hecho::AlEnviar(AlEnviar::SinSaber),
                (Toca::PreguntarPorDocumento, 0) => FAU,
                _ => Hecho::NoSeEntendio,
            };
            let guardado = m.almacen.contestaron(&tarea, hecho, TOKEN, m.momento);
            contadas[if guardado.is_ok() { 2 } else { 3 }] += 1;
            if justo {
                query_only(&m, false);
            }
        }
        m.pasan(10);
    }
    // Todo vuelve, y ahora contestan: ninguno quedó tapado ni olvidado.
    query_only(&m, false);
    for _ in 0..300 {
        while let Ok(Some(tarea)) = m.almacen.que_toca(m.momento) {
            let (tarea, hecho) = match tarea.toca {
                Toca::Enviar => (m.sale(&tarea).0, recibido(9)),
                Toca::PreguntarPorEnvio(_) => (tarea, Hecho::DelEnvio(DelEnvio::Aceptado)),
                _ => (tarea, Hecho::DelDocumento(DelDocumento::Llego)),
            };
            m.contestan(&tarea, hecho);
        }
        m.pasan(MINUTO);
    }
    for (empresa, id) in &ids {
        let va = m.almacen.envio(empresa, id).unwrap().0;
        let bien = match va.estado {
            Estado::Aceptado | Estado::RecibidoSinResultado => true,
            // Tres veces dijeron que no llegó, y ya había gastado su reenvío.
            Estado::Detenido(Motivo::NoLlego) => va.sin_reenvio,
            _ => false,
        };
        assert!(bien, "{va:?}, semilla {semilla}, tanda {tanda}");
        contadas[4] += 1;
    }
    (contadas, paso_a_paso)
}
