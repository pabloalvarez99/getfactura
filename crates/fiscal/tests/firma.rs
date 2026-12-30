mod comun;

use base64::{Engine, engine::general_purpose::STANDARD};
use comun::programas::{correr, openssl, xmllint, xmlsec1};
use comun::{AHORA, HOY, azar, casos, certificado, emisor, entre, firmado, latin1, pedido, texto};
use getfactura_fiscal::{Caf, ErrorFiscal, Pedido, Tipo, firmar, preparar, prueba};
use time::macros::{date, datetime};

const DTE: &str = "dte/DTE_v10.xsd";

#[test]
fn los_dte_calzan_con_el_esquema_de_2026() {
    let mut vistos = 0;
    for (nombre, pedido) in casos() {
        // Una boleta solo se puede revisar en su sobre.
        if !pedido.tipo.es_boleta() {
            let xml = firmado(pedido, 7).xml;
            xmllint(&xml, DTE).unwrap_or_else(|avisos| panic!("{nombre}: {avisos}"));
            vistos += 1;
        }
    }
    assert!(vistos > 20);
    // El esquema sí reclama cuando algo está mal.
    let xml = texto(&firmado(pedido(Tipo::Factura), 7).xml);
    let malo = xml.replace("<TipoDTE>33<", "<TipoDTE>32<");
    assert!(xmllint(&latin1(&malo), DTE).is_err());
}

#[test]
fn xmlsec1_acepta_la_firma_de_cada_documento() {
    for (nombre, pedido) in casos() {
        let xml = firmado(pedido, 7).xml;
        xmlsec1(&xml, "DTE", certificado().der())
            .unwrap_or_else(|avisos| panic!("{nombre}: {avisos}"));
    }
}

#[test]
fn cambiar_un_byte_rompe_la_firma() {
    let xml = firmado(pedido(Tipo::Factura), 7).xml;
    let plano = texto(&xml);
    xmlsec1(&xml, "DTE", certificado().der()).expect("sin tocar");
    for parte in [
        "ID=\"F7T33",
        "<Folio>7",
        "<FchEmis>2026",
        "DOCUMENTO DE",
        "Ñandú",
        "<Acteco>47",
        "PRUEBA SIN",
        "<MontoItem>1",
        "<MntTotal>1",
        "<TSTED>2",
        "<FRMT algoritmo=\"SHA1withRSA\">",
        "<TmstFirma>2",
        "<DigestValue>",
        "<SignatureValue>\n",
    ] {
        let posicion = plano.find(parte).unwrap_or_else(|| panic!("falta {parte}"));
        // `find` cuenta bytes de UTF-8; en ISO-8859-1 cada letra es uno.
        let antes = plano[..posicion].chars().count() + parte.chars().count();
        let en = if parte.ends_with(['>', '\n']) {
            antes
        } else {
            antes - 1
        };
        let mut malo = xml.clone();
        malo[en] = if malo[en] == b'1' { b'2' } else { b'1' };
        assert!(
            xmlsec1(&malo, "DTE", certificado().der()).is_err(),
            "{parte}"
        );
    }
}

/// Revisa con openssl una firma SHA1 con RSA.
fn openssl_acepta(publica: &[u8], datos: &[u8], firma: &str) -> bool {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let ruta = |nombre: &str, datos: &[u8]| {
        let ruta = carpeta.path().join(nombre);
        std::fs::write(&ruta, datos).expect("escribir");
        ruta.display().to_string()
    };
    let firma = STANDARD.decode(firma).expect("base64");
    let (publica, firma) = (ruta("publica", publica), ruta("firma", &firma));
    let opciones = ["dgst", "-sha1", "-verify", &publica, "-signature", &firma];
    correr("openssl", &opciones, datos).0
}

#[test]
fn openssl_acepta_el_timbre_y_el_caf() {
    let publica = comun::autoridad().publica().guardar().expect("autoridad");
    let autoridad = openssl(&["pkey", "-pubin", "-inform", "DER"], &publica);
    for (nombre, pedido) in casos() {
        let (secreto, _) = comun::caf(pedido.tipo);
        let secreto = texto(secreto);
        let llave = entre(&secreto, "<RSASK>", "</RSASK>");
        let folios = openssl(&["pkey", "-pubout"], llave.as_bytes());
        let xml = texto(&firmado(pedido, 7).xml);

        let dd = format!("<DD>{}</DD>", entre(&xml, "<DD>", "</DD>"));
        let frmt = entre(&xml, "<FRMT algoritmo=\"SHA1withRSA\">", "</FRMT>");
        assert!(openssl_acepta(&folios, &latin1(&dd), frmt), "{nombre}");
        let otro = dd.replacen("<F>7<", "<F>8<", 1);
        assert!(!openssl_acepta(&folios, &latin1(&otro), frmt), "{nombre}");

        let da = format!("<DA>{}</DA>", entre(&dd, "<DA>", "</DA>"));
        let frma = entre(&dd, "<FRMA algoritmo=\"SHA1withRSA\">", "</FRMA>");
        assert!(openssl_acepta(&autoridad, &latin1(&da), frma), "{nombre}");
    }
}

#[test]
fn la_marca_va_siempre_y_nada_se_pierde() {
    let sin_escapar = |texto: &str| {
        texto
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
    };
    for (nombre, pedido) in casos() {
        let boleta = pedido.tipo.es_boleta();
        let descripcion = pedido.items[0].descripcion.trim().to_string();
        let razon = pedido.emisor.ficha.nombre.clone();
        let xml = texto(&firmado(pedido, 7).xml);

        let etiqueta = if boleta { "RznSocEmisor" } else { "RznSoc" };
        let emisor = entre(&xml, &format!("<{etiqueta}>"), "</");
        let esperado: String = format!("DOCUMENTO DE PRUEBA - {razon}")
            .chars()
            .take(100)
            .collect();
        assert_eq!(sin_escapar(emisor), esperado, "{nombre}");

        let detalle = entre(&xml, "<Detalle>", "</Detalle>");
        let item = sin_escapar(entre(detalle, "<NmbItem>", "</NmbItem>"));
        let sigue = if detalle.contains("<DscItem>") {
            sin_escapar(entre(detalle, "<DscItem>", "</DscItem>"))
        } else {
            String::new()
        };
        let entero = format!("PRUEBA SIN VALIDEZ - {descripcion}");
        assert_eq!(format!("{item}{sigue}"), entero, "{nombre}");
        let timbrado: String = entero.chars().take(40).collect();
        assert_eq!(
            sin_escapar(entre(&xml, "<IT1>", "</IT1>")),
            timbrado,
            "{nombre}"
        );
        assert_eq!(xml.matches("PRUEBA SIN VALIDEZ - ").count(), 2, "{nombre}");
    }
}

#[test]
fn el_xml_va_en_iso_8859_1_y_en_lineas() {
    let xml = firmado(pedido(Tipo::Factura), 7).xml;
    assert!(xml.starts_with(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<DTE "));
    assert!(
        xml.windows(5).any(|v| v == b"\xD1and\xFA"),
        "Ñandú en ISO-8859-1"
    );
    assert!(std::str::from_utf8(&xml).is_err());
    assert!(!xml.contains(&b'\r'));
    let texto = texto(&xml);
    let certificado = entre(&texto, "<X509Certificate>", "</X509Certificate>");
    assert!(certificado.lines().all(|linea| linea.len() <= 76));
    assert!(texto.contains("<Acteco>475201</Acteco>\n<Acteco>011101</Acteco>\n"));
}

#[test]
fn lo_que_depende_del_folio_se_revisa_al_firmar() {
    let falla = |pedido: Pedido, folio, caf: &Caf, ahora| {
        let preparado = preparar(pedido).expect("pedido bueno");
        firmar(&preparado, folio, caf, certificado(), ahora, &mut azar()).expect_err("debía fallar")
    };
    let factura = || pedido(Tipo::Factura);
    let caf = &comun::caf(Tipo::Factura).1;
    for folio in [0, 1001] {
        let error = falla(factura(), folio, caf, AHORA);
        assert_eq!(error, ErrorFiscal::Caf("no trae ese folio"));
    }
    let error = falla(factura(), 1, &comun::caf(Tipo::Boleta).1, AHORA);
    assert_eq!(error, ErrorFiscal::Caf("es de otro tipo de documento"));

    let mut otra = emisor().ficha;
    otra.identificador = "77654321-7".to_string();
    let autoridad = comun::autoridad();
    let ajeno = prueba::caf(autoridad, &otra, Tipo::Factura, 1, 9, HOY, &mut azar()).expect("caf");
    let ajeno = Caf::leer(ajeno.secreto(), &autoridad.publica()).expect("caf");
    let error = falla(factura(), 1, &ajeno, AHORA);
    assert_eq!(error, ErrorFiscal::Caf("es de otra empresa"));

    let mut antes = factura();
    antes.fecha = date!(2026 - 11 - 30);
    let error = falla(antes, 1, caf, AHORA).to_string();
    assert!(error.contains("anterior a la de sus folios"), "{error}");
    let ayer = datetime!(2026-12-23 23:59:59);
    let error = falla(factura(), 1, caf, ayer).to_string();
    assert!(error.contains("posterior a hoy"), "{error}");
    let error = falla(factura(), 1, caf, datetime!(2051-01-01 0:00)).to_string();
    assert!(error.contains("está mal"), "{error}");
}
