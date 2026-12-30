mod comun;

use comun::programas::{certificado_ajeno, openssl};
use comun::{HOY, autoridad, azar, caf_secreto, certificado, emisor, entre, firma_sha1, latin1};
use getfactura_fiscal::prueba::{self, Autoridad};
use getfactura_fiscal::{AutoridadPublica, Caf, Certificado, ErrorFiscal, Tipo};

fn motivo(resultado: Result<Caf, ErrorFiscal>) -> String {
    resultado.expect_err("debía rechazarse").to_string()
}

fn cambiar(xml: &[u8], de: &str, a: &str) -> Vec<u8> {
    let texto: String = xml.iter().copied().map(char::from).collect();
    assert!(texto.contains(de), "no está {de}");
    texto
        .replacen(de, a, 1)
        .chars()
        .map(|letra| u8::try_from(u32::from(letra)).expect("latin1"))
        .collect()
}

#[test]
fn un_caf_de_esta_autoridad_se_lee() {
    let caf = Caf::leer(&caf_secreto(Tipo::Boleta), &autoridad().publica()).expect("caf");
    assert_eq!(caf.rut(), "76123456-0");
    assert_eq!(caf.tipo(), Tipo::Boleta);
    assert_eq!((caf.desde(), caf.hasta()), (1, 1000));
    assert!(caf.publico().starts_with("<CAF version=\"1.0\"><DA><RE>"));
    assert!(
        caf.publico()
            .contains("<RS>Ferretería Ñandú &amp; Compañía &lt;Sur&gt;</RS>")
    );
    assert!(!caf.publico().contains("PRIVATE"));
}

#[test]
fn el_caf_de_otra_autoridad_se_rechaza() {
    let otra = prueba::autoridad(&mut azar()).expect("otra");
    let xml = caf_secreto(Tipo::Factura);
    assert!(motivo(Caf::leer(&xml, &otra.publica())).contains("no lo firmó la autoridad"));
}

#[test]
fn un_caf_tocado_se_rechaza() {
    let publica = autoridad().publica();
    let xml = caf_secreto(Tipo::Factura);
    for (de, a) in [
        ("<RE>76123456-0", "<RE>77654321-7"),
        ("<TD>33", "<TD>34"),
        ("<D>1<", "<D>2<"),
        ("<H>1000<", "<H>1001<"),
        ("<FA>2026", "<FA>2025"),
        ("<IDK>0", "<IDK>1"),
        ("Ñandú", "Ñandu"),
    ] {
        let malo = cambiar(&xml, de, a);
        assert!(
            motivo(Caf::leer(&malo, &publica)).contains("no lo firmó la autoridad"),
            "{de}"
        );
    }
    // La llave de otro CAF, con los folios de este.
    let otro = caf_secreto(Tipo::Factura);
    let texto = |xml: &[u8]| -> String { xml.iter().copied().map(char::from).collect() };
    let llave = |xml: &str| {
        let (_, resto) = xml.split_once("<RSASK>").expect("llave");
        resto.split_once("</RSASK>").expect("llave").0.to_string()
    };
    let (mio, ajeno) = (texto(&xml), texto(&otro));
    let cruzado = cambiar(&xml, &llave(&mio), &llave(&ajeno));
    assert!(motivo(Caf::leer(&cruzado, &publica)).contains("no es la de estos folios"));
    // Lo que se agrega fuera de lo firmado no entra al timbre.
    let extra = cambiar(&xml, "</DA>", "</DA><X>9</X>");
    let caf = Caf::leer(&extra, &publica).expect("caf");
    assert!(!caf.publico().contains("<X>"));
    // Basura, vacío y cortes en cualquier parte: error, nunca un cierre.
    for corte in 0..xml.len() {
        assert!(Caf::leer(&xml[..corte], &publica).is_err() || corte > xml.len() - 25);
    }
}

/// Aunque la llave de la autoridad calce: el número de la nuestra es 0, y el SII no usa ese.
#[test]
fn un_caf_con_otro_numero_de_llave_se_rechaza() {
    let xml = cambiar(&caf_secreto(Tipo::Factura), "<IDK>0<", "<IDK>100<");
    let texto = comun::texto(&xml);
    let da = format!("<DA>{}</DA>", entre(&texto, "<DA>", "</DA>"));
    let llave = autoridad().llave_secreta().expect("llave");
    let firma = firma_sha1(&llave, &latin1(&da));
    let vieja = entre(&texto, "<FRMA algoritmo=\"SHA1withRSA\">", "</FRMA>");
    let error = motivo(Caf::leer(
        &cambiar(&xml, vieja, &firma),
        &autoridad().publica(),
    ));
    assert!(error.contains("no es de la autoridad de prueba"), "{error}");
}

#[test]
fn rangos_que_no_se_dan() {
    for (desde, hasta) in [(0, 5), (6, 5), (1, 1001), (u32::MAX, 1)] {
        let tipo = Tipo::Factura;
        let malo = prueba::caf(
            autoridad(),
            &emisor().ficha,
            tipo,
            desde,
            hasta,
            HOY,
            &mut azar(),
        );
        assert!(malo.is_err(), "{desde} a {hasta}");
    }
}

#[test]
fn nada_se_ve_al_imprimir_las_llaves() {
    let secreto = prueba::caf(
        autoridad(),
        &emisor().ficha,
        Tipo::Factura,
        5,
        5,
        HOY,
        &mut azar(),
    )
    .expect("caf");
    let caf = Caf::leer(secreto.secreto(), &autoridad().publica()).expect("caf");
    assert_eq!(format!("{caf:?}"), "Caf(..)");
    assert_eq!(format!("{secreto:?}"), "CafCifrable(..)");
    assert_eq!(format!("{:?}", autoridad()), "Autoridad(..)");
    assert_eq!(format!("{:?}", certificado()), "Certificado(..)");
}

#[test]
fn autoridad_y_certificado_se_guardan_y_se_abren() {
    let secreta = autoridad().llave_secreta().expect("llave");
    let abierta = Autoridad::abrir(&secreta).expect("abrir");
    let publica = autoridad().publica();
    assert!(abierta.publica() == publica);
    let guardada = publica.guardar().expect("guardar");
    assert!(AutoridadPublica::abrir(&guardada).expect("abrir") == publica);

    let llave = certificado().llave_secreta().expect("llave");
    let igual = Certificado::abrir(certificado().der(), &llave).expect("abrir");
    assert_eq!(igual.rut(), "12345678-5");
    assert_eq!(igual.der(), certificado().der());
    let error = Certificado::abrir(certificado().der(), &secreta).expect_err("otra llave");
    assert!(error.to_string().contains("la llave es de otro"));
}

#[test]
fn openssl_entiende_el_certificado_y_ve_la_marca() {
    let opciones = [
        "x509",
        "-inform",
        "DER",
        "-noout",
        "-subject",
        "-dates",
        "-nameopt",
        "utf8,sep_comma_plus",
    ];
    let texto = String::from_utf8(openssl(&opciones, certificado().der())).expect("texto");
    assert!(texto.contains("PRUEBA SIN VALIDEZ - José Ñuñez"), "{texto}");
    assert!(texto.contains("12345678-5"), "{texto}");
    assert!(texto.contains("Dec 31 23:59:59 2050"), "{texto}");
}

#[test]
fn un_certificado_sin_la_marca_no_se_abre() {
    let (der, privada) = certificado_ajeno("/CN=Juan/serialNumber=12345678-5");
    let error = Certificado::abrir(&der, &privada).expect_err("ajeno");
    assert!(error.to_string().contains("no es de prueba"), "{error}");
}

/// El certificado no va cifrado en la base: lo que se le cambie se tiene que notar.
#[test]
fn un_certificado_tocado_no_se_abre() {
    let llave = certificado().llave_secreta().expect("llave");
    let der = certificado().der();
    let rut = b"12345678-5";
    let mut otro = der.to_vec();
    let lugares: Vec<_> = (0..der.len())
        .filter(|n| der[*n..].starts_with(rut))
        .collect();
    assert!(!lugares.is_empty());
    for lugar in lugares {
        otro[lugar..lugar + rut.len()].copy_from_slice(b"77654321-7");
    }
    let error = Certificado::abrir(&otro, &llave).expect_err("otro RUT");
    assert!(
        error.to_string().contains("no se firmó a sí mismo"),
        "{error}"
    );

    for lugar in 0..der.len() {
        let mut malo = der.to_vec();
        malo[lugar] ^= 1;
        assert!(Certificado::abrir(&malo, &llave).is_err(), "byte {lugar}");
    }
}
