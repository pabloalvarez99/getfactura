mod comun;

use base64::{Engine, engine::general_purpose::STANDARD};
use comun::programas::{certificado_ajeno, xmllint, xmlsec1};
use comun::{AHORA, azar, casos, certificado, entre, firma_sha1, firmado, latin1, pedido, texto};
use getfactura_fiscal::{ErrorFiscal, Tipo, sobre};
use rsa::pkcs8::DecodePrivateKey;
use rsa::traits::PublicKeyParts;
use sha1::{Digest, Sha1};
use time::macros::date;

const DTE: &str = "dte/EnvioDTE_v10.xsd";
const BOLETA: &str = "boleta/EnvioBOLETA_v11.xsd";

fn armar(documentos: &[Vec<u8>]) -> Result<Vec<u8>, ErrorFiscal> {
    let documentos: Vec<&[u8]> = documentos.iter().map(Vec::as_slice).collect();
    let creada = date!(2026 - 12 - 01);
    sobre(&documentos, certificado(), creada, AHORA, &mut azar())
}

#[test]
fn cada_documento_en_su_sobre_calza_con_el_esquema() {
    for (nombre, pedido) in casos() {
        let esquema = if pedido.tipo.es_boleta() { BOLETA } else { DTE };
        let sobre = armar(&[firmado(pedido, 7).xml]).expect("sobre");
        xmllint(&sobre, esquema).unwrap_or_else(|avisos| panic!("{nombre}: {avisos}"));
        // La firma del documento también vale adentro.
        for padre in ["DTE", "EnvioDTE", "EnvioBOLETA"] {
            if texto(&sobre).contains(&format!("</{padre}>")) {
                xmlsec1(&sobre, padre, certificado().der())
                    .unwrap_or_else(|avisos| panic!("{nombre}, {padre}: {avisos}"));
            }
        }
    }
}

#[test]
fn varios_documentos_en_un_sobre() {
    let hacer = |tipos: &[Tipo]| -> Vec<Vec<u8>> {
        (1..)
            .zip(tipos)
            .map(|(folio, tipo)| firmado(pedido(*tipo), folio).xml)
            .collect()
    };
    use Tipo::{Boleta, BoletaExenta, Factura, FacturaExenta, NotaCredito, NotaDebito};
    let sobre = armar(&hacer(&[
        Factura,
        NotaCredito,
        Factura,
        FacturaExenta,
        NotaDebito,
    ]))
    .expect("sobre");
    xmllint(&sobre, DTE).expect("esquema");
    xmlsec1(&sobre, "EnvioDTE", certificado().der()).expect("firma");
    let plano = texto(&sobre);
    let caratula = entre(&plano, "<Caratula version=\"1.0\">", "</Caratula>");
    for parte in [
        "<RutEmisor>76123456-0<",
        "<RutEnvia>12345678-5<",
        "<RutReceptor>60803000-K<",
        "<FchResol>2026-12-01<",
        "<NroResol>0<",
        "<TmstFirmaEnv>2026-12-24T21:05:09<",
        "<TpoDTE>33</TpoDTE>\n<NroDTE>2<",
        "<TpoDTE>61</TpoDTE>\n<NroDTE>1<",
    ] {
        assert!(caratula.contains(parte), "{parte}");
    }
    assert!(
        plano
            .lines()
            .nth(1)
            .expect("raíz")
            .contains("SiiDte EnvioDTE_v10.xsd\"")
    );

    let boletas = armar(&hacer(&[Boleta, BoletaExenta, Boleta])).expect("sobre");
    xmllint(&boletas, BOLETA).expect("esquema");
    xmlsec1(&boletas, "EnvioBOLETA", certificado().der()).expect("firma");

    let falla = |documentos: &[Vec<u8>]| armar(documentos).expect_err("debía fallar").to_string();
    assert!(falla(&[]).contains("vacío"));
    assert!(falla(&hacer(&[Factura, Boleta])).contains("su propio sobre"));
    let uno = firmado(pedido(Factura), 7).xml;
    assert!(falla(&[uno.clone(), uno]).contains("dos veces"));
    let boleta = firmado(pedido(Boleta), 7).xml;
    assert!(falla(&vec![boleta; 501]).contains("demasiados"));
}

#[test]
fn cambiar_un_byte_rompe_el_sobre() {
    let sobre = armar(&[firmado(pedido(Tipo::Factura), 7).xml]).expect("sobre");
    xmlsec1(&sobre, "EnvioDTE", certificado().der()).expect("sin tocar");
    let plano = texto(&sobre);
    for (de, a) in [
        ("<RutEnvia>1", "<RutEnvia>2"),
        ("<NroResol>0", "<NroResol>1"),
        ("<Folio>7", "<Folio>8"),
        ("<MntTotal>1", "<MntTotal>2"),
        ("ID=\"SetDoc", "ID=\"SetDox"),
    ] {
        assert!(plano.contains(de), "{de}");
        let malo = latin1(&plano.replacen(de, a, 1));
        assert!(
            xmlsec1(&malo, "EnvioDTE", certificado().der()).is_err(),
            "{de}"
        );
    }
}

#[test]
fn no_entra_lo_que_no_hizo_este_programa() {
    let bueno = texto(&firmado(pedido(Tipo::Factura), 7).xml);
    let falla = |xml: &str| armar(&[latin1(xml)]).expect_err("debía fallar").to_string();
    for (de, a, motivo) in [
        ("DOCUMENTO DE PRUEBA - ", "", "no lleva la marca"),
        (
            "<NmbItem>PRUEBA SIN VALIDEZ - ",
            "<NmbItem>",
            "no lleva la marca",
        ),
        ("<Folio>7", "<Folio>8", "cambió después de firmarlo"),
    ] {
        assert!(bueno.contains(de), "{de}");
        assert!(falla(&bueno.replacen(de, a, 1)).contains(motivo), "{de}");
    }
    assert!(falla("").contains("no se entiende"));
    assert!(falla("<DTE></DTE>").contains("no se entiende"));
    assert!(falla(&bueno[..bueno.len() / 3]).contains("no se entiende"));
}

const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";
const XSI: &str = "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

/// Rehace la huella después de un cambio, como lo haría quien quiere que no se note.
fn con_la_huella_rehecha(xml: &str) -> String {
    let documento = format!(
        "<Documento {}</Documento>",
        entre(xml, "<Documento ", "</Documento>")
    );
    let espacios = format!("<Documento xmlns=\"http://www.sii.cl/SiiDte\" {XSI} ");
    let canonico = documento
        .replacen("<Documento ", &espacios, 1)
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    let vieja = entre(xml, "<DigestValue>", "</DigestValue>");
    // La huella es del texto en UTF-8.
    xml.replacen(vieja, &STANDARD.encode(Sha1::digest(canonico)), 1)
}

/// Firma de nuevo lo que ya está, con otro certificado y su llave.
fn con_otra_firma(xml: &str, certificado: &[u8], llave: &[u8]) -> String {
    let datos = entre(xml, "<SignedInfo>", "</SignedInfo>");
    let datos = format!("<SignedInfo xmlns=\"{DSIG}\" {XSI}>{datos}</SignedInfo>");
    let publica = rsa::PrivateKey::from_pkcs8_der(llave)
        .expect("llave")
        .to_public_key();
    let mut xml = xml.to_string();
    for (etiqueta, valor) in [
        ("SignatureValue", firma_sha1(llave, datos.as_bytes())),
        ("Modulus", STANDARD.encode(publica.n_bytes())),
        ("X509Certificate", STANDARD.encode(certificado)),
    ] {
        let (abre, cierra) = (format!("<{etiqueta}>\n"), format!("</{etiqueta}>"));
        let lineas: Vec<_> = valor
            .as_bytes()
            .chunks(76)
            .map(|linea| std::str::from_utf8(linea).expect("base64"))
            .collect();
        let viejo = entre(&xml, &abre, &cierra).to_string();
        xml = xml.replacen(&viejo, &format!("{}\n", lineas.join("\n")), 1);
    }
    xml
}

#[test]
fn no_se_firma_un_documento_con_la_firma_mala() {
    let bueno = texto(&firmado(pedido(Tipo::Factura), 7).xml);
    assert_eq!(con_la_huella_rehecha(&bueno), bueno);

    // Detrás del bueno, otro sin ninguna marca.
    let (_, cuerpo) = bueno.split_once("<Documento ").expect("documento");
    let sin_marca = cuerpo
        .replace("DOCUMENTO DE PRUEBA - ", "")
        .replace("PRUEBA SIN VALIDEZ - ", "")
        .replace("F7T33", "F8T33");
    let pegado = format!("{bueno}<DTE version=\"1.0\">\n<Documento {sin_marca}");

    let otro_total = bueno.replacen("<MntTotal>1", "<MntTotal>2", 1);
    assert_ne!(otro_total, bueno);

    let valor = entre(&bueno, "<SignatureValue>\n", "</SignatureValue>");
    let sin_firma = bueno.replacen(valor, "AAAA\n", 1);

    let mut en_comentario = bueno.clone();
    for (etiqueta, marca) in [
        ("RznSoc", "DOCUMENTO DE PRUEBA - "),
        ("NmbItem", "PRUEBA SIN VALIDEZ - "),
    ] {
        let de = format!("<{etiqueta}>{marca}");
        let a = format!("<!--{de}</{etiqueta}>--><{etiqueta}>");
        assert!(en_comentario.contains(&de));
        en_comentario = en_comentario.replacen(&de, &a, 1);
    }

    let entre_medio = bueno.replacen("</Documento>\n", "</Documento>\n<!-- algo -->\n", 1);
    let al_final = format!("{bueno}\n");

    let mut pasaron = Vec::new();
    for (nombre, malo) in [
        ("otro pegado detrás", pegado),
        ("el total cambiado", con_la_huella_rehecha(&otro_total)),
        ("la firma cambiada", sin_firma),
        (
            "la marca en un comentario",
            con_la_huella_rehecha(&en_comentario),
        ),
        ("algo antes de la firma", entre_medio),
        ("algo al final", al_final),
    ] {
        let error = armar(&[latin1(&malo)]).err().map(|error| error.to_string());
        if !error.is_some_and(|error| error.contains("su firma no calza")) {
            pasaron.push(nombre);
        }
    }
    assert!(pasaron.is_empty(), "{pasaron:?}");
}

/// Bien firmado y con un certificado con marca, pero la marca del emisor no se ve.
#[test]
fn no_entra_la_marca_escondida_en_un_comentario() {
    let bueno = texto(&firmado(pedido(Tipo::Factura), 7).xml);
    let marca = "<RznSoc>DOCUMENTO DE PRUEBA - ";
    let escondida = format!("<!--{marca}</RznSoc>--><RznSoc>");
    assert!(bueno.contains(marca));
    let malo = con_la_huella_rehecha(&bueno.replacen(marca, &escondida, 1));
    let llave = certificado().llave_secreta().expect("llave");
    let malo = latin1(&con_otra_firma(&malo, certificado().der(), &llave));
    let error = armar(&[malo]).err().map(|error| error.to_string());
    assert!(
        error
            .as_ref()
            .is_some_and(|e| e.contains("no escribe este programa")),
        "{error:?}"
    );
}

#[test]
fn no_entra_uno_firmado_con_un_certificado_sin_marca() {
    let bueno = texto(&firmado(pedido(Tipo::Factura), 7).xml);
    // La ayuda de esta prueba firma igual que el crate.
    let llave = certificado().llave_secreta().expect("llave");
    assert_eq!(con_otra_firma(&bueno, certificado().der(), &llave), bueno);

    let (der, llave) = certificado_ajeno("/CN=Juan/serialNumber=12345678-5");
    let ajeno = latin1(&con_otra_firma(&bueno, &der, &llave));
    xmlsec1(&ajeno, "DTE", &der).expect("bien firmado");
    let error = armar(&[ajeno]).expect_err("no lleva la marca").to_string();
    assert!(error.contains("no es de prueba"), "{error}");
}
