//! La conversación entera contra el servidor falso, con documentos inventados y firmados.
use std::sync::LazyLock;
use std::time::Duration;

use getfactura_domain::envio::{AlEnviar, DelDocumento, DelEnvio, Hecho};
use getfactura_domain::{Ficha, Item};
use getfactura_envio::respuestas::{EstadoDocumento, EstadoEnvio, NoCuenta, Token};
use getfactura_envio::{Destino, Enviado, Motivo, Servidor, SinRespuesta, SinSaber, al_preguntar};
use getfactura_fiscal::{
    Caf, Certificado, Emisor, Enviable, FormaDePago, Pedido, Tipo, firmar, preparar, prueba, sobre,
};
use getfactura_sii_falso::{Falla, Paso, SiiFalso, Veredicto};
use rust_decimal::Decimal;
use time::macros::{date, datetime};

const EMISOR: &str = "76123456-0";
const PERSONA: &str = "12345678-5";

fn azar() -> impl getfactura_fiscal::rand_core::CryptoRng {
    getrandom::rand_core::UnwrapErr(getrandom::SysRng)
}

fn ficha(rut: &str, nombre: &str) -> Ficha {
    Ficha {
        identificador: rut.to_string(),
        nombre: nombre.to_string(),
        actividad: "Venta de artículos".to_string(),
        direccion: "Peñalolén 123".to_string(),
        localidad: "Ñuñoa".to_string(),
        correo: "ventas@ejemplo.invalid".to_string(),
        telefono: String::new(),
    }
}

static CERTIFICADO: LazyLock<Certificado> =
    LazyLock::new(|| prueba::certificado("José Ñuñez", PERSONA, &mut azar()).expect("certificado"));

/// Una factura por 1.190, con el folio 7.
static SOBRE: LazyLock<Enviable> = LazyLock::new(|| {
    let empresa = ficha(EMISOR, "Ferretería Ñandú & Compañía");
    let autoridad = prueba::autoridad(&mut azar()).expect("autoridad");
    let dia = date!(2026 - 12 - 01);
    let caf = prueba::caf(&autoridad, &empresa, Tipo::Factura, 1, 10, dia, &mut azar());
    let caf = Caf::leer(caf.expect("caf").secreto(), &autoridad.publica()).expect("abrir caf");
    let pedido = Pedido {
        tipo: Tipo::Factura,
        fecha: date!(2026 - 12 - 04),
        emisor: Emisor {
            ficha: empresa,
            actividades: vec![475_201],
        },
        receptor: Some(ficha("77654321-7", "Señales & Hijos")),
        forma_de_pago: Some(FormaDePago::Contado),
        items: vec![Item {
            descripcion: "Caño".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::from(1000),
            descuento: None,
            impuesto: "iva".to_string(),
        }],
        descuento_global: None,
        referencia: None,
    };
    let (ahora, preparado) = (
        datetime!(2026-12-04 10:20:30),
        preparar(pedido).expect("pedido"),
    );
    let firmado = firmar(&preparado, 7, &caf, &CERTIFICADO, ahora, &mut azar()).expect("firmar");
    let xml = sobre(&[&firmado.xml], &CERTIFICADO, dia, ahora, &mut azar()).expect("sobre");
    Enviable::leer(xml).expect("leer")
});

fn abrir() -> (SiiFalso, Servidor) {
    let sii = SiiFalso::abrir(0).expect("abrir");
    let servidor = Servidor {
        destino: Destino::v4(sii.puerto()),
        plazo: Duration::from_secs(5),
    };
    (sii, servidor)
}

fn token(servidor: &Servidor) -> Token {
    servidor
        .pedir_token(&CERTIFICADO, &mut azar())
        .expect("token")
}

fn numero(enviado: Enviado) -> u64 {
    match enviado {
        Enviado::Recibido { track_id, .. } => track_id,
        otro => panic!("{otro:?}"),
    }
}

#[test]
fn del_sobre_al_resultado() {
    let (sii, servidor) = abrir();
    for (veredicto, estado) in [
        (Veredicto::Aceptado, EstadoEnvio::Aceptado),
        (Veredicto::ConReparos, EstadoEnvio::ConReparos),
        (Veredicto::Rechazado, EstadoEnvio::Rechazado),
        (Veredicto::MalEsquema, EstadoEnvio::SobreRechazado),
        (Veredicto::NuncaTermina, EstadoEnvio::EnProceso),
    ] {
        sii.veredicto(veredicto);
        let token = token(&servidor);
        let numero = numero(servidor.enviar(&SOBRE, &token));
        let (dice, dicho) = servidor
            .estado_envio(&SOBRE, numero, &token)
            .expect("estado");
        assert_eq!(dice, estado);
        assert!(dicho.texto().contains(&format!("TRACKID: {numero}")));
    }
    let recibidos = sii.recibidos();
    assert_eq!(recibidos.len(), 5);
    for recibido in recibidos {
        // Los mismos bytes, cada vez.
        assert_eq!(recibido.sobre, SOBRE.xml());
        assert_eq!((&*recibido.emisor, &*recibido.rut_envia), (EMISOR, PERSONA));
        assert_eq!(
            (recibido.tipo, recibido.folio, &*recibido.total),
            (33, 7, "1190")
        );
    }
}

/// `DOK` solo sale si van bien los once datos, también la fecha y el total.
#[test]
fn preguntar_por_el_documento() {
    let (sii, servidor) = abrir();
    let token = token(&servidor);
    let preguntar = || {
        servidor
            .estado_documento(&SOBRE, &token)
            .map(|(que, _)| que)
    };
    assert_eq!(preguntar(), Ok(EstadoDocumento::NoLlego));
    // Llega y no contesta: después del atraso, aparece.
    sii.fallar(Paso::Envio, [Some(Falla::CortaDespues)]);
    let enviado = servidor.enviar(&SOBRE, &token);
    assert_eq!(
        enviado,
        Enviado::SinSaber(SinSaber::Conexion(Motivo::SeCorto))
    );
    sii.atrasar(1);
    assert_eq!(preguntar(), Ok(EstadoDocumento::NoLlego));
    assert_eq!(preguntar(), Ok(EstadoDocumento::Llego));
    assert_eq!(sii.veces(EMISOR, 33, 7), 1);
}

/// Lo que dice el servidor, como lo que pasó con el documento.
#[test]
fn cada_respuesta_es_un_hecho() {
    let (sii, mut servidor) = abrir();
    let token = token(&servidor);
    let enviar = |servidor: &Servidor| Hecho::from(&servidor.enviar(&SOBRE, &token));
    for (status, hecho) in [
        (1, AlEnviar::NoRecibido { status: 1 }),
        (7, AlEnviar::NoRecibido { status: 7 }),
        (5, AlEnviar::SinSaber),
        (9, AlEnviar::SinSaber),
    ] {
        sii.responder_status([status]);
        assert_eq!(enviar(&servidor), Hecho::AlEnviar(hecho));
    }
    for falla in [Falla::CortaDespues, Falla::Vacia, Falla::DeOtro] {
        sii.fallar(Paso::Envio, [Some(falla)]);
        assert_eq!(enviar(&servidor), Hecho::AlEnviar(AlEnviar::SinSaber));
    }
    let Hecho::AlEnviar(AlEnviar::Recibido { track_id }) = enviar(&servidor) else {
        panic!("no lo recibió");
    };
    assert_eq!(
        sii.recibidos().last().expect("uno").track_id,
        Some(track_id)
    );

    let del_envio = || al_preguntar(&servidor.estado_envio(&SOBRE, track_id, &token));
    for (veredicto, hecho) in [
        (Veredicto::NuncaTermina, DelEnvio::SinResultado),
        (Veredicto::Cuentas([1, 0, 0, 0]), DelEnvio::SinResultado),
        (Veredicto::MalaFirma, DelEnvio::SobreRechazado),
        (Veredicto::ConReparos, DelEnvio::ConReparos),
        (Veredicto::Rechazado, DelEnvio::Rechazado),
        (Veredicto::Aceptado, DelEnvio::Aceptado),
    ] {
        sii.cambiar_veredicto(veredicto);
        assert_eq!(del_envio(), Hecho::DelEnvio(hecho), "{veredicto:?}");
    }
    sii.cambiar_veredicto(Veredicto::Codigo("XYZ"));
    assert_eq!(del_envio(), Hecho::NoSeEntendio);

    let del_documento = || al_preguntar(&servidor.estado_documento(&SOBRE, &token));
    for (codigo, hecho) in [
        ("DOK", DelDocumento::Llego),
        ("ANC", DelDocumento::Llego),
        ("FAU", DelDocumento::NoLlego),
        ("DNK", DelDocumento::NoCalza),
        ("FAN", DelDocumento::Anulado),
        ("FNA", DelDocumento::Otro),
        ("EMP", DelDocumento::Otro),
    ] {
        sii.responder_documento(Some(codigo));
        assert_eq!(del_documento(), Hecho::DelDocumento(hecho), "{codigo}");
    }
    // Un token vencido o una respuesta rota no son respuesta.
    sii.fallar(Paso::EstadoDocumento, [Some(Falla::Trunca)]);
    assert_eq!(del_documento(), Hecho::NoSeEntendio);
    sii.duran(Duration::ZERO, Duration::ZERO);
    assert_eq!(del_documento(), Hecho::NoSeEntendio);
    assert_eq!(del_envio(), Hecho::NoSeEntendio);

    drop(sii);
    servidor.plazo = Duration::from_secs(1);
    assert_eq!(enviar(&servidor), Hecho::AlEnviar(AlEnviar::NoSalio));
}

/// Al enviar, todo lo malo es «sin saber»; nada se toma por un sí ni por un no.
#[test]
fn cada_falla_al_enviar() {
    let (sii, mut servidor) = abrir();
    let token = token(&servidor);
    servidor.plazo = Duration::from_millis(600);
    let conexion = |motivo| SinSaber::Conexion(motivo);
    let confuso = SinSaber::NoCuenta(NoCuenta::NoSeEntiende);
    for (falla, esperado) in [
        (Falla::CortaDurante, conexion(Motivo::SeCorto)),
        (Falla::CortaDespues, conexion(Motivo::SeCorto)),
        (Falla::NoContesta, conexion(Motivo::NoContesto)),
        (
            Falla::Tarde(Duration::from_secs(1)),
            conexion(Motivo::NoContesto),
        ),
        (Falla::Cortada, conexion(Motivo::SeCorto)),
        (Falla::Trunca, confuso.clone()),
        (Falla::Vacia, confuso.clone()),
        (Falla::OtraCodificacion, confuso),
        (Falla::DeOtro, SinSaber::NoCuenta(NoCuenta::DeOtro)),
        (
            Falla::MandaA("http://127.0.0.1:1/".into()),
            conexion(Motivo::Codigo(302)),
        ),
        (Falla::Codigo(500), conexion(Motivo::Codigo(500))),
    ] {
        sii.fallar(Paso::Envio, [Some(falla.clone())]);
        assert_eq!(
            servidor.enviar(&SOBRE, &token),
            Enviado::SinSaber(esperado),
            "{falla:?}"
        );
    }
    sii.fallar(Paso::Envio, [Some(Falla::Enorme)]);
    let enorme = servidor.enviar(&SOBRE, &token);
    assert!(
        matches!(enorme, Enviado::SinSaber(SinSaber::Conexion(_))),
        "{enorme:?}"
    );
    // Corta sin leer el cuerpo: algo pudo salir, así que tampoco se da por no enviado.
    sii.fallar(Paso::Envio, [Some(Falla::CortaAntes)]);
    let corte = servidor.enviar(&SOBRE, &token);
    assert!(
        matches!(corte, Enviado::SinSaber(_) | Enviado::NoSalio(_)),
        "{corte:?}"
    );
    for (status, sabe) in [(1, true), (7, true), (3, false), (5, false), (9, false)] {
        sii.responder_status([status]);
        match servidor.enviar(&SOBRE, &token) {
            Enviado::NoRecibido { status: dice, .. } if sabe => assert_eq!(dice, status),
            Enviado::SinSaber(SinSaber::Dijo { status: dice, .. }) if !sabe => {
                assert_eq!(dice, status);
            }
            otro => panic!("{status}: {otro:?}"),
        }
    }
    // Ahí no escucha nadie, y el sistema no se lo da a otra prueba.
    servidor.destino = Destino::v4(1);
    assert_eq!(
        servidor.enviar(&SOBRE, &token),
        Enviado::NoSalio(Motivo::NoConecto)
    );
}

#[test]
fn cada_falla_al_preguntar() {
    let (sii, mut servidor) = abrir();
    let token = token(&servidor);
    let numero = numero(servidor.enviar(&SOBRE, &token));
    servidor.plazo = Duration::from_millis(600);
    for falla in [
        Falla::CortaAntes,
        Falla::CortaDurante,
        Falla::CortaDespues,
        Falla::NoContesta,
        Falla::Cortada,
        Falla::Trunca,
        Falla::Vacia,
        Falla::Enorme,
        Falla::OtraCodificacion,
        Falla::MandaA("http://127.0.0.1:1/".into()),
        Falla::Codigo(500),
    ] {
        for paso in [
            Paso::Semilla,
            Paso::Token,
            Paso::EstadoEnvio,
            Paso::EstadoDocumento,
        ] {
            sii.fallar(paso, [Some(falla.clone())]);
        }
        // La primera falla en la semilla, y la segunda en el token.
        for _ in 0..2 {
            assert!(
                servidor.pedir_token(&CERTIFICADO, &mut azar()).is_err(),
                "{falla:?}"
            );
        }
        assert!(
            servidor.estado_envio(&SOBRE, numero, &token).is_err(),
            "{falla:?}"
        );
        assert!(
            servidor.estado_documento(&SOBRE, &token).is_err(),
            "{falla:?}"
        );
    }
    sii.fallar(Paso::EstadoEnvio, [Some(Falla::DeOtro)]);
    let ajeno = servidor
        .estado_envio(&SOBRE, numero, &token)
        .expect_err("ajeno");
    assert_eq!(ajeno, SinRespuesta::NoCuenta(NoCuenta::DeOtro));
    assert!(servidor.estado_envio(&SOBRE, numero, &token).is_ok());
}

/// Vencidos, y sin que la semilla o el token salgan en lo que se muestra o se guarda.
#[test]
fn vencidos_y_sin_secretos_a_la_vista() {
    let (sii, servidor) = abrir();
    let viejo = token(&servidor);
    let numero = numero(servidor.enviar(&SOBRE, &viejo));
    let mut visto = format!(
        "{viejo:?} {:?}",
        servidor.estado_envio(&SOBRE, numero, &viejo)
    );
    sii.duran(Duration::ZERO, Duration::ZERO);
    let error = servidor
        .pedir_token(&CERTIFICADO, &mut azar())
        .expect_err("semilla vencida");
    assert!(
        matches!(error, SinRespuesta::NoCuenta(NoCuenta::Error(_))),
        "{error:?}"
    );
    let envio = servidor.enviar(&SOBRE, &viejo);
    assert!(
        matches!(envio, Enviado::SinSaber(SinSaber::Dijo { status: 5, .. })),
        "{envio:?}"
    );
    let estado = servidor
        .estado_envio(&SOBRE, numero, &viejo)
        .expect_err("token vencido");
    let documento = servidor
        .estado_documento(&SOBRE, &viejo)
        .expect_err("token vencido");
    for error in [&estado, &documento] {
        let vencido = matches!(error, SinRespuesta::NoCuenta(NoCuenta::TokenMalo(_)));
        assert!(vencido, "{error:?}");
    }
    visto += &format!("{error:?} {envio:?} {estado:?} {documento:?}");
    let secretos = sii.secretos();
    assert!(secretos.len() >= 3);
    for secreto in secretos {
        assert!(!visto.contains(&secreto), "{visto}");
    }
}

/// Mira la memoria de otro proceso, que conversó y soltó el token, y busca ahí los secretos.
/// Lo que quede en el sistema o en el disco de intercambio no se ve desde aquí.
#[cfg(target_os = "linux")]
#[test]
fn al_soltarlos_no_quedan_en_la_memoria() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    const PUERTO: &str = "GETFACTURA_PRUEBA_PUERTO";
    if let Ok(puerto) = std::env::var(PUERTO) {
        let servidor = Servidor {
            destino: Destino::v4(puerto.parse().expect("puerto")),
            plazo: Duration::from_secs(5),
        };
        let esperar = |aviso: &str| {
            println!("\n{aviso}");
            std::io::stdin()
                .read_line(&mut String::new())
                .expect("seguir");
        };
        let token = token(&servidor);
        let numero = numero(servidor.enviar(&SOBRE, &token));
        servidor
            .estado_envio(&SOBRE, numero, &token)
            .expect("envío");
        servidor
            .estado_documento(&SOBRE, &token)
            .expect("documento");
        esperar("CON EL");
        drop(token);
        esperar("SIN EL");
        return;
    }
    let (sii, _) = abrir();
    let mut hijo = Command::new(std::env::current_exe().expect("ruta"))
        .args([
            "--exact",
            "al_soltarlos_no_quedan_en_la_memoria",
            "--nocapture",
        ])
        .env(PUERTO, sii.puerto().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("correr");
    let mut lineas = BufReader::new(hijo.stdout.take().expect("salida")).lines();
    let mut teclado = hijo.stdin.take().expect("entrada");
    let mut mirar = |aviso: &str| {
        let llego = lineas.by_ref().any(|linea| linea.expect("línea") == aviso);
        assert!(llego, "{aviso}");
        let secretos = sii.secretos();
        assert_eq!(secretos.len(), 2);
        let vistos = secretos
            .iter()
            .map(|secreto| en_memoria(hijo.id(), secreto.as_bytes()));
        let vistos: Vec<usize> = vistos.collect();
        teclado.write_all(b"\n").expect("seguir");
        vistos
    };
    let (con, sin) = (mirar("CON EL"), mirar("SIN EL"));
    assert!(hijo.wait().expect("terminar").success());
    assert!(
        con.iter().all(|veces| *veces > 0),
        "no se está mirando bien: {con:?}"
    );
    assert_eq!(sin, [0, 0], "antes: {con:?}");
}

/// Cuántas veces está en lo que ese proceso puede escribir.
#[cfg(target_os = "linux")]
fn en_memoria(proceso: u32, secreto: &[u8]) -> usize {
    use std::os::unix::fs::FileExt;

    let mapa = std::fs::read_to_string(format!("/proc/{proceso}/maps")).expect("mapa");
    let memoria = std::fs::File::open(format!("/proc/{proceso}/mem")).expect("memoria");
    let mut veces = 0;
    for linea in mapa.lines().filter(|linea| linea.contains(" rw")) {
        let rango = linea
            .split(' ')
            .next()
            .and_then(|rango| rango.split_once('-'));
        let (desde, hasta) = rango.expect("rango");
        let numero = |texto| u64::from_str_radix(texto, 16).expect("número");
        let (desde, hasta) = (numero(desde), numero(hasta));
        let mut bytes = vec![0; usize::try_from(hasta - desde).expect("largo")];
        // Hay zonas del sistema que no se dejan leer.
        if memoria.read_exact_at(&mut bytes, desde).is_ok() {
            let empieza = bytes
                .iter()
                .enumerate()
                .filter(|(_, byte)| **byte == secreto[0]);
            veces += empieza
                .filter(|(i, _)| bytes[*i..].starts_with(secreto))
                .count();
        }
    }
    veces
}
