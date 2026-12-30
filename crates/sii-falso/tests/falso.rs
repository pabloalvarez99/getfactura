//! El servidor falso hace a pedido cada cosa de la sección 6, y cuenta bien lo que recibe.
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use getfactura_sii_falso::{Falla, Paso, SiiFalso, Veredicto};

const EMISOR: &str = "76123456-0";
const PERSONA: &str = "12345678-5";

fn abrir() -> SiiFalso {
    SiiFalso::abrir(0).expect("abrir")
}

/// Manda y lee todo lo que vuelva, hasta que corten o pase el plazo.
fn mandar(
    sii: &SiiFalso,
    ruta: &str,
    encabezados: &str,
    cuerpo: &str,
) -> Result<Vec<u8>, ErrorKind> {
    let mut conexion = TcpStream::connect(("127.0.0.1", sii.puerto())).expect("conectar");
    let plazo = Some(Duration::from_millis(1500));
    conexion.set_read_timeout(plazo).expect("plazo");
    let largo = cuerpo.len();
    let inicio = format!("POST {ruta} HTTP/1.0\r\nContent-Length: {largo}\r\n{encabezados}\r\n");
    conexion
        .write_all(inicio.as_bytes())
        .map_err(|e| e.kind())?;
    // Puede cortar mientras se escribe: lo que importa es qué contesta.
    let _ = conexion.write_all(cuerpo.as_bytes());
    let (mut todo, mut parte) = (Vec::new(), [0; 65536]);
    loop {
        match conexion.read(&mut parte) {
            Ok(0) => return Ok(todo),
            Ok(cuantos) => todo.extend_from_slice(&parte[..cuantos]),
            Err(error) => return Err(error.kind()),
        }
        if todo.len() > 5_000_000 {
            let _ = conexion.shutdown(Shutdown::Both);
            return Ok(todo);
        }
    }
}

fn texto(respuesta: Result<Vec<u8>, ErrorKind>) -> String {
    let texto = String::from_utf8(respuesta.expect("respuesta")).expect("texto");
    texto.replace("&lt;", "<").replace("&gt;", ">")
}

fn dato(texto: &str, etiqueta: &str) -> String {
    let partes = texto.split_once(&format!("<{etiqueta}>"));
    let resto = partes
        .unwrap_or_else(|| panic!("sin {etiqueta}: {texto}"))
        .1;
    resto.split('<').next().expect("dato").trim().to_string()
}

fn semilla(sii: &SiiFalso) -> String {
    dato(
        &texto(mandar(sii, "/DTEWS/CrSeed.jws", "", "<getSeed/>")),
        "SEMILLA",
    )
}

fn pedir_token(sii: &SiiFalso, semilla: &str) -> String {
    let firmado =
        format!("<pszXml>&lt;Semilla&gt;{semilla}&lt;/Semilla&gt;&lt;SignatureValue&gt;x</pszXml>");
    texto(mandar(sii, "/DTEWS/GetTokenFromSeed.jws", "", &firmado))
}

fn token(sii: &SiiFalso) -> String {
    dato(&pedir_token(sii, &semilla(sii)), "TOKEN")
}

fn enviar_crudo(sii: &SiiFalso, token: &str, folio: u32) -> Result<Vec<u8>, ErrorKind> {
    let sobre = format!(
        "<EnvioDTE><Encabezado><TipoDTE>33</TipoDTE><Folio>{folio}</Folio>\
         <FchEmis>2026-12-25</FchEmis><RUTEmisor>{EMISOR}</RUTEmisor>\
         <RUTRecep>77654321-7</RUTRecep><MntTotal>1190</MntTotal></Encabezado></EnvioDTE>"
    );
    let mut cuerpo = String::new();
    for (nombre, valor) in [
        ("rutSender", "12345678"),
        ("dvSender", "5"),
        ("rutCompany", "76123456"),
        ("dvCompany", "0"),
        ("archivo\"; filename=\"a.xml", &sobre),
    ] {
        cuerpo +=
            &format!("--b\r\nContent-Disposition: form-data; name=\"{nombre}\"\r\n\r\n{valor}\r\n");
    }
    cuerpo += "--b--\r\n";
    let encabezados = format!(
        "User-Agent: Mozilla/4.0 (compatible; PROG 1.0)\r\nCookie: TOKEN={token}\r\n\
         Content-Type: multipart/form-data; boundary=b\r\n"
    );
    mandar(sii, "/cgi_dte/UPL/DTEUpload", &encabezados, &cuerpo)
}

fn enviar(sii: &SiiFalso, folio: u32) -> String {
    texto(enviar_crudo(sii, &token(sii), folio))
}

fn parametros(valores: &[(&str, &str)]) -> String {
    let uno = |(nombre, valor): &(&str, &str)| {
        format!("<{nombre} xsi:type=\"xsd:string\">{valor}</{nombre}>")
    };
    valores.iter().map(uno).collect()
}

fn preguntar_envio(sii: &SiiFalso, track_id: &str) -> String {
    let token = token(sii);
    let valores = [
        ("Rut", "76123456"),
        ("Dv", "0"),
        ("TrackId", track_id),
        ("Token", &token),
    ];
    texto(mandar(
        sii,
        "/DTEWS/QueryEstUp.jws",
        "",
        &parametros(&valores),
    ))
}

fn preguntar_documento(sii: &SiiFalso, folio: u32, total: &str) -> String {
    let (token, folio) = (token(sii), folio.to_string());
    let valores = [
        ("RutConsultante", "12345678"),
        ("DvConsultante", "5"),
        ("RutCompania", "76123456"),
        ("DvCompania", "0"),
        ("RutReceptor", "77654321"),
        ("DvReceptor", "7"),
        ("TipoDte", "33"),
        ("FolioDte", &folio),
        ("FechaEmisionDte", "25122026"),
        ("MontoDte", total),
        ("Token", &token),
    ];
    let respuesta = texto(mandar(
        sii,
        "/DTEWS/QueryEstDte.jws",
        "",
        &parametros(&valores),
    ));
    dato(&respuesta, "ESTADO")
}

#[test]
fn una_conversacion_entera() {
    let sii = abrir();
    let respuesta = enviar(&sii, 7);
    assert_eq!(dato(&respuesta, "STATUS"), "0");
    assert_eq!(dato(&respuesta, "RUTSENDER"), PERSONA);
    assert_eq!(dato(&respuesta, "RUTCOMPANY"), EMISOR);
    let numero = dato(&respuesta, "TRACKID");
    let estado = preguntar_envio(&sii, &numero);
    for (etiqueta, valor) in [
        ("TRACKID", &*numero),
        ("ESTADO", "EPR"),
        ("TIPO_DOCTO", "33"),
        ("INFORMADOS", "1"),
        ("ACEPTADOS", "1"),
        ("RECHAZADOS", "0"),
        ("REPAROS", "0"),
    ] {
        assert_eq!(dato(&estado, etiqueta), valor, "{etiqueta}");
    }
    assert_eq!(dato(&preguntar_envio(&sii, "1"), "ESTADO"), "-11");
    assert_eq!(preguntar_documento(&sii, 7, "1190"), "DOK");
    assert_eq!(preguntar_documento(&sii, 7, "1191"), "DNK");
    assert_eq!(preguntar_documento(&sii, 8, "1190"), "FAU");

    let [recibido] = &sii.recibidos()[..] else {
        panic!("uno")
    };
    assert_eq!((recibido.tipo, recibido.folio, recibido.status), (33, 7, 0));
    assert_eq!((&*recibido.emisor, &*recibido.rut_envia), (EMISOR, PERSONA));
    assert!(recibido.sobre.starts_with(b"<EnvioDTE>") && recibido.sobre.ends_with(b"</EnvioDTE>"));
    assert_eq!((sii.veces(EMISOR, 33, 7), sii.veces(EMISOR, 33, 8)), (1, 0));
    enviar(&sii, 7);
    assert_eq!(sii.veces(EMISOR, 33, 7), 2);
    assert_eq!(
        sii.pedidos()[..3],
        [Paso::Semilla, Paso::Token, Paso::Envio]
    );
}

#[test]
fn cada_veredicto() {
    let sii = abrir();
    let cuentas = |texto: &str| ["ACEPTADOS", "RECHAZADOS", "REPAROS"].map(|e| dato(texto, e));
    for (folio, veredicto, estado, contado, documento) in [
        (1, Veredicto::Aceptado, "EPR", Some(["1", "0", "0"]), "DOK"),
        (
            2,
            Veredicto::ConReparos,
            "EPR",
            Some(["0", "0", "1"]),
            "DOK",
        ),
        (3, Veredicto::Rechazado, "EPR", Some(["0", "1", "0"]), "DOK"),
        (4, Veredicto::MalEsquema, "RSC", None, "FAU"),
        (5, Veredicto::MalaFirma, "RFR", None, "FAU"),
        (6, Veredicto::MalaCaratula, "RCT", None, "FAU"),
        (7, Veredicto::NuncaTermina, "PDR", None, "DOK"),
        (
            8,
            Veredicto::Cuentas([2, 1, 0, 1]),
            "EPR",
            Some(["1", "0", "1"]),
            "DOK",
        ),
        (9, Veredicto::Codigo("SOK"), "SOK", None, "DOK"),
    ] {
        sii.veredicto(veredicto);
        let numero = dato(&enviar(&sii, folio), "TRACKID");
        let respuesta = preguntar_envio(&sii, &numero);
        assert_eq!(dato(&respuesta, "ESTADO"), estado);
        if let Some(contado) = contado {
            assert_eq!(cuentas(&respuesta), contado);
        }
        assert_eq!(
            preguntar_documento(&sii, folio, "1190"),
            documento,
            "{veredicto:?}"
        );
    }
    sii.cambiar_veredicto(Veredicto::Rechazado);
    let primero = sii.recibidos()[0].track_id.expect("número").to_string();
    assert_eq!(cuentas(&preguntar_envio(&sii, &primero)), ["0", "1", "0"]);
}

/// Llegó, y se cuenta, aunque le diga que no.
#[test]
fn cada_status() {
    let sii = abrir();
    sii.responder_status([1, 7, 9]);
    for status in ["1", "7", "9"] {
        let respuesta = enviar(&sii, 1);
        assert_eq!(dato(&respuesta, "STATUS"), status);
        assert!(!respuesta.contains("TRACKID"));
    }
    assert_eq!(sii.veces(EMISOR, 33, 1), 3);
    assert_eq!(preguntar_documento(&sii, 1, "1190"), "FAU");
    assert_eq!(dato(&enviar(&sii, 1), "STATUS"), "0");
}

#[test]
fn semillas_y_tokens_vencen() {
    let sii = abrir();
    assert_eq!(dato(&pedir_token(&sii, "000000000001"), "ESTADO"), "08");
    let guardada = semilla(&sii);
    let bueno = token(&sii);
    assert!(sii.secretos().contains(&guardada) && sii.secretos().contains(&bueno));
    assert_eq!(
        dato(&texto(enviar_crudo(&sii, "inventado", 1)), "STATUS"),
        "5"
    );
    sii.duran(Duration::ZERO, Duration::from_secs(60));
    assert_eq!(dato(&pedir_token(&sii, &guardada), "ESTADO"), "08");
    assert_eq!(dato(&texto(enviar_crudo(&sii, &bueno, 1)), "STATUS"), "0");
    sii.duran(Duration::from_secs(60), Duration::ZERO);
    assert_eq!(dato(&texto(enviar_crudo(&sii, &bueno, 1)), "STATUS"), "5");
    assert_eq!(preguntar_documento(&sii, 1, "1190"), "001");
    assert_eq!(dato(&preguntar_envio(&sii, "1"), "ESTADO"), "001");
}

#[test]
fn aparece_atrasado_o_con_otro_codigo() {
    let sii = abrir();
    enviar(&sii, 1);
    sii.atrasar(2);
    let dice = [(); 3].map(|()| preguntar_documento(&sii, 1, "1190"));
    assert_eq!(dice, ["FAU", "FAU", "DOK"]);
    sii.responder_documento(Some("ANC"));
    assert_eq!(preguntar_documento(&sii, 1, "1190"), "ANC");
    sii.responder_documento(None);
    assert_eq!(preguntar_documento(&sii, 1, "1190"), "DOK");
}

/// Antes del cuerpo o a la mitad no llegó; después, sí, aunque no conteste.
#[test]
fn los_cortes_y_lo_que_alcanzo_a_llegar() {
    let sii = abrir();
    let token = token(&sii);
    for (falla, llega) in [
        (Falla::CortaAntes, 0),
        (Falla::CortaDurante, 0),
        (Falla::CortaDespues, 1),
    ] {
        let antes = sii.veces(EMISOR, 33, 1);
        sii.fallar(Paso::Envio, [Some(falla.clone())]);
        let respuesta = enviar_crudo(&sii, &token, 1);
        let nada = respuesta.is_err() || respuesta.is_ok_and(|bytes| bytes.is_empty());
        assert!(nada, "{falla:?}");
        assert_eq!(sii.veces(EMISOR, 33, 1) - antes, llega, "{falla:?}");
    }
    // Recibe siempre y no contesta nunca.
    sii.fallar_siempre(Paso::Envio, Some(Falla::NoContesta));
    for llegados in 1..=2 {
        let sin_respuesta = enviar_crudo(&sii, &token, 2).expect_err("no contesta");
        assert!([ErrorKind::WouldBlock, ErrorKind::TimedOut].contains(&sin_respuesta));
        assert_eq!(sii.veces(EMISOR, 33, 2), llegados);
    }
    sii.fallar_siempre(Paso::Envio, None);
    assert_eq!(dato(&texto(enviar_crudo(&sii, &token, 2)), "STATUS"), "0");
}

#[test]
fn las_respuestas_malas() {
    let sii = abrir();
    let token = token(&sii);
    let crudo = |falla| {
        sii.fallar(Paso::Envio, [falla]);
        enviar_crudo(&sii, &token, 1).expect("respuesta")
    };
    let partir = |bytes: Vec<u8>| {
        let fin = bytes
            .windows(4)
            .position(|v| v == b"\r\n\r\n")
            .expect("inicio");
        let inicio = String::from_utf8(bytes[..fin].to_vec()).expect("texto");
        (inicio, bytes[fin + 4..].to_vec())
    };
    let largo = |inicio: &str| -> usize {
        let largo = inicio.split("Content-Length: ").nth(1).expect("largo");
        largo.lines().next().expect("largo").parse().expect("largo")
    };
    let (inicio, buena) = partir(crudo(None));
    assert_eq!(largo(&inicio), buena.len());
    let (inicio, cortada) = partir(crudo(Some(Falla::Cortada)));
    assert!(cortada.len() < largo(&inicio) && !cortada.is_empty());
    let (inicio, trunca) = partir(crudo(Some(Falla::Trunca)));
    assert_eq!(trunca.len(), largo(&inicio));
    assert!(!String::from_utf8_lossy(&trunca).contains("</RECEPCIONDTE>"));
    assert_eq!(partir(crudo(Some(Falla::Vacia))).1, b"");
    assert!(crudo(Some(Falla::Enorme)).len() > 5_000_000);
    let (_, otra) = partir(crudo(Some(Falla::OtraCodificacion)));
    assert!(otra.starts_with(&[0xFF, 0xFE, b'<', 0, b'?', 0]));
    let (_, ajena) = partir(crudo(Some(Falla::DeOtro)));
    assert_eq!(
        dato(&String::from_utf8_lossy(&ajena), "RUTCOMPANY"),
        "99999999-9"
    );
    let (inicio, _) = partir(crudo(Some(Falla::MandaA("http://127.0.0.1:1/".into()))));
    assert!(
        inicio.starts_with("HTTP/1.0 302 ") && inicio.contains("\nLocation: http://127.0.0.1:1/")
    );
    let (inicio, cuerpo) = partir(crudo(Some(Falla::Codigo(500))));
    assert!(inicio.starts_with("HTTP/1.0 500 ") && !cuerpo.is_empty());
    let antes = Instant::now();
    crudo(Some(Falla::Tarde(Duration::from_millis(400))));
    assert!(antes.elapsed() >= Duration::from_millis(400));
}

/// Al preguntar, lo ajeno es de otro número de envío o de otro folio.
#[test]
fn respuestas_de_otro_al_preguntar() {
    let sii = abrir();
    let numero = dato(&enviar(&sii, 1), "TRACKID");
    sii.fallar(Paso::EstadoEnvio, [Some(Falla::DeOtro)]);
    assert_ne!(dato(&preguntar_envio(&sii, &numero), "TRACKID"), numero);
    sii.fallar(Paso::EstadoDocumento, [Some(Falla::DeOtro)]);
    assert_eq!(preguntar_documento(&sii, 1, "1190"), "FAU");
}

#[test]
fn se_cierra_aunque_alguien_siga_esperando() {
    // Bajo los que reparte el sistema: así, al soltarlo, no lo recibe otra prueba.
    let desde = 20_000 + u16::try_from(std::process::id() * 10 % 10_000).expect("puerto");
    let mut abiertos = (desde..30_100).filter_map(|puerto| SiiFalso::abrir(puerto).ok());
    let sii = abiertos.next().expect("abrir");
    sii.fallar(Paso::Semilla, [Some(Falla::NoContesta)]);
    assert!(mandar(&sii, "/DTEWS/CrSeed.jws", "", "x").is_err());
    let puerto = sii.puerto();
    drop(sii);
    assert!(TcpStream::connect(("127.0.0.1", puerto)).is_err());
    assert_eq!(
        SiiFalso::abrir(puerto).expect("el mismo puerto").puerto(),
        puerto
    );
}
