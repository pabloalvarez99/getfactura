//! El timbre tiene que caber en el PDF417 que se imprime.

mod comun;

use comun::{autoridad, azar, casos, certificado, entre, firmado, item, latin1, pedido, texto};
use getfactura_domain::Descuento;
use getfactura_fiscal::{Caf, ErrorFiscal, Pedido, Tipo, firmar, preparar, prueba};

/// Los bytes que caben en las dos hojas, con corrección de nivel 5.
const MAXIMO: usize = 1028;

fn timbre(xml: &str) -> String {
    format!(
        "<TED version=\"1.0\">{}</TED>",
        entre(xml, "<TED version=\"1.0\">", "</TED>")
    )
}

/// Lo más largo que se puede pedir: puras comillas, folios de 10 cifras y montos enormes.
fn peor(tipo: Tipo) -> Pedido {
    let mut peor = pedido(tipo);
    let impuesto = peor.items[0].impuesto.clone();
    peor.emisor.ficha.nombre = "\"".repeat(100);
    let mut cliente = comun::cliente();
    cliente.nombre = "\"".repeat(100);
    peor.receptor = Some(cliente);
    peor.items = vec![
        item(
            &"\"".repeat(200),
            "999999.9999",
            "9999999999.9999",
            &impuesto
        );
        60
    ];
    peor
}

fn firmado_con_folio_largo(pedido: Pedido) -> String {
    let (desde, hasta) = (4_294_966_296, 4_294_967_295);
    let secreto = prueba::caf(
        autoridad(),
        &pedido.emisor.ficha,
        pedido.tipo,
        desde,
        hasta,
        pedido.fecha,
        &mut azar(),
    )
    .expect("caf");
    let caf = Caf::leer(secreto.secreto(), &autoridad().publica()).expect("leer");
    let preparado = preparar(pedido).expect("preparar");
    let firmado = firmar(
        &preparado,
        hasta,
        &caf,
        certificado(),
        comun::AHORA,
        &mut azar(),
    );
    texto(&firmado.expect("firmar").xml)
}

#[test]
fn el_timbre_siempre_cabe() {
    let mut largos: Vec<(String, usize)> = casos()
        .into_iter()
        .map(|(nombre, pedido)| {
            (
                nombre,
                latin1(&timbre(&texto(&firmado(pedido, 7).xml))).len(),
            )
        })
        .collect();
    for tipo in Tipo::TODOS {
        let largo = timbre(&firmado_con_folio_largo(peor(tipo))).chars().count();
        largos.push((format!("peor {tipo:?}"), largo));
    }
    // Cada comilla ocupa 6: con 0 a 5 letras antes, alguno llega justo al tope.
    for letras in 0..6 {
        let mut pedido = peor(Tipo::Factura);
        let cliente = pedido.receptor.as_mut().expect("cliente");
        cliente.nombre = "A".repeat(letras) + &"\"".repeat(90);
        let largo = timbre(&firmado_con_folio_largo(pedido)).chars().count();
        largos.push((format!("justo, con {letras} letras"), largo));
    }
    println!("{largos:?}");
    // Una cuenta mala de lo que rodea al texto dejaría timbres que no caben, o cortaría de más.
    let mayor = largos.iter().map(|(_, largo)| *largo).max();
    assert_eq!(mayor, Some(MAXIMO));
    let fuera: Vec<_> = largos.iter().filter(|(_, largo)| *largo > MAXIMO).collect();
    assert!(fuera.is_empty(), "no caben en {MAXIMO}: {fuera:?}");
}

#[test]
fn se_acorta_solo_en_el_timbre_y_solo_lo_que_sobra() {
    let comillas = |cuantas| "&quot;".repeat(cuantas);
    let xml = firmado_con_folio_largo(peor(Tipo::Factura));
    let ted = timbre(&xml);
    let cliente = entre(&ted, "<RSR>", "</RSR>");
    let primero = entre(&ted, "<IT1>", "</IT1>");
    let cuantas = cliente.len() / 6;
    assert_eq!(cliente, comillas(cuantas), "por letras enteras");
    assert!((1..40).contains(&cuantas), "{cuantas}");
    // Primero el cliente: el ítem se toca solo si al cliente le queda una letra.
    if cuantas > 1 {
        assert_eq!(primero, format!("PRUEBA SIN VALIDEZ - {}", comillas(19)));
    } else {
        assert!(primero.starts_with("PRUEBA SIN VALIDEZ - "), "{primero}");
    }
    assert!(ted.len() + 6 > MAXIMO, "se cortó de más: {}", ted.len());
    let entero = format!("<RznSocRecep>{}</RznSocRecep>", comillas(100));
    assert!(xml.contains(&entero), "en el documento va completo");

    // Lo que cabe no se toca.
    let mut simple = pedido(Tipo::Factura);
    simple.receptor.as_mut().expect("cliente").nombre = "Ñ".repeat(60);
    simple.items[0].descripcion = "á".repeat(60);
    simple.items[0].descuento = Some(Descuento::Porcentaje(comun::numero("10")));
    let ted = timbre(&texto(&firmado(simple, 7).xml));
    assert_eq!(entre(&ted, "<RSR>", "</RSR>"), "Ñ".repeat(40));
    let primero = format!("PRUEBA SIN VALIDEZ - {}", "á".repeat(19));
    assert_eq!(entre(&ted, "<IT1>", "</IT1>"), primero);
}

/// La de los folios, de 512 bits como el ejemplo del SII. La autoridad sigue en 1024.
#[test]
fn solo_la_llave_de_los_folios_es_corta() {
    let (secreto, _) = comun::caf(Tipo::Factura);
    let secreto = texto(secreto);
    let largo = |texto: &str| texto.len() / 4 * 3 - texto.matches('=').count();
    assert_eq!(largo(entre(&secreto, "<M>", "</M>")), 64);
    let frma = entre(&secreto, "<FRMA algoritmo=\"SHA1withRSA\">", "</FRMA>");
    assert_eq!(largo(frma), 128);
}

/// Uno de los de antes, con llave de 1024: su timbre podría no caber.
#[test]
fn un_caf_con_otro_largo_de_llave_se_rechaza() {
    let (secreto, _) = comun::caf(Tipo::Factura);
    let secreto = texto(secreto);
    let ajena = comun::programas::openssl(&["genrsa", "-traditional", "1024"], b"");
    let publica = comun::programas::openssl(&["rsa", "-noout", "-modulus"], &ajena);
    let hexa = texto(&publica);
    let hexa = hexa.trim().trim_start_matches("Modulus=");
    let bytes: Vec<u8> = (0..hexa.len() / 2)
        .map(|n| u8::from_str_radix(&hexa[2 * n..2 * n + 2], 16).expect("hexa"))
        .collect();
    use base64::{Engine, engine::general_purpose::STANDARD};
    let da = format!("<DA>{}</DA>", entre(&secreto, "<DA>", "</DA>"));
    let nuevo = da.replace(entre(&da, "<M>", "</M>"), &STANDARD.encode(bytes));
    let llave = autoridad().llave_secreta().expect("llave");
    let firma = comun::firma_sha1(&llave, &latin1(&nuevo));
    let xml = secreto
        .replace(&da, &nuevo)
        .replace(entre(&secreto, "SHA1withRSA\">", "</FRMA>"), &firma)
        .replace(entre(&secreto, "<RSASK>", "</RSASK>"), &texto(&ajena));
    let error = Caf::leer(&latin1(&xml), &autoridad().publica()).expect_err("1024");
    assert_eq!(error, ErrorFiscal::Caf("su llave no es de 512 bits"));
}
