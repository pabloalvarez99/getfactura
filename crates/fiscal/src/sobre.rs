use std::fmt;

use rsa::rand_core::CryptoRng;
use time::macros::format_description;
use time::{Date, PrimitiveDateTime};

use crate::documento::{MARCA_EMISOR, MARCA_ITEM};
use crate::firmar::{DECLARACION, ESPACIOS, escribir_hora, firma_xml, huella, revisar_firma};
use crate::xml::{a_latin1, dentro, desde_latin1};
use crate::{Certificado, ErrorFiscal, Tipo};

/// Documentos por sobre, según el SII.
const MAXIMO_DTE: usize = 2000;
const MAXIMO_BOLETAS: usize = 500;

const ENVIO: &str = "EnvioDTE";
const ESQUEMA: &str = "EnvioDTE_v10.xsd";

/// Un documento de `firmar`, sin su declaración ni sus espacios de nombres.
pub(crate) struct Documento {
    tipo: Tipo,
    rut_emisor: String,
    id: String,
    dte: String,
}

/// El sobre que pide el SII, firmado: `EnvioDTE` o `EnvioBOLETA`. La resolución es inventada:
/// número 0 y la fecha en que se creó la base.
pub fn sobre(
    documentos: &[&[u8]],
    certificado: &Certificado,
    base_creada: Date,
    ahora: PrimitiveDateTime,
    azar: &mut impl CryptoRng,
) -> Result<Vec<u8>, ErrorFiscal> {
    let error = |motivo| Err(ErrorFiscal::Documento(motivo));
    let documentos = documentos
        .iter()
        .map(|xml| revisar(xml))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(primero) = documentos.first() else {
        return error("el sobre está vacío");
    };
    let boletas = primero.tipo.es_boleta();
    if documentos.iter().any(|d| d.tipo.es_boleta() != boletas) {
        return error("las boletas van en su propio sobre");
    }
    if documentos
        .iter()
        .any(|d| d.rut_emisor != primero.rut_emisor)
    {
        return error("en un sobre van documentos de una sola empresa");
    }
    let (raiz, esquema, maximo) = if boletas {
        ("EnvioBOLETA", "EnvioBOLETA_v11.xsd", MAXIMO_BOLETAS)
    } else {
        (ENVIO, ESQUEMA, MAXIMO_DTE)
    };
    if documentos.len() > maximo {
        return error("son demasiados para un sobre");
    }
    let mut ids: Vec<_> = documentos.iter().map(|d| &d.id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != documentos.len() {
        return error("está dos veces en el sobre");
    }

    let subtotales: String = Tipo::TODOS
        .into_iter()
        .map(|tipo| (tipo, documentos.iter().filter(|d| d.tipo == tipo).count()))
        .filter(|(_, cuantos)| *cuantos > 0)
        .map(|(tipo, cuantos)| {
            let codigo = tipo.codigo();
            format!(
                "<SubTotDTE>\n<TpoDTE>{codigo}</TpoDTE>\n<NroDTE>{cuantos}</NroDTE>\n</SubTotDTE>\n"
            )
        })
        .collect();
    let todos: String = documentos.iter().map(|d| d.dte.as_str()).collect();
    let conjunto = format!(
        "<SetDTE ID=\"SetDoc\">\n<Caratula version=\"1.0\">\n\
         <RutEmisor>{}</RutEmisor>\n<RutEnvia>{}</RutEnvia>\n\
         <RutReceptor>60803000-K</RutReceptor>\n\
         <FchResol>{base_creada}</FchResol>\n<NroResol>0</NroResol>\n\
         <TmstFirmaEnv>{}</TmstFirmaEnv>\n{subtotales}</Caratula>\n{todos}</SetDTE>",
        primero.rut_emisor,
        certificado.rut,
        escribir_hora(ahora)?,
    );
    let firma = firma_xml(&conjunto, certificado, azar)?;
    // El SII mira las dos primeras líneas: las letras y el esquema.
    let inicio = inicio(raiz, esquema);
    let xml = format!("{inicio}{conjunto}\n{firma}\n</{raiz}>\n");
    a_latin1(&xml).ok_or(ErrorFiscal::Letras)
}

fn inicio(raiz: &str, esquema: &str) -> String {
    format!(
        "{DECLARACION}<{raiz} {ESPACIOS} \
         xsi:schemaLocation=\"http://www.sii.cl/SiiDte {esquema}\" version=\"1.0\">\n"
    )
}

/// Un sobre que se puede enviar, y lo que hay que decir para preguntar por su documento. Solo sale
/// de lo que escribió `sobre`: con un documento, su marca y sus firmas.
#[derive(Clone, PartialEq, Eq)]
pub struct Enviable {
    xml: Vec<u8>,
    pub rut_envia: String,
    pub rut_emisor: String,
    pub rut_receptor: String,
    pub tipo: Tipo,
    pub folio: u32,
    pub fecha: Date,
    pub total: u64,
}

/// Solo cuál es: lo demás son datos del cliente.
impl fmt::Debug for Enviable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Enviable({:?} {})", self.tipo, self.folio)
    }
}

impl Enviable {
    /// Las boletas van por otro camino, que todavía no existe.
    pub fn leer(xml: Vec<u8>) -> Result<Enviable, ErrorFiscal> {
        let error = ErrorFiscal::Documento("no es un sobre con un documento de prueba");
        let texto = desde_latin1(&xml);
        let partes = || {
            let cuerpo = texto.strip_prefix(&inicio(ENVIO, ESQUEMA))?;
            let (conjunto, firma) = cuerpo.split_once("</SetDTE>\n")?;
            let firma = firma.strip_suffix(&format!("\n</{ENVIO}>\n"))?;
            let (caratula, documento) =
                conjunto.split_once("</Caratula>\n<DTE version=\"1.0\">\n")?;
            Some((conjunto, firma, caratula, documento))
        };
        let (conjunto, firma, caratula, documento) = partes().ok_or(error.clone())?;
        let rut_envia = revisar_firma(&format!("{conjunto}</SetDTE>"), firma)?;
        let solo = format!("{DECLARACION}<DTE {ESPACIOS} version=\"1.0\">\n{documento}");
        let revisado = revisar(&a_latin1(&solo).ok_or(ErrorFiscal::Letras)?)?;
        if dentro(caratula, "RutEnvia") != Some(&rut_envia)
            || dentro(caratula, "RutEmisor") != Some(&revisado.rut_emisor)
            || caratula.contains("<!")
        {
            return Err(error);
        }
        let datos = || {
            let fecha = dentro(documento, "FchEmis")?;
            Some(Enviable {
                rut_envia,
                rut_emisor: revisado.rut_emisor,
                rut_receptor: dentro(documento, "RUTRecep")?.to_string(),
                tipo: revisado.tipo,
                folio: dentro(documento, "Folio")?.parse().ok()?,
                fecha: Date::parse(fecha, format_description!("[year]-[month]-[day]")).ok()?,
                total: dentro(documento, "MntTotal")?.parse().ok()?,
                xml,
            })
        };
        datos().ok_or(error)
    }

    /// Los bytes exactos: un reintento manda los mismos.
    pub fn xml(&self) -> &[u8] {
        &self.xml
    }
}

/// Solo acepta lo que escribe `firmar`: con su forma, la marca y su firma, sin nada
/// más.
pub(crate) fn revisar(xml: &[u8]) -> Result<Documento, ErrorFiscal> {
    let error = |motivo| ErrorFiscal::Documento(motivo);
    let xml = desde_latin1(xml);
    let cuerpo = xml
        .strip_prefix(DECLARACION)
        .and_then(|xml| xml.strip_prefix(&format!("<DTE {ESPACIOS} version=\"1.0\">\n")))
        .ok_or(error("no se entiende"))?;
    let fin = cuerpo.find("</Documento>").ok_or(error("no se entiende"))? + "</Documento>".len();
    let (documento, resto) = cuerpo.split_at(fin);
    let tipo = dentro(documento, "TipoDTE")
        .and_then(|codigo| codigo.parse().ok())
        .and_then(Tipo::desde_codigo)
        .ok_or(error("no se entiende"))?;
    let etiqueta = if tipo.es_boleta() {
        "RznSocEmisor"
    } else {
        "RznSoc"
    };
    let marcado =
        |etiqueta, marca| dentro(documento, etiqueta).is_some_and(|t| t.starts_with(marca));
    if !marcado(etiqueta, MARCA_EMISOR) || !marcado("NmbItem", MARCA_ITEM) {
        return Err(error("no lleva la marca de prueba"));
    }
    if dentro(resto, "DigestValue") != Some(huella(documento).as_str()) {
        return Err(error("cambió después de firmarlo"));
    }
    let firma = resto
        .strip_prefix('\n')
        .and_then(|resto| resto.strip_suffix("\n</DTE>\n"))
        .ok_or(error("su firma no calza"))?;
    revisar_firma(documento, firma)?;
    // Un comentario podría esconder la marca. En un texto, `<` va siempre escapado.
    if documento.contains("<!") {
        return Err(error("trae algo que no escribe este programa"));
    }
    Ok(Documento {
        tipo,
        rut_emisor: dentro(documento, "RUTEmisor")
            .ok_or(error("no se entiende"))?
            .to_string(),
        id: documento.split('"').nth(1).unwrap_or_default().to_string(),
        dte: format!("<DTE version=\"1.0\">\n{cuerpo}"),
    })
}
