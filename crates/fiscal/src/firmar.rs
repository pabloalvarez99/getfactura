use rsa::rand_core::CryptoRng;
use rsa::traits::PublicKeyParts;
use sha1::{Digest, Sha1};
use time::{PrimitiveDateTime, macros::format_description};
use zeroize::Zeroizing;

use crate::certificado::revisar;
use crate::documento::{armar, nombre_de_item, receptor};
use crate::llave::{calza_sha1, firmar_sha1};
use crate::timbre::Datos;
use crate::xml::{a_base64, a_latin1, dentro, desde_base64};
use crate::{Caf, Certificado, ErrorFiscal, Montos, Preparado};

pub(crate) const DECLARACION: &str = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n";
/// Van en la raíz de un documento solo y en la del sobre. Así lo firmado se lee igual
/// en los dos, y la firma del documento sirve dentro del sobre.
pub(crate) const ESPACIOS: &str = "xmlns=\"http://www.sii.cl/SiiDte\" \
     xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
const ESPACIO_XSI: &str = "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
const C14N: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";

/// Un documento de prueba, firmado en este equipo y sin enviar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Firmado {
    /// El `DTE` solo, en ISO-8859-1. El timbre va adentro.
    pub xml: Vec<u8>,
    pub montos: Montos,
}

/// Marca, timbra y firma.
pub fn firmar(
    preparado: &Preparado,
    folio: u32,
    caf: &Caf,
    certificado: &Certificado,
    ahora: PrimitiveDateTime,
    azar: &mut impl CryptoRng,
) -> Result<Firmado, ErrorFiscal> {
    let pedido = &preparado.pedido;
    if caf.tipo != pedido.tipo {
        return Err(ErrorFiscal::Caf("es de otro tipo de documento"));
    }
    if caf.rut != pedido.emisor.ficha.identificador {
        return Err(ErrorFiscal::Caf("es de otra empresa"));
    }
    if !(caf.desde..=caf.hasta).contains(&folio) {
        return Err(ErrorFiscal::Caf("no trae ese folio"));
    }
    if pedido.fecha < caf.fecha {
        return Err(ErrorFiscal::Fecha("es anterior a la de sus folios"));
    }
    if pedido.fecha > ahora.date() {
        return Err(ErrorFiscal::Fecha("es posterior a hoy, según este equipo"));
    }
    let ahora = escribir_hora(ahora)?;
    let receptor = receptor(pedido);
    let corto = |texto: &str| texto.chars().take(40).collect::<String>();
    let primero = pedido.items.first().map_or("", |item| &item.descripcion);
    let timbre = Datos {
        rut_emisor: &pedido.emisor.ficha.identificador,
        tipo: pedido.tipo.codigo(),
        folio,
        fecha: &pedido.fecha.to_string(),
        rut_receptor: receptor.rut,
        receptor: &corto(receptor.nombre),
        total: &preparado.montos.total.to_string(),
        primer_item: &corto(&nombre_de_item(0, primero).0),
        caf: &caf.nodo,
        ahora: &ahora,
    }
    .timbrar(&caf.llave, azar)?;
    let documento = armar(preparado, folio, &receptor, &timbre, &ahora);
    let firma = firma_xml(&documento, certificado, azar)?;
    let xml =
        format!("{DECLARACION}<DTE {ESPACIOS} version=\"1.0\">\n{documento}\n{firma}\n</DTE>\n");
    Ok(Firmado {
        xml: a_latin1(&xml).ok_or(ErrorFiscal::Letras)?,
        montos: preparado.montos.clone(),
    })
}

/// Los esquemas llegan hasta 2050.
pub(crate) fn escribir_hora(ahora: PrimitiveDateTime) -> Result<String, ErrorFiscal> {
    if !(2003..=2050).contains(&ahora.year()) {
        return Err(ErrorFiscal::Fecha("de este equipo está mal"));
    }
    ahora
        .format(format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second]"
        ))
        .map_err(|_| ErrorFiscal::Fecha("de este equipo está mal"))
}

/// Lo que va en `DigestValue`.
pub(crate) fn huella(elemento: &str) -> String {
    a_base64(&Sha1::digest(canonico(elemento, ESPACIOS)))
}

/// La `<Signature>` de un elemento escrito por este crate: `<Nombre ID="..">..</Nombre>`.
pub(crate) fn firma_xml(
    elemento: &str,
    certificado: &Certificado,
    azar: &mut impl CryptoRng,
) -> Result<String, ErrorFiscal> {
    let datos = lo_firmado(elemento)?;
    firmar_datos(&datos, &espacios_de_firma(), certificado, azar)
}

fn firmar_datos(
    datos: &str,
    espacios: &str,
    certificado: &Certificado,
    azar: &mut impl CryptoRng,
) -> Result<String, ErrorFiscal> {
    let canonicos = canonico(datos, espacios);
    let firma = firmar_sha1(&certificado.llave, canonicos.as_bytes(), azar)?;
    Ok(escribir_firma(
        datos,
        &firma,
        &certificado.llave,
        &certificado.der,
    ))
}

/// La semilla del SII, firmada como pide para dar un token. Es un secreto: no se guarda ni se muestra.
pub fn firmar_semilla(
    semilla: &str,
    certificado: &Certificado,
    azar: &mut impl CryptoRng,
) -> Result<Zeroizing<String>, ErrorFiscal> {
    // Nunca se firma un texto cualquiera que mande el servidor.
    if semilla.is_empty() || semilla.len() > 30 || !semilla.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ErrorFiscal::Semilla);
    }
    // Se firma entero, sin la firma que va adentro, y no hereda espacios de nombres.
    let partes = [
        "<getToken>\n<item>\n<Semilla>",
        semilla,
        "</Semilla>\n</item>\n",
    ];
    let inicio = Zeroizing::new(partes.concat());
    let huella = Sha1::new()
        .chain_update(&*inicio)
        .chain_update("</getToken>");
    let huella = a_base64(&huella.finalize());
    let datos = escribir_datos("", &format!("{DSIG}enveloped-signature"), &huella);
    let firma = firmar_datos(&datos, &format!("xmlns=\"{DSIG}\""), certificado, azar)?;
    let partes = [
        "<?xml version=\"1.0\"?>\n",
        &inicio,
        &firma,
        "</getToken>\n",
    ];
    Ok(Zeroizing::new(partes.concat()))
}

/// `firma` tiene que ser, letra por letra, la que `firma_xml` haría de `elemento` con el certificado
/// que trae. Ese certificado lleva la marca y se firmó a sí mismo. Devuelve su RUT.
pub(crate) fn revisar_firma(elemento: &str, firma: &str) -> Result<String, ErrorFiscal> {
    let error = ErrorFiscal::Documento("su firma no calza");
    let bytes =
        |etiqueta| dentro(firma, etiqueta).and_then(|texto| desde_base64(&texto.replace('\n', "")));
    let (Some(valor), Some(der)) = (bytes("SignatureValue"), bytes("X509Certificate")) else {
        return Err(error);
    };
    let (rut, llave) = revisar(&der)?;
    let datos = lo_firmado(elemento)?;
    let canonicos = canonico(&datos, &espacios_de_firma());
    if firma != escribir_firma(&datos, &valor, &llave, &der)
        || !calza_sha1(&llave, canonicos.as_bytes(), &valor)
    {
        return Err(error);
    }
    Ok(rut)
}

fn espacios_de_firma() -> String {
    format!("xmlns=\"{DSIG}\" {ESPACIO_XSI}")
}

/// El `<SignedInfo>` de un elemento.
fn lo_firmado(elemento: &str) -> Result<String, ErrorFiscal> {
    let id = elemento
        .split('"')
        .nth(1)
        .ok_or(ErrorFiscal::Documento("no se entiende"))?;
    Ok(escribir_datos(&format!("#{id}"), C14N, &huella(elemento)))
}

fn escribir_datos(lugar: &str, transformacion: &str, huella: &str) -> String {
    format!(
        "<SignedInfo>\n\
         <CanonicalizationMethod Algorithm=\"{C14N}\"></CanonicalizationMethod>\n\
         <SignatureMethod Algorithm=\"{DSIG}rsa-sha1\"></SignatureMethod>\n\
         <Reference URI=\"{lugar}\">\n\
         <Transforms>\n<Transform Algorithm=\"{transformacion}\"></Transform>\n</Transforms>\n\
         <DigestMethod Algorithm=\"{DSIG}sha1\"></DigestMethod>\n\
         <DigestValue>{huella}</DigestValue>\n\
         </Reference>\n\
         </SignedInfo>"
    )
}

fn escribir_firma(datos: &str, firma: &[u8], llave: &impl PublicKeyParts, der: &[u8]) -> String {
    format!(
        "<Signature xmlns=\"{DSIG}\">\n{datos}\n\
         <SignatureValue>\n{}</SignatureValue>\n\
         <KeyInfo>\n<KeyValue>\n<RSAKeyValue>\n\
         <Modulus>\n{}</Modulus>\n<Exponent>{}</Exponent>\n\
         </RSAKeyValue>\n</KeyValue>\n\
         <X509Data>\n<X509Certificate>\n{}</X509Certificate>\n</X509Data>\n\
         </KeyInfo>\n</Signature>",
        en_lineas(firma),
        en_lineas(&llave.n_bytes()),
        a_base64(&llave.e_bytes()),
        en_lineas(der),
    )
}

/// La forma canónica (C14N 1.0) de un elemento escrito por este crate, en UTF-8. Alcanza con dos
/// cambios: los espacios de nombres que hereda, y las comillas, que en un texto van sin escapar.
/// Lo demás ya se escribe canónico: sin etiquetas vacías cortas, comentarios ni `\r`.
fn canonico(elemento: &str, espacios: &str) -> String {
    let corte = elemento.find([' ', '>']).unwrap_or(elemento.len());
    let (inicio, resto) = elemento.split_at(corte);
    let resto = resto.replace("&quot;", "\"").replace("&apos;", "'");
    format!("{inicio} {espacios}{resto}")
}

/// Base64 en líneas de 76, como pide el SII.
fn en_lineas(bytes: &[u8]) -> String {
    let texto = a_base64(bytes);
    let mut salida = String::with_capacity(texto.len() + texto.len() / 76 + 1);
    for (posicion, letra) in texto.chars().enumerate() {
        if posicion > 0 && posicion % 76 == 0 {
            salida.push('\n');
        }
        salida.push(letra);
    }
    salida.push('\n');
    salida
}
