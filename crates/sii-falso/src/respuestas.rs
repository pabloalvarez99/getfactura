//! El texto de cada respuesta, como en los manuales. Lo que contesta ante un token malo no trae
//! ejemplo ahí: la forma está SIN CONFIRMAR. Esas repiten la semilla o el token, para ver que nadie
//! los guarde.
use std::time::{Instant, SystemTime};

use crate::{Estado, Preguntado, Recibido, Veredicto};

/// Lo que se dice, y lo mismo pero de otro.
pub struct Respuesta {
    pub buena: String,
    pub de_otro: String,
}

impl Respuesta {
    fn igual(texto: String) -> Respuesta {
        Respuesta {
            de_otro: texto.clone(),
            buena: texto,
        }
    }
}

pub fn escapar(texto: &str) -> String {
    let texto = texto.replace('&', "&amp;").replace('<', "&lt;");
    texto.replace('>', "&gt;").replace('"', "&quot;")
}

/// La respuesta de un servicio: un XML escrito como texto dentro de otro.
fn soap(lugar: &str, servicio: &str, operacion: &str, adentro: &str) -> String {
    let adentro = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <SII:RESPUESTA xmlns:SII=\"http://www.sii.cl/XMLSchema\">{adentro}</SII:RESPUESTA>"
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n   <soapenv:Body>\n      \
         <ns1:{operacion}Response \
         soapenv:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\" \
         xmlns:ns1=\"http://{lugar}/DTEWS/{servicio}.jws\">\n         \
         <{operacion}Return xsi:type=\"xsd:string\">{}</{operacion}Return>\n      \
         </ns1:{operacion}Response>\n   </soapenv:Body>\n</soapenv:Envelope>\n",
        escapar(&adentro)
    )
}

fn inicio(campos: &str) -> String {
    format!("<SII:RESP_HDR>{campos}</SII:RESP_HDR>")
}

const ATENCION: &str = "<NUM_ATENCION>532 ( 2026/12/25 16:44:20)</NUM_ATENCION>";

pub fn semilla(estado: &mut Estado, lugar: &str) -> Respuesta {
    estado.cuenta += 1;
    let semilla = format!("{:012}", estado.cuenta * 7_919);
    estado.semillas.insert(semilla.clone(), Instant::now());
    let adentro = format!(
        "{}<SII:RESP_BODY><SEMILLA>{semilla}</SEMILLA></SII:RESP_BODY>",
        inicio("<ESTADO>00\n</ESTADO>")
    );
    Respuesta::igual(soap(lugar, "CrSeed", "getSeed", &adentro))
}

/// El token de esa semilla, una sola vez y dentro de su plazo.
pub fn token(estado: &mut Estado, lugar: &str, pedido: &str) -> Respuesta {
    let vida = estado.vida_semilla;
    let firmado = pedido.replace("&lt;", "<").replace("&gt;", ">");
    let semilla = entre(&firmado, "<Semilla>", "</Semilla>");
    let vigente = semilla
        .filter(|_| firmado.contains("<SignatureValue>"))
        .and_then(|semilla| estado.semillas.get_mut(semilla))
        .is_some_and(|dada| dada.elapsed() < vida);
    let adentro = if vigente {
        estado.cuenta += 1;
        let token = format!("FaLs0{}x9Kd", estado.cuenta);
        estado.tokens.insert(token.clone(), Instant::now());
        format!(
            "{}<SII:RESP_BODY><TOKEN>{token}</TOKEN></SII:RESP_BODY>",
            inicio("<ESTADO>00</ESTADO><GLOSA>Token Creado</GLOSA>")
        )
    } else {
        let semilla = semilla.unwrap_or_default();
        inicio(&format!(
            "<ESTADO>08</ESTADO><GLOSA>TIME-OUT DEL SEED {semilla}</GLOSA>"
        ))
    };
    Respuesta::igual(soap(lugar, "GetTokenFromSeed", "getToken", &adentro))
}

pub fn token_vigente(estado: &Estado, token: Option<&str>) -> bool {
    let dado = token.and_then(|token| estado.tokens.get(token));
    dado.is_some_and(|dado| dado.elapsed() < estado.vida_token)
}

/// `recibido` ya trae el RUT de quien envía y el de la empresa, según el formulario.
pub fn envio(
    rut_envia: &str,
    rut_empresa: &str,
    status: u32,
    track_id: Option<u64>,
    token: &str,
) -> Respuesta {
    let armar = |empresa: &str, track_id: Option<u64>| {
        let numero = track_id.map_or(String::new(), |n| format!("<TRACKID>{n}</TRACKID>\n"));
        let detalle = match status {
            5 => format!("<DETAIL>\n<ERROR>No autenticado: {token}</ERROR>\n</DETAIL>\n"),
            7 => "<DETAIL>\n<ERROR>LSX-00213: only 0 occurrences of particle</ERROR>\n</DETAIL>\n"
                .to_string(),
            _ => String::new(),
        };
        format!(
            "<?xml version=\"1.0\"?>\n<RECEPCIONDTE>\n<RUTSENDER>{rut_envia}</RUTSENDER>\n\
             <RUTCOMPANY>{empresa}</RUTCOMPANY>\n<FILE>envio.xml</FILE>\n\
             <TIMESTAMP>2026-12-25 18:51:44</TIMESTAMP>\n<STATUS>{status}</STATUS>\n\
             {numero}{detalle}</RECEPCIONDTE>\n"
        )
    };
    Respuesta {
        buena: armar(rut_empresa, track_id),
        de_otro: armar("99999999-9", track_id),
    }
}

pub fn estado_envio(estado: &Estado, lugar: &str, pedido: &str) -> Respuesta {
    let campo = |nombre| campo(pedido, nombre);
    let armar = |campos: &str, cuerpo: &str| {
        let adentro = format!("{}{cuerpo}", inicio(campos));
        soap(lugar, "QueryEstUp", "getEstUp", &adentro)
    };
    let token = campo("Token");
    if !token_vigente(estado, token.as_deref()) {
        return Respuesta::igual(armar(&token_malo(token), ""));
    }
    let numero = campo("TrackId").and_then(|numero| numero.parse::<u64>().ok());
    let rut = rut(pedido, "Rut", "Dv");
    let suyo = estado
        .recibidos
        .iter()
        .find(|r| r.track_id.is_some() && r.track_id == numero && r.emisor == rut);
    let Some(recibido) = suyo else {
        return Respuesta::igual(armar(
            "<ESTADO>-11</ESTADO><ERR_CODE>1</ERR_CODE><SQL_CODE/><SRV_CODE/>",
            ATENCION,
        ));
    };
    let numero = recibido.track_id.unwrap_or_default();
    let decir = |numero: u64, tipo: u32| {
        let simple = |codigo: &str, glosa: &str| {
            armar(
                &format!(
                    "<TRACKID>{numero}</TRACKID><ESTADO>{codigo}</ESTADO><GLOSA>{glosa}</GLOSA>\
                     {ATENCION}"
                ),
                "",
            )
        };
        let [informados, aceptados, rechazados, reparos] = match recibido.veredicto {
            Veredicto::MalEsquema => return simple("RSC", "Rechazado por Error en Schema"),
            Veredicto::MalaFirma => return simple("RFR", "Rechazado por Error en Firma"),
            Veredicto::MalaCaratula => return simple("RCT", "Rechazado por Error en Caratula"),
            Veredicto::NuncaTermina => return simple("PDR", "Envio en Proceso"),
            Veredicto::Codigo(codigo) => return simple(codigo, "Lo que se pidió"),
            Veredicto::Aceptado => [1, 1, 0, 0],
            Veredicto::Rechazado => [1, 0, 1, 0],
            Veredicto::ConReparos => [1, 0, 0, 1],
            Veredicto::Cuentas(cuentas) => cuentas,
        };
        armar(
            &format!(
                "<TRACKID>{numero}</TRACKID><ESTADO>EPR</ESTADO><GLOSA>Envio Procesado</GLOSA>\
                 {ATENCION}"
            ),
            &format!(
                "<SII:RESP_BODY><TIPO_DOCTO>{tipo}</TIPO_DOCTO>\
                 <INFORMADOS>{informados}</INFORMADOS><ACEPTADOS>{aceptados}</ACEPTADOS>\
                 <RECHAZADOS>{rechazados}</RECHAZADOS><REPAROS>{reparos}</REPAROS>\
                 </SII:RESP_BODY>"
            ),
        )
    };
    Respuesta {
        buena: decir(numero, recibido.tipo),
        de_otro: decir(numero + 1, recibido.tipo),
    }
}

/// Código, número y lo que significa.
const DOCUMENTO: [(&str, u32, &str); 12] = [
    (
        "DOK",
        0,
        "Documento Recibido por el SII. Datos Coinciden con los Registrados",
    ),
    (
        "DNK",
        1,
        "Documento Recibido por el SII pero Datos NO Coinciden con los registrados",
    ),
    ("FAU", 3, "Documento No Recibido por el SII"),
    ("FNA", 4, "Documento No Autorizado"),
    ("FAN", 5, "Documento Anulado"),
    (
        "EMP",
        6,
        "Empresa no autorizada a Emitir Documentos Tributarios Electrónicos",
    ),
    (
        "TMD",
        10,
        "Existe Nota de Debito que Modifica Texto Documento",
    ),
    (
        "TMC",
        11,
        "Existe Nota de Crédito que Modifica Textos Documento",
    ),
    (
        "MMD",
        12,
        "Existe Nota de Debito que Modifica Montos Documento",
    ),
    (
        "MMC",
        13,
        "Existe Nota de Crédito que Modifica Montos Documento",
    ),
    ("AND", 14, "Existe Nota de Debito que Anula Documento"),
    ("ANC", 15, "Existe Nota de Crédito que Anula Documento"),
];

fn token_malo(token: Option<String>) -> String {
    let token = token.unwrap_or_default();
    format!("<ESTADO>001</ESTADO><GLOSA>Token Inactivo {token}</GLOSA>")
}

/// Con «de otro» se consulta un folio más allá: esta respuesta no dice de qué documento es.
pub fn estado_documento(
    estado: &mut Estado,
    lugar: &str,
    pedido: &str,
    de_otro: bool,
) -> Respuesta {
    let armar = |campos: &str| soap(lugar, "QueryEstDte", "getEstDte", &inicio(campos));
    let token = campo(pedido, "Token");
    if !token_vigente(estado, token.as_deref()) {
        return Respuesta::igual(armar(&token_malo(token)));
    }
    let atrasado = estado.atraso > 0;
    estado.atraso = estado.atraso.saturating_sub(1);
    let folio: u32 = numero(pedido, "FolioDte");
    let codigo = |folio: u32| match estado.documento {
        Some(codigo) => codigo,
        None if atrasado => "FAU",
        None => buscar(&estado.recibidos, pedido, folio),
    };
    let decir = |codigo: &str| {
        let (_, error, glosa) = DOCUMENTO
            .into_iter()
            .find(|(uno, ..)| *uno == codigo)
            .unwrap_or((codigo, 99, "Error Interno"));
        armar(&format!(
            "<ESTADO>{codigo}</ESTADO><GLOSA_ESTADO>DTE</GLOSA_ESTADO><ERR_CODE>{error}</ERR_CODE>\
             <GLOSA_ERR>{glosa}</GLOSA_ERR>{ATENCION}"
        ))
    };
    let (buena, otra) = (codigo(folio), codigo(folio.saturating_add(1)));
    estado.preguntados.push(Preguntado {
        emisor: rut(pedido, "RutCompania", "DvCompania"),
        tipo: numero(pedido, "TipoDte"),
        folio,
        codigo: if de_otro { otra } else { buena },
        cuando: SystemTime::now(),
    });
    Respuesta {
        buena: decir(buena),
        de_otro: decir(otra),
    }
}

/// Un envío rechazado entero no deja nada: ni el folio.
fn buscar(recibidos: &[Recibido], pedido: &str, folio: u32) -> &'static str {
    use Veredicto::{MalEsquema, MalaCaratula, MalaFirma};
    let (emisor, tipo) = (
        rut(pedido, "RutCompania", "DvCompania"),
        numero(pedido, "TipoDte"),
    );
    let mut suyos = recibidos.iter().filter(|r| {
        (&r.emisor, r.tipo, r.folio) == (&emisor, tipo, folio)
            && r.track_id.is_some()
            && ![MalEsquema, MalaFirma, MalaCaratula].contains(&r.veredicto)
    });
    let Some(primero) = suyos.next() else {
        return "FAU";
    };
    let dia: String = primero.fecha.split('-').rev().collect();
    let calza = rut(pedido, "RutReceptor", "DvReceptor") == primero.receptor
        && campo(pedido, "FechaEmisionDte") == Some(dia)
        && campo(pedido, "MontoDte").as_ref() == Some(&primero.total);
    if calza { "DOK" } else { "DNK" }
}

pub fn entre<'a>(texto: &'a str, desde: &str, hasta: &str) -> Option<&'a str> {
    let (_, resto) = texto.split_once(desde)?;
    Some(resto.split_once(hasta)?.0)
}

/// Un parámetro de SOAP: `<Rut xsi:type="xsd:string">1</Rut>`.
fn campo(pedido: &str, nombre: &str) -> Option<String> {
    let resto = entre(pedido, &format!("<{nombre} "), &format!("</{nombre}>"))?;
    Some(resto.split_once('>')?.1.trim().to_string())
}

fn numero(pedido: &str, nombre: &str) -> u32 {
    campo(pedido, nombre)
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn rut(pedido: &str, cuerpo: &str, digito: &str) -> String {
    let dato = |nombre| campo(pedido, nombre).unwrap_or_default();
    format!("{}-{}", dato(cuerpo), dato(digito))
}
