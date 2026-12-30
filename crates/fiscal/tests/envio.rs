//! Lo que se manda al enviar: la semilla firmada, y qué sobres pueden salir.
mod comun;

use comun::programas::xmlsec1;
use comun::{AHORA, azar, casos, certificado, firmado, latin1, pedido, texto};
use getfactura_fiscal::{Enviable, ErrorFiscal, Tipo, firmar_semilla, sobre};
use time::macros::date;

fn armar(documentos: &[&[u8]]) -> Vec<u8> {
    let creada = date!(2026 - 12 - 01);
    sobre(documentos, certificado(), creada, AHORA, &mut azar()).expect("sobre")
}

#[test]
fn la_semilla_va_firmada_como_pide_el_manual() {
    let firmada = firmar_semilla("000002360958", certificado(), &mut azar()).expect("firmar");
    xmlsec1(firmada.as_bytes(), "getToken", certificado().der()).expect("firma");
    for parte in [
        "<?xml version=\"1.0\"?>\n<getToken>",
        "<Semilla>000002360958</Semilla>",
        "<Reference URI=\"\">",
        "<Transform Algorithm=\"http://www.w3.org/2000/09/xmldsig#enveloped-signature\">",
        "<X509Certificate>",
    ] {
        assert!(firmada.contains(parte), "{parte}");
    }
    let otra = firmada.replace("000002360958", "000002360959");
    assert!(xmlsec1(otra.as_bytes(), "getToken", certificado().der()).is_err());
}

/// La manda el servidor: puede traer cualquier cosa.
#[test]
fn solo_se_firma_un_numero() {
    for mala in [
        "",
        " 1",
        "-1",
        "12a",
        "<Semilla>1</Semilla>",
        "１２",
        &"1".repeat(31),
    ] {
        let error = firmar_semilla(mala, certificado(), &mut azar()).expect_err(mala);
        assert_eq!(error, ErrorFiscal::Semilla);
        assert!(mala.is_empty() || !error.to_string().contains(mala));
    }
}

#[test]
fn de_un_sobre_sale_lo_que_hay_que_preguntar() {
    for (nombre, pedido) in casos() {
        let boleta = pedido.tipo.es_boleta();
        let (tipo, fecha) = (pedido.tipo, pedido.fecha);
        let receptor = pedido.receptor.clone();
        let firmado = firmado(pedido, 7);
        let xml = armar(&[&firmado.xml]);
        let leido = Enviable::leer(xml.clone());
        if boleta {
            assert!(leido.is_err(), "{nombre}");
            continue;
        }
        let leido = leido.unwrap_or_else(|error| panic!("{nombre}: {error}"));
        assert_eq!(leido.xml(), xml);
        assert_eq!((leido.tipo, leido.folio, leido.fecha), (tipo, 7, fecha));
        assert_eq!(leido.rut_envia, certificado().rut());
        assert_eq!(leido.rut_emisor, "76123456-0");
        let esperado = receptor.map_or("66666666-6".into(), |ficha| ficha.identificador);
        assert_eq!(leido.rut_receptor, esperado, "{nombre}");
        assert_eq!(leido.total.to_string(), firmado.montos.total.to_string());
    }
}

#[test]
fn nada_mas_puede_salir() {
    let uno = firmado(pedido(Tipo::Factura), 1).xml;
    let dos = firmado(pedido(Tipo::Factura), 2).xml;
    let bueno = armar(&[&uno]);
    Enviable::leer(bueno.clone()).expect("bueno");
    let plano = texto(&bueno);
    let cambiado = |viejo: &str, nuevo: &str| {
        let otro = plano.replacen(viejo, nuevo, 1);
        assert_ne!(otro, plano, "{viejo}");
        latin1(&otro)
    };
    for (que, malo) in [
        ("dos documentos", armar(&[&uno, &dos])),
        ("un documento sin sobre", uno.clone()),
        ("vacío", Vec::new()),
        ("cortado", bueno[..bueno.len() - 1].to_vec()),
        ("con algo de más", [&bueno[..], b" "].concat()),
        (
            "otra empresa",
            cambiado("<RutEmisor>76123456-0", "<RutEmisor>77654321-7"),
        ),
        (
            "otra persona",
            cambiado("<RutEnvia>12345678-5", "<RutEnvia>11111111-1"),
        ),
        ("otro folio", cambiado("<Folio>1<", "<Folio>2<")),
        ("sin la marca", cambiado("DOCUMENTO DE PRUEBA - ", "")),
        ("otra resolución", cambiado("<NroResol>0", "<NroResol>80")),
        ("un comentario", cambiado("<Caratula", "<!-- --><Caratula")),
    ] {
        assert!(Enviable::leer(malo).is_err(), "{que}");
    }
}

/// Lleva datos del cliente: al mostrarlo solo dice cuál es.
#[test]
fn al_mostrar_un_sobre_no_salen_sus_datos() {
    let sobre = Enviable::leer(armar(&[&firmado(pedido(Tipo::Factura), 7).xml])).expect("leer");
    assert_eq!(format!("{sobre:?}"), "Enviable(Factura 7)");
}
