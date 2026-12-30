//! Cada código de las listas del contrato, y todo lo que no cuenta como respuesta.
use getfactura_envio::respuestas::{
    self, Envio, EstadoDocumento, EstadoEnvio, NoCuenta, Semilla, Token,
};

const SEMILLA: &str = "000002360958";
const TOKEN: &str = "FaLs0Tok3nX9Kd";
const ENVIA: &str = "12345678-5";
const EMPRESA: &str = "76123456-K";

fn escapar(texto: &str) -> String {
    let texto = texto.replace('&', "&amp;").replace('<', "&lt;");
    texto.replace('>', "&gt;").replace('"', "&quot;")
}

fn soap(operacion: &str, adentro: &str) -> String {
    let adentro = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<SII:RESPUESTA \
         xmlns:SII=\"http://www.sii.cl/XMLSchema\">{adentro}</SII:RESPUESTA>"
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><s:Envelope xmlns:s='x'><s:Body>\
         <ns1:{operacion}Response xmlns:ns1=\"y\"><{operacion}Return xsi:type=\"xsd:string\">{}\
         </{operacion}Return></ns1:{operacion}Response></s:Body></s:Envelope>",
        escapar(&adentro)
    )
}

fn semilla() -> Semilla {
    let texto = soap(
        "getSeed",
        &format!(
            "<SII:RESP_HDR><ESTADO>00\n</ESTADO></SII:RESP_HDR>\
             <SII:RESP_BODY><SEMILLA>{SEMILLA}</SEMILLA></SII:RESP_BODY>"
        ),
    );
    respuestas::semilla(texto.as_bytes()).expect("semilla")
}

fn respuesta_token(estado: &str, token: &str) -> String {
    let cuerpo = format!(
        "<SII:RESP_HDR><ESTADO>{estado}</ESTADO><GLOSA>Con {SEMILLA}</GLOSA></SII:RESP_HDR>\
         <SII:RESP_BODY><TOKEN>{token}</TOKEN></SII:RESP_BODY>"
    );
    soap("getToken", &cuerpo)
}

fn token() -> Token {
    respuestas::token(respuesta_token("00", TOKEN).as_bytes(), semilla()).expect("token")
}

fn recepcion(envia: &str, empresa: &str, resto: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<RECEPCIONDTE>\n<RUTSENDER>{envia}</RUTSENDER>\n\
         <RUTCOMPANY>{empresa}</RUTCOMPANY>\n<FILE>a.xml</FILE>\n\
         <TIMESTAMP>2026-12-25 18:51:44</TIMESTAMP>\n{resto}\n</RECEPCIONDTE>\n"
    )
}

fn leer_envio(texto: &str) -> Result<Envio, NoCuenta> {
    respuestas::envio(texto.as_bytes(), ENVIA, EMPRESA, &token()).map(|(que, _)| que)
}

fn estado(codigo: &str, numero: &str, cuerpo: &str) -> String {
    let texto = format!(
        "<SII:RESP_HDR><TRACKID>{numero}</TRACKID><ESTADO>{codigo}</ESTADO><GLOSA>Algo</GLOSA>\
         </SII:RESP_HDR>{cuerpo}"
    );
    soap("getEstUp", &texto)
}

fn cuentas(tipo: u32, [informados, aceptados, rechazados, reparos]: [u32; 4]) -> String {
    format!(
        "<SII:RESP_BODY><TIPO_DOCTO>{tipo}</TIPO_DOCTO><INFORMADOS>{informados}</INFORMADOS>\
         <ACEPTADOS>{aceptados}</ACEPTADOS><RECHAZADOS>{rechazados}</RECHAZADOS>\
         <REPAROS>{reparos}</REPAROS></SII:RESP_BODY>"
    )
}

fn leer_estado(texto: &str) -> Result<EstadoEnvio, NoCuenta> {
    respuestas::estado_envio(texto.as_bytes(), 1234, 33, &token()).map(|(que, _)| que)
}

fn documento(codigo: &str, error: &str) -> String {
    let texto = format!(
        "<SII:RESP_HDR><ESTADO>{codigo}</ESTADO><GLOSA_ESTADO>DTE Recibido</GLOSA_ESTADO>\
         <ERR_CODE>{error}</ERR_CODE><GLOSA_ERR>Algo</GLOSA_ERR></SII:RESP_HDR>"
    );
    soap("getEstDte", &texto)
}

fn leer_documento(texto: &str) -> Result<EstadoDocumento, NoCuenta> {
    respuestas::estado_documento(texto.as_bytes(), &token()).map(|(que, _)| que)
}

#[test]
fn la_semilla_y_el_token() {
    assert_eq!(semilla().secreto(), SEMILLA);
    assert_eq!(token().secreto(), TOKEN);
    let mala = |numero: &str| {
        let cuerpo = format!(
            "<A:RESP_HDR><ESTADO>00</ESTADO></A:RESP_HDR>\
             <A:RESP_BODY><SEMILLA>{numero}</SEMILLA></A:RESP_BODY>"
        );
        respuestas::semilla(soap("getSeed", &cuerpo).as_bytes()).expect_err(numero)
    };
    for numero in [
        "",
        "12",
        "12345678a",
        "-12345678",
        "<b>12345678</b>",
        &"1".repeat(31),
    ] {
        assert_eq!(mala(numero), NoCuenta::NoSeEntiende);
    }
    for malo in [
        "",
        "corto",
        "con espacio",
        "a;b=c123",
        "abc\r\nCookie: x",
        &"a".repeat(41),
    ] {
        let texto = respuesta_token("00", malo);
        let error = respuestas::token(texto.as_bytes(), semilla()).expect_err(malo);
        assert_eq!(error, NoCuenta::NoSeEntiende);
    }
    // Aunque traiga un token, si dice que falló, falló.
    let error = respuestas::token(respuesta_token("08", TOKEN).as_bytes(), semilla());
    assert!(matches!(error, Err(NoCuenta::Error(_))));
}

#[test]
fn cada_status_del_envio() {
    let con = |resto: &str| leer_envio(&recepcion(ENVIA, EMPRESA, resto));
    let recibido = "<STATUS>0</STATUS><TRACKID>1234</TRACKID>";
    assert_eq!(con(recibido), Ok(Envio::Recibido { track_id: 1234 }));
    for status in [1, 2, 6, 7, 8] {
        let texto = format!("<STATUS>{status}</STATUS>");
        assert_eq!(con(&texto), Ok(Envio::NoRecibido { status }));
        // Un «no» que trae número no es un «no» claro.
        let texto = format!("<STATUS>{status}</STATUS><TRACKID>12</TRACKID>");
        assert_eq!(con(&texto), Ok(Envio::SinSaber { status }));
    }
    for status in [0, 3, 4, 5, 9, 10, 99] {
        let texto = format!("<STATUS>{status}</STATUS>");
        assert_eq!(con(&texto), Ok(Envio::SinSaber { status }));
    }
    for numero in ["", "0", "abc", "-1", "1 2", "12345678901234567890"] {
        let texto = format!("<STATUS>0</STATUS><TRACKID>{numero}</TRACKID>");
        assert_eq!(con(&texto), Ok(Envio::SinSaber { status: 0 }), "{numero}");
    }
    for malo in [
        "",
        "<STATUS></STATUS>",
        "<STATUS>-1</STATUS>",
        "<STATUS>uno</STATUS>",
        "<STATUS>7</STATUS><STATUS>0</STATUS><TRACKID>1</TRACKID>",
    ] {
        assert_eq!(con(malo), Err(NoCuenta::NoSeEntiende), "{malo}");
    }
}

#[test]
fn el_envio_tiene_que_ser_nuestro() {
    let recibido = "<STATUS>0</STATUS><TRACKID>1234</TRACKID>";
    for (envia, empresa) in [
        ("11111111-1", EMPRESA),
        (ENVIA, "77654321-7"),
        (EMPRESA, ENVIA),
        ("", ""),
    ] {
        let leido = leer_envio(&recepcion(envia, empresa, recibido));
        assert_eq!(leido, Err(NoCuenta::DeOtro), "{envia} {empresa}");
    }
    // Un ejemplo del manual trae ceros adelante.
    let leido = leer_envio(&recepcion("012345678-5", "76123456-k", recibido));
    assert_eq!(leido, Ok(Envio::Recibido { track_id: 1234 }));
    let sin_rut = format!("<RECEPCIONDTE>{recibido}</RECEPCIONDTE>");
    assert_eq!(leer_envio(&sin_rut), Err(NoCuenta::NoSeEntiende));
}

#[test]
fn cada_estado_del_envio() {
    let simple = |codigo| leer_estado(&estado(codigo, "1234", ""));
    for codigo in ["SOK", "CRT", "FOK", "PDR"] {
        assert_eq!(simple(codigo), Ok(EstadoEnvio::EnProceso), "{codigo}");
    }
    for codigo in ["RSC", "RFR", "RCT"] {
        assert_eq!(simple(codigo), Ok(EstadoEnvio::SobreRechazado), "{codigo}");
    }
    for codigo in ["001", "002", "003"] {
        assert!(
            matches!(simple(codigo), Err(NoCuenta::TokenMalo(_))),
            "{codigo}"
        );
    }
    // `PRD` y `SDK` son erratas de los ejemplos: mandan las listas.
    for codigo in ["", "-11", "PRD", "SDK", "epr", "DOK", "EPRX"] {
        assert!(
            matches!(simple(codigo), Err(NoCuenta::Error(_))),
            "{codigo}"
        );
    }
    let contado = |contadas| leer_estado(&estado("EPR", "1234", &cuentas(33, contadas)));
    assert_eq!(contado([1, 1, 0, 0]), Ok(EstadoEnvio::Aceptado));
    assert_eq!(contado([1, 0, 1, 0]), Ok(EstadoEnvio::Rechazado));
    assert_eq!(contado([1, 0, 0, 1]), Ok(EstadoEnvio::ConReparos));
    for raras in [
        [1, 0, 0, 0],
        [1, 1, 1, 0],
        [1, 1, 0, 1],
        [2, 1, 0, 0],
        [0, 1, 0, 0],
        [1, 2, 0, 0],
        [2, 2, 0, 0],
    ] {
        assert_eq!(contado(raras), Ok(EstadoEnvio::CuentasRaras), "{raras:?}");
    }
}

#[test]
fn el_estado_tiene_que_ser_de_este_envio() {
    let bueno = cuentas(33, [1, 1, 0, 0]);
    for codigo in ["EPR", "PDR", "RSC"] {
        let otro = estado(codigo, "1235", &bueno);
        assert_eq!(leer_estado(&otro), Err(NoCuenta::DeOtro), "{codigo}");
        let ninguno = estado(codigo, "", &bueno).replace("&lt;TRACKID&gt;&lt;/TRACKID&gt;", "");
        assert_eq!(
            leer_estado(&ninguno),
            Err(NoCuenta::NoSeEntiende),
            "{codigo}"
        );
    }
    let otro_tipo = estado("EPR", "1234", &cuentas(61, [1, 1, 0, 0]));
    assert_eq!(leer_estado(&otro_tipo), Err(NoCuenta::DeOtro));
    assert_eq!(
        leer_estado(&estado("EPR", "1234", "")),
        Err(NoCuenta::NoSeEntiende)
    );
    for falta in [
        "TIPO_DOCTO",
        "INFORMADOS",
        "ACEPTADOS",
        "RECHAZADOS",
        "REPAROS",
    ] {
        let texto = estado("EPR", "1234", &bueno.replace(falta, "OTRA"));
        assert_eq!(leer_estado(&texto), Err(NoCuenta::NoSeEntiende), "{falta}");
    }
}

#[test]
fn cada_estado_del_documento() {
    use EstadoDocumento::{Anulado, Detenido, Llego, NoCalza, NoLlego};
    for (codigo, error, que) in [
        ("DOK", "0", Llego),
        ("TMD", "10", Llego),
        ("TMC", "11", Llego),
        ("MMD", "12", Llego),
        ("MMC", "13", Llego),
        ("AND", "14", Llego),
        ("ANC", "15", Llego),
        ("DNK", "1", NoCalza),
        ("FAU", "3", NoLlego),
        ("FNA", "4", Detenido),
        ("FAN", "5", Anulado),
        ("EMP", "6", Detenido),
    ] {
        assert_eq!(
            leer_documento(&documento(codigo, error)),
            Ok(que),
            "{codigo}"
        );
        // El código y su número se contradicen, o falta uno.
        for otro in ["2", "", "x"] {
            let leido = leer_documento(&documento(codigo, otro));
            assert_eq!(leido, Err(NoCuenta::NoSeEntiende), "{codigo} {otro}");
        }
    }
    for codigo in ["001", "002", "003"] {
        let leido = leer_documento(&documento(codigo, "0"));
        assert!(matches!(leido, Err(NoCuenta::TokenMalo(_))), "{codigo}");
    }
    for codigo in ["", "-3", "-14", "dok", "EPR", "???"] {
        let leido = leer_documento(&documento(codigo, "0"));
        assert!(matches!(leido, Err(NoCuenta::Error(_))), "{codigo}");
    }
}

/// Ninguna respuesta a medias se toma por buena, se corte donde se corte.
#[test]
fn lo_roto_no_se_entiende() {
    let envio = recepcion(ENVIA, EMPRESA, "<STATUS>0</STATUS><TRACKID>1234</TRACKID>");
    let estado = estado("EPR", "1234", &cuentas(33, [1, 1, 0, 0]));
    let documento = documento("DOK", "0");
    assert!(leer_envio(&envio).is_ok() && leer_estado(&estado).is_ok());
    for corte in 0..envio.trim_end().len() {
        assert_eq!(
            leer_envio(&envio[..corte]),
            Err(NoCuenta::NoSeEntiende),
            "{corte}"
        );
    }
    for corte in 0..estado.len() {
        assert_eq!(
            leer_estado(&estado[..corte]),
            Err(NoCuenta::NoSeEntiende),
            "{corte}"
        );
    }
    for corte in 0..documento.len() {
        assert_eq!(
            leer_documento(&documento[..corte]),
            Err(NoCuenta::NoSeEntiende),
            "{corte}"
        );
    }
    let hondo = format!("{}{}", "<a>".repeat(100_000), "</a>".repeat(100_000));
    for malo in [
        "<html><body>Recibido 1234<br></body></html>",
        "0",
        &hondo,
        &format!("{envio}<!-- fin -->"),
        &format!("{envio}{envio}"),
        &envio.replace("<STATUS>", "<!-- --><STATUS>"),
        &envio.replace("<STATUS>0", "<STATUS><![CDATA[0]]>"),
        &envio.replace(
            "<RECEPCIONDTE>",
            "<!DOCTYPE a [<!ENTITY b \"0\">]><RECEPCIONDTE>",
        ),
        &envio.replace("<STATUS>0", "<STATUS>&b;"),
        &envio.replace("<STATUS>0", "<STATUS>&#0;0"),
        &envio.replace("</STATUS>", "</STATUSS>"),
        &envio.replace("RECEPCIONDTE", "OTRACOSA"),
        &envio.replace("1.0\"?>", "1.0\" encoding=\"UTF-16\"?>"),
    ] {
        let corto: String = malo.chars().take(80).collect();
        assert_eq!(leer_envio(malo), Err(NoCuenta::NoSeEntiende), "{corto}");
    }
    // La respuesta de otra pregunta.
    assert_eq!(leer_estado(&documento), Err(NoCuenta::NoSeEntiende));
    assert_eq!(leer_documento(&estado), Err(NoCuenta::NoSeEntiende));
}

#[test]
fn las_codificaciones() {
    let texto = recepcion(
        ENVIA,
        EMPRESA,
        "<STATUS>7</STATUS><DETAIL><ERROR>Señal</ERROR></DETAIL>",
    );
    let latin1 = texto.replace("1.0\"?>", "1.0\" encoding=\"ISO-8859-1\"?>");
    let latin1: Vec<u8> = latin1
        .chars()
        .map(|c| u8::try_from(u32::from(c)).expect("letra"))
        .collect();
    for bytes in [
        texto.clone().into_bytes(),
        [b"\xEF\xBB\xBF", texto.as_bytes()].concat(),
        latin1.clone(),
    ] {
        let (que, dicho) = respuestas::envio(&bytes, ENVIA, EMPRESA, &token()).expect("leer");
        assert_eq!(que, Envio::NoRecibido { status: 7 });
        assert!(
            dicho.texto().ends_with("STATUS: 7\nERROR: Señal"),
            "{}",
            dicho.texto()
        );
    }
    let utf16: Vec<u8> = texto.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let sin_decirlo = String::from_utf8_lossy(&latin1).replace(" encoding=\"ISO-8859-1\"", "");
    assert!(sin_decirlo.contains('\u{FFFD}'));
    let sin_decirlo: Vec<u8> = texto
        .chars()
        .map(|c| u8::try_from(u32::from(c)).expect("letra"))
        .collect();
    for bytes in [utf16, sin_decirlo, vec![0xFF; 100]] {
        let leido = respuestas::envio(&bytes, ENVIA, EMPRESA, &token());
        assert_eq!(leido.expect_err("codificación"), NoCuenta::NoSeEntiende);
    }
}

/// Aunque el servidor los repita, aunque vayan partidos por el tope de largo.
#[test]
fn los_secretos_no_salen() {
    let revisar = |texto: String| {
        assert!(
            !texto.contains(&TOKEN[..6]) && !texto.contains(&SEMILLA[4..]),
            "{texto}"
        );
    };
    revisar(format!("{:?} {:?}", semilla(), token()));
    let con_todo = format!("{}{TOKEN} {SEMILLA}", "x".repeat(290));
    let glosa =
        format!("<GLOSA>{con_todo}</GLOSA><TOKEN>{TOKEN}</TOKEN><SEMILLA>{SEMILLA}</SEMILLA>");
    let error = respuestas::token(respuesta_token("08", TOKEN).as_bytes(), semilla());
    revisar(format!("{error:?}"));
    for codigo in ["PDR", "001", "-3"] {
        let texto = estado(
            codigo,
            "1234",
            &format!("<A:RESP_BODY>{glosa}</A:RESP_BODY>"),
        );
        revisar(format!(
            "{:?}",
            respuestas::estado_envio(texto.as_bytes(), 1234, 33, &token())
        ));
    }
    let detalle = format!("<STATUS>7</STATUS><DETAIL><ERROR>{con_todo}</ERROR></DETAIL>");
    let texto = recepcion(ENVIA, EMPRESA, &detalle);
    let (_, dicho) = respuestas::envio(texto.as_bytes(), ENVIA, EMPRESA, &token()).expect("leer");
    revisar(dicho.texto().to_string());
    assert!(dicho.texto().contains("[tapado]"));
}

#[test]
fn los_secretos_disfrazados_tampoco() {
    let partido = |secreto: &str, corte: &str| format!("{}{corte}{}", &secreto[..5], &secreto[5..]);
    let mut formas = vec![TOKEN.to_lowercase(), TOKEN.to_uppercase()];
    for corte in ["\n", "\r\n   ", " ", "\t", "\u{a0}", "-", "&#10;"] {
        formas.push(partido(TOKEN, corte));
        formas.push(partido(&TOKEN.to_lowercase(), corte));
        formas.push(partido(SEMILLA, corte));
    }
    for forma in formas {
        let detalle = format!(
            "<STATUS>7</STATUS><DETAIL><ERROR>Antes: {forma}, después {forma}.</ERROR></DETAIL>"
        );
        let texto = recepcion(ENVIA, EMPRESA, &detalle);
        let (_, dicho) =
            respuestas::envio(texto.as_bytes(), ENVIA, EMPRESA, &token()).expect("leer");
        let esperado = "ERROR: Antes: [tapado], después [tapado].";
        assert!(
            dicho.texto().ends_with(esperado),
            "{forma}: {}",
            dicho.texto()
        );
    }
    let texto = respuesta_token("08", TOKEN).replace(SEMILLA, &partido(SEMILLA, " "));
    let error = respuestas::token(texto.as_bytes(), semilla()).expect_err("08");
    assert!(
        format!("{error:?}").contains("GLOSA: Con [tapado]"),
        "{error:?}"
    );
}

/// El almacén no acepta un `TOKEN=` sin tapar. El de otro no se conoce: se tapa lo que lo sigue.
#[test]
fn el_token_de_otro_tampoco() {
    for (glosa, esperado) in [
        ("Con TOKEN=0tr0X y más", "Con TOKEN=[tapado] y más"),
        ("toKen=0tr0X;b=1", "toKen=[tapado];b=1"),
        ("Cookie:TOKEN \n = \u{a0} 0tr0X.", "Cookie:TOKEN=[tapado]"),
        ("miTOKEN=&quot;0tr0X&quot; ñ", "miTOKEN=[tapado] ñ"),
        ("TOKEN=0tr0X TOKEN=[0tr0X", "TOKEN=[tapado] TOKEN=[tapado]"),
        ("TOKEN=[tapado]0tr0X", "TOKEN=[tapado]"),
        ("Falta TOKEN=", "Falta TOKEN=[tapado]"),
        ("Falta el TOKEN en la cookie", "Falta el TOKEN en la cookie"),
        ("TOKEN=\"FaLs0 Tok3nX9Kd\" y más", "TOKEN=[tapado] y más"),
    ] {
        let detalle = format!(
            "<STATUS>0</STATUS><TRACKID>1234</TRACKID><DETAIL><ERROR>{glosa}</ERROR></DETAIL>"
        );
        let texto = recepcion(ENVIA, EMPRESA, &detalle);
        let (que, dicho) =
            respuestas::envio(texto.as_bytes(), ENVIA, EMPRESA, &token()).expect("leer");
        assert_eq!(que, Envio::Recibido { track_id: 1234 });
        assert!(
            dicho.texto().contains("TRACKID: 1234\n")
                && dicho.texto().ends_with(&format!("ERROR: {esperado}")),
            "{glosa}: {}",
            dicho.texto()
        );
    }
    // El corte de largo no deja uno a medio tapar.
    for antes in 280..300 {
        let detalle = format!(
            "<STATUS>7</STATUS><DETAIL><ERROR>{} TOKEN=0tr0X</ERROR></DETAIL>",
            "x".repeat(antes)
        );
        let texto = recepcion(ENVIA, EMPRESA, &detalle);
        let (_, dicho) =
            respuestas::envio(texto.as_bytes(), ENVIA, EMPRESA, &token()).expect("leer");
        let sigue = dicho.texto().split("TOKEN=").nth(1).unwrap_or("[tapado]");
        assert_eq!(sigue, "[tapado]", "{antes}");
    }
    // Tampoco antes de tener uno.
    let texto = soap(
        "getSeed",
        "<SII:RESP_HDR><ESTADO>-1</ESTADO><GLOSA>TOKEN=0tr0X</GLOSA></SII:RESP_HDR>",
    );
    let error = respuestas::semilla(texto.as_bytes()).expect_err("-1");
    assert!(
        format!("{error:?}").contains("GLOSA: TOKEN=[tapado]"),
        "{error:?}"
    );
}

/// Un «no» que habla de un número de envío, donde sea, no es un «no» claro.
#[test]
fn un_no_con_numero_en_cualquier_parte() {
    for resto in [
        "<DETAIL><TRACKID>1234</TRACKID></DETAIL>",
        "<DETAIL><ERROR><TRACKID>1234</TRACKID></ERROR></DETAIL>",
        "<OTRO><TrackId>1234</TrackId></OTRO>",
        "<DETAIL><ERROR>trackid 1234</ERROR></DETAIL>",
        "<DETAIL TRACKID=\"1234\"/>",
    ] {
        for status in [1, 2, 6, 7, 8] {
            let texto = format!("<STATUS>{status}</STATUS>{resto}");
            let leido = leer_envio(&recepcion(ENVIA, EMPRESA, &texto));
            assert_eq!(leido, Ok(Envio::SinSaber { status }), "{resto}");
        }
    }
}

#[test]
fn casi_xml_no_se_entiende() {
    let bueno = recepcion(ENVIA, EMPRESA, "<STATUS>0</STATUS><TRACKID>1234</TRACKID>");
    assert!(leer_envio(&bueno.replace("<STATUS>0", "<STATUS>&#48;")).is_ok());
    assert!(leer_envio(&bueno.replace("<STATUS>0", "<STATUS>&#x30;")).is_ok());
    for (viejo, nuevo) in [
        ("<STATUS>0", "<STATUS>&#+48;"),
        ("<STATUS>0", "<STATUS>&#x+30;"),
        ("<STATUS>0", "<STATUS>&#;0"),
        ("<STATUS>", "suelto<STATUS>"),
        ("</STATUS>", "</STATUS>1"),
        ("</RECEPCIONDTE>", "fin</RECEPCIONDTE>"),
        ("<STATUS>0", "<STATUS>0<b/>"),
        ("<STATUS>", "&#160;<STATUS>"),
    ] {
        let leido = leer_envio(&bueno.replace(viejo, nuevo));
        assert_eq!(leido, Err(NoCuenta::NoSeEntiende), "{nuevo}");
    }
}
