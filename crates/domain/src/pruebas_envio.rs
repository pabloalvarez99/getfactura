#![allow(clippy::unwrap_used)]

use super::*;

const NO: Hecho = Hecho::DelDocumento(DelDocumento::NoLlego);

fn en(estado: Estado) -> Seguimiento {
    Seguimiento {
        estado,
        ..Seguimiento::default()
    }
}

fn dar(desde: Seguimiento, hechos: &[Hecho]) -> Seguimiento {
    hechos
        .iter()
        .fold(desde, |ahora, hecho| ahora.siguiente(*hecho).unwrap())
}

const TODOS: [Estado; 17] = [
    Estado::Firmado,
    Estado::PorEnviar,
    Estado::Enviando,
    Estado::SinSaber,
    Estado::Recibido,
    Estado::RecibidoSinResultado,
    Estado::Detenido(Motivo::NoRecibido { status: 7 }),
    Estado::Detenido(Motivo::NoLlego),
    Estado::Detenido(Motivo::NoCalza),
    Estado::Detenido(Motivo::Anulado),
    Estado::Detenido(Motivo::Otro),
    Estado::Detenido(Motivo::Demora),
    Estado::Detenido(Motivo::Danado),
    Estado::EnvioRechazado,
    Estado::Aceptado,
    Estado::ConReparos,
    Estado::Rechazado,
];

/// Como queda de verdad: con número solo si lo tiene.
fn real(estado: Estado) -> Seguimiento {
    let con_numero =
        estado.es_final() || matches!(estado, Estado::Recibido | Estado::Detenido(Motivo::Demora));
    Seguimiento {
        track_id: con_numero.then_some(9),
        ..en(estado)
    }
}

#[test]
fn cada_respuesta_al_enviar() {
    let enviando = en(Estado::Enviando);
    let queda = |respuesta| dar(enviando, &[Hecho::AlEnviar(respuesta)]);
    let recibido = queda(AlEnviar::Recibido { track_id: 5 });
    assert_eq!(
        (recibido.estado, recibido.track_id, recibido.duda),
        (Estado::Recibido, Some(5), false)
    );
    let no = queda(AlEnviar::NoRecibido { status: 7 });
    assert_eq!(
        (no.estado, no.duda),
        (Estado::Detenido(Motivo::NoRecibido { status: 7 }), false)
    );
    assert_eq!(queda(AlEnviar::NoSalio).estado, Estado::PorEnviar);
    for duda in [
        queda(AlEnviar::SinSaber),
        dar(enviando, &[Hecho::SeCorto]),
        dar(enviando, &[Hecho::EsCopia]),
    ] {
        assert_eq!((duda.estado, duda.duda), (Estado::SinSaber, true));
    }
    // La que llegó tarde a una copia todavía sirve, y las otras no aclaran nada.
    let tarde = dar(enviando, &[Hecho::EsCopia]);
    let llego = dar(
        tarde,
        &[Hecho::AlEnviar(AlEnviar::Recibido { track_id: 5 })],
    );
    assert_eq!((llego.estado, llego.track_id), (Estado::Recibido, Some(5)));
    for respuesta in [AlEnviar::NoRecibido { status: 1 }, AlEnviar::NoSalio] {
        assert_eq!(dar(tarde, &[Hecho::AlEnviar(respuesta)]), tarde);
    }
}

#[test]
fn solo_sale_lo_que_esta_en_la_fila() {
    for estado in TODOS {
        let salio = real(estado).siguiente(Hecho::Sale);
        if estado == Estado::PorEnviar {
            assert_eq!(salio.unwrap().estado, Estado::Enviando);
        } else {
            assert_eq!(salio, Err(NoVa::NoSeEnvia), "{estado:?}");
            assert_ne!(real(estado).toca(), Toca::Enviar, "{estado:?}");
        }
    }
}

/// Lo que se pide a mano no sale: primero se pregunta.
#[test]
fn quien_se_puede_pedir() {
    for estado in TODOS {
        let pedido = real(estado).siguiente(Hecho::Pidio);
        match estado {
            Estado::Firmado => assert_eq!(pedido.unwrap().estado, Estado::PorEnviar),
            Estado::EnvioRechazado
            | Estado::Detenido(
                Motivo::NoRecibido { .. } | Motivo::NoLlego | Motivo::Otro | Motivo::Danado,
            ) => {
                let pedido = pedido.unwrap();
                assert_eq!(pedido.estado, estado);
                assert_eq!(pedido.toca(), Toca::PreguntarPorDocumento);
            }
            _ => assert_eq!(pedido, Err(NoVa::NoSeEnvia), "{estado:?}"),
        }
    }
}

#[test]
fn tres_veces_no_en_una_hora_y_un_solo_reenvio() {
    let media = Hecho::Paso(HORA / 2);
    let casi = Hecho::Paso(HORA / 2 - Duration::from_secs(1));
    let sin_saber = dar(en(Estado::Enviando), &[Hecho::SeCorto]);
    // El tiempo de antes de la primera no cuenta, y lo que no se entiende ni suma ni borra.
    let antes = dar(sin_saber, &[Hecho::Paso(9 * HORA), NO, casi, NO, media, NO]);
    assert_eq!((antes.estado, antes.no_llego), (Estado::SinSaber, 3));
    let dos = dar(sin_saber, &[NO, media, Hecho::NoSeEntendio, media, NO]);
    assert_eq!(dos.estado, Estado::SinSaber);
    let tres = dar(dos, &[NO]);
    assert_eq!((tres.estado, tres.a_mano), (Estado::PorEnviar, false));

    // Aunque no alcance a salir, ya está gastado.
    let otra = dar(
        tres,
        &[
            Hecho::Sale,
            Hecho::AlEnviar(AlEnviar::NoSalio),
            Hecho::Sale,
            Hecho::AlEnviar(AlEnviar::SinSaber),
        ],
    );
    let fin = dar(otra, &[NO, media, NO, media, NO]);
    assert_eq!(fin.estado, Estado::Detenido(Motivo::NoLlego));
    // La persona sí puede, con otros tres.
    let pedido = dar(fin, &[NO, NO, NO, Hecho::Pidio, NO, media, NO, media]);
    assert_eq!(pedido.estado, fin.estado);
    assert_eq!(dar(pedido, &[Hecho::Pidio]), pedido, "no empieza de nuevo");
    let sale = dar(pedido, &[NO]);
    assert_eq!((sale.estado, sale.a_mano), (Estado::PorEnviar, true));
}

/// Un solo «no llegó» basta si dijeron claramente que no, y nunca hubo dudas.
#[test]
fn a_mano_basta_uno_solo_si_nunca_hubo_dudas() {
    for estado in [
        Estado::EnvioRechazado,
        Estado::Detenido(Motivo::NoRecibido { status: 1 }),
    ] {
        let claro = dar(en(estado), &[Hecho::Pidio, NO]);
        assert_eq!(claro.estado, Estado::PorEnviar);
        let dudoso = Seguimiento {
            duda: true,
            ..en(estado)
        };
        assert_eq!(dar(dudoso, &[Hecho::Pidio, NO]).estado, estado);
    }
}

#[test]
fn a_las_24_horas_se_detiene_y_se_puede_preguntar_igual() {
    let recibido = real(Estado::Recibido);
    let casi = dar(
        recibido,
        &[
            Hecho::Paso(23 * HORA),
            Hecho::DelEnvio(DelEnvio::SinResultado),
            Hecho::NoSeEntendio,
        ],
    );
    assert_eq!(casi.estado, Estado::Recibido);
    let demora = dar(casi, &[Hecho::Paso(HORA)]);
    assert_eq!(demora.estado, Estado::Detenido(Motivo::Demora));
    assert_eq!(
        (demora.toca(), demora.pregunta()),
        (Toca::Nada, Toca::PreguntarPorEnvio(9))
    );
    for desde in [casi, demora] {
        for (respuesta, estado) in [
            (DelEnvio::Aceptado, Estado::Aceptado),
            (DelEnvio::ConReparos, Estado::ConReparos),
            (DelEnvio::Rechazado, Estado::Rechazado),
            (DelEnvio::SobreRechazado, Estado::EnvioRechazado),
        ] {
            let queda = dar(desde, &[Hecho::DelEnvio(respuesta)]);
            assert_eq!(queda.estado, estado);
            assert_eq!(queda.track_id.is_some(), estado.es_final());
        }
    }
}

#[test]
fn un_resultado_final_no_se_pisa() {
    for estado in [Estado::Aceptado, Estado::ConReparos, Estado::Rechazado] {
        let fin = real(estado);
        let contradicen = [
            DelEnvio::Aceptado,
            DelEnvio::ConReparos,
            DelEnvio::Rechazado,
            DelEnvio::SobreRechazado,
        ]
        .map(Hecho::DelEnvio);
        let cuantas = contradicen
            .iter()
            .filter(|h| fin.siguiente(**h) == Err(NoVa::Contradice))
            .count();
        assert_eq!(cuantas, 3, "{estado:?}");
        assert_eq!(fin.siguiente(NO), Err(NoVa::Contradice));
        let iguales = [
            Hecho::EsCopia,
            Hecho::NoPuedeSalir,
            Hecho::SeCorto,
            Hecho::NoSeEntendio,
            Hecho::Paso(99 * HORA),
            Hecho::DelEnvio(DelEnvio::SinResultado),
            Hecho::DelDocumento(DelDocumento::Llego),
        ];
        assert_eq!(dar(fin, &iguales), fin);
    }
}

/// Nada sale solo de una copia, y lo que ya se sabía se conserva.
#[test]
fn en_una_copia() {
    for estado in TODOS {
        let copia = dar(real(estado), &[Hecho::EsCopia]);
        let cambia = matches!(
            estado,
            Estado::Firmado
                | Estado::PorEnviar
                | Estado::Enviando
                | Estado::SinSaber
                | Estado::Detenido(
                    Motivo::NoRecibido { .. } | Motivo::NoLlego | Motivo::Otro | Motivo::Danado
                )
        );
        let queda = if cambia { Estado::SinSaber } else { estado };
        assert_eq!(copia.estado, queda, "{estado:?}");
        assert_eq!(copia.track_id, real(estado).track_id, "{estado:?}");
        assert_eq!(copia.sin_reenvio && copia.duda, !estado.es_final());
        assert_ne!(copia.toca(), Toca::Enviar);
        assert_eq!(dar(copia, &[Hecho::EsCopia]), copia, "{estado:?}");
    }
    // Lo que la persona había pedido en la otra tampoco sigue.
    let pedido = dar(en(Estado::EnvioRechazado), &[Hecho::Pidio, Hecho::EsCopia]);
    assert_eq!(pedido.toca(), Toca::Nada);
}

#[test]
fn la_espera_crece_hasta_una_hora() {
    let minutos = [1, 2, 4, 8, 16, 32, 60, 60];
    for (van, minutos) in (0..).zip(minutos) {
        let entera = Duration::from_secs(60 * minutos);
        assert_eq!(espera(van, 0), entera);
        for azar in [1, 500, 999, u32::MAX] {
            let espera = espera(van, azar);
            assert!(espera <= entera && espera >= entera * 4 / 5, "{espera:?}");
        }
    }
    assert_eq!(espera(u32::MAX, 0), HORA);
}

/// Lo dañado no queda en la fila ni preguntando, y lo que ya se sabía se conserva.
#[test]
fn lo_que_no_puede_salir_se_detiene() {
    let detenido = Estado::Detenido(Motivo::Danado);
    for estado in TODOS {
        let queda = dar(real(estado), &[Hecho::NoPuedeSalir]);
        let espera = match estado {
            Estado::PorEnviar | Estado::SinSaber => detenido,
            _ => estado,
        };
        assert_eq!(queda.estado, espera);
        assert_eq!(queda.track_id, real(estado).track_id);
    }
    let pedido = dar(
        en(Estado::EnvioRechazado),
        &[Hecho::Pidio, Hecho::NoPuedeSalir],
    );
    assert_eq!(
        (pedido.estado, pedido.toca()),
        (Estado::EnvioRechazado, Toca::Nada)
    );
    // Se puede pedir, y como nunca hubo un «no lo recibí» claro, uno no basta.
    let pedido = dar(en(detenido), &[Hecho::Pidio, NO]);
    assert_eq!(pedido.estado, detenido);
}
