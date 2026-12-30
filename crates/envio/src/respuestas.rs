//! Qué dijo el servidor. Contrato, sección 4. Lo que no se entiende, falta o es de otro no cuenta:
//! es un `NoCuenta`, y no cambia nada.
use std::fmt;

use getfactura_fiscal::Zeroizing;

use crate::xml::{self, Nodo};

/// Lo que respondió, para guardarlo: solo los campos que se conocen, sin semilla ni token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dicho(String);

impl Dicho {
    pub fn texto(&self) -> &str {
        &self.0
    }
}

/// Por qué una respuesta no se toma en cuenta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoCuenta {
    /// Rota, vacía, en otra codificación o con otra forma.
    NoSeEntiende,
    /// De otro envío, documento, persona o empresa.
    DeOtro,
    /// Hay que pedir otro token.
    TokenMalo(Dicho),
    /// Dice que falló, o trae un código que no está en los manuales.
    Error(Dicho),
}

/// El número que firma la persona para pedir el token. Dura 2 minutos.
pub struct Semilla(Zeroizing<String>);

/// Con esto se envía y se pregunta. Guarda también la semilla, para taparla si la repiten.
///
/// Al soltarlo se borra de la memoria, igual que los pedidos y respuestas que lo llevaron. No
/// alcanza a lo que ya tomó el sistema (la conexión, el disco de intercambio), a una respuesta
/// tan grande que hubo que copiarla, ni a un volcado hecho mientras se usa.
pub struct Token {
    token: Zeroizing<String>,
    semilla: Semilla,
}

impl fmt::Debug for Semilla {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Semilla(..)")
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

impl Semilla {
    /// Para firmarla, y nada más.
    pub fn secreto(&self) -> &str {
        &self.0
    }
}

impl Token {
    /// Para la cookie o la pregunta, y nada más.
    pub fn secreto(&self) -> &str {
        &self.token
    }

    fn tapar(&self, texto: &str) -> String {
        tapar(texto, &[&self.token, &self.semilla.0])
    }
}

/// Se compara solo con letras y números, sin mirar mayúsculas: partido, con espacios o en
/// minúsculas también se tapa. Los secretos no tienen otra cosa.
fn tapar(texto: &str, secretos: &[&str]) -> String {
    let mut salida = String::new();
    let mut resto = texto;
    while let Some(letra) = resto.chars().next() {
        let largo = secretos
            .iter()
            .find_map(|secreto| empieza_con(resto, secreto));
        if let Some(largo) = largo {
            salida += "[tapado]";
            resto = &resto[largo..];
        } else {
            salida.push(letra);
            resto = &resto[letra.len_utf8()..];
        }
    }
    tapar_ajenos(&salida)
}

/// Lo que sigue a `TOKEN=`, hasta un espacio o un `;`: el token de otro no se conoce. Queda siempre
/// `TOKEN=[tapado]`, aunque no lo siga nada, porque el almacén no acepta otra cosa.
fn tapar_ajenos(texto: &str) -> String {
    let mut salida = String::new();
    let mut resto = texto;
    while let Some(letra) = resto.chars().next() {
        if let Some(valor) = tras_token(resto) {
            salida += &resto[..5];
            salida += "=[tapado]";
            let fin = valor.find(|c: char| c.is_whitespace() || c == ';');
            resto = &valor[fin.unwrap_or(valor.len())..];
        } else {
            salida.push(letra);
            resto = &resto[letra.len_utf8()..];
        }
    }
    salida
}

/// Si el texto parte con `TOKEN=`, sin mirar mayúsculas ni espacios, lo que viene después.
fn tras_token(texto: &str) -> Option<&str> {
    let (nombre, sigue) = texto.split_at_checked(5)?;
    if !nombre.eq_ignore_ascii_case("TOKEN") {
        return None;
    }
    Some(sigue.trim_start().strip_prefix('=')?.trim_start())
}

/// Hasta dónde llega el secreto, si el texto parte con él.
fn empieza_con(texto: &str, secreto: &str) -> Option<usize> {
    if !texto.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let mut falta = secreto.bytes();
    let mut esperada = falta.next()?;
    for (lugar, letra) in texto
        .char_indices()
        .filter(|(_, c)| c.is_ascii_alphanumeric())
    {
        if !letra.eq_ignore_ascii_case(&char::from(esperada)) {
            return None;
        }
        match falta.next() {
            Some(otra) => esperada = otra,
            None => return Some(lugar + 1),
        }
    }
    None
}

/// Qué pasó con un envío.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Envio {
    Recibido {
        track_id: u64,
    },
    /// Dijo claramente que no: el `STATUS` es 1, 2, 6, 7 u 8.
    NoRecibido {
        status: u32,
    },
    /// Contestó, y no se sabe si lo tiene.
    SinSaber {
        status: u32,
    },
}

/// Cómo va un envío que tiene `TRACKID`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEnvio {
    EnProceso,
    /// Rechazaron el sobre, no el documento.
    SobreRechazado,
    Aceptado,
    ConReparos,
    Rechazado,
    /// Lo procesó, y las cuentas no dicen qué pasó con el documento.
    CuentasRaras,
}

/// Lo que contesta al preguntar por un documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDocumento {
    /// `DOK` o una de sus notas: lo tiene. No dice si lo aceptó.
    Llego,
    /// `FAU`: no lo tiene, por ahora.
    NoLlego,
    /// `DNK`: tiene uno con ese folio, y no es igual.
    NoCalza,
    /// `FAN`: ese folio está anulado.
    Anulado,
    /// `FNA` o `EMP`: no autorizan el documento o la empresa.
    Detenido,
}

type Leido<T> = Result<(T, Dicho), NoCuenta>;

pub fn semilla(respuesta: &[u8]) -> Result<Semilla, NoCuenta> {
    let (inicio, raiz) = servicio(respuesta, "getSeed")?;
    if inicio.dato("ESTADO") != Some("00") {
        return Err(NoCuenta::Error(dicho(&[&inicio], tapar_ajenos)));
    }
    // El manual la nombra de las dos formas.
    let cuerpo = raiz.hijo("RESP_BODY");
    let numero = cuerpo.and_then(|cuerpo| cuerpo.dato("SEMILLA").or(cuerpo.dato("SEED")));
    numero
        .filter(|n| (6..=30).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        .map(|numero| Semilla(Zeroizing::new(numero.to_string())))
        .ok_or(NoCuenta::NoSeEntiende)
}

pub fn token(respuesta: &[u8], semilla: Semilla) -> Result<Token, NoCuenta> {
    let (inicio, raiz) = servicio(respuesta, "getToken")?;
    if inicio.dato("ESTADO") != Some("00") {
        let tapar = |texto: &str| tapar(texto, &[&semilla.0]);
        return Err(NoCuenta::Error(dicho(&[&inicio], tapar)));
    }
    let token = raiz
        .hijo("RESP_BODY")
        .and_then(|cuerpo| cuerpo.dato("TOKEN"));
    // Va en un encabezado y en un XML: solo letras y números, como dice el manual.
    token
        .filter(|t| (8..=40).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(|token| Token {
            token: Zeroizing::new(token.to_string()),
            semilla,
        })
        .ok_or(NoCuenta::NoSeEntiende)
}

pub fn envio(respuesta: &[u8], rut_envia: &str, rut_empresa: &str, token: &Token) -> Leido<Envio> {
    let texto = xml::a_texto(respuesta).ok_or(NoCuenta::NoSeEntiende)?;
    let raiz = xml::leer(&texto)
        .filter(|raiz| raiz.nombre() == "RECEPCIONDTE")
        .ok_or(NoCuenta::NoSeEntiende)?;
    let (Some(envia), Some(empresa), Some(status)) = (
        raiz.dato("RUTSENDER"),
        raiz.dato("RUTCOMPANY"),
        raiz.dato("STATUS").and_then(|status| numero(status, 3)),
    ) else {
        return Err(NoCuenta::NoSeEntiende);
    };
    if !mismo_rut(envia, rut_envia) || !mismo_rut(empresa, rut_empresa) {
        return Err(NoCuenta::DeOtro);
    }
    let status = u32::try_from(status).unwrap_or(u32::MAX);
    let track_id = raiz.dato("TRACKID").and_then(track_id);
    let que = match (status, track_id) {
        (0, Some(track_id)) => Envio::Recibido { track_id },
        // Si nombra un número de envío, donde sea, «no» no es tan claro.
        (1 | 2 | 6 | 7 | 8, None) if !texto.to_ascii_lowercase().contains("trackid") => {
            Envio::NoRecibido { status }
        }
        _ => Envio::SinSaber { status },
    };
    let detalle = raiz.hijo("DETAIL");
    let mut partes = vec![&raiz];
    partes.extend(detalle);
    Ok((que, dicho(&partes, |texto| token.tapar(texto))))
}

/// `numero` es el `TRACKID` por el que se preguntó, y `tipo` el del documento que iba adentro.
pub fn estado_envio(respuesta: &[u8], numero: u64, tipo: u32, token: &Token) -> Leido<EstadoEnvio> {
    let (inicio, raiz) = servicio(respuesta, "getEstUp")?;
    let codigo = inicio.dato("ESTADO").ok_or(NoCuenta::NoSeEntiende)?;
    let cuerpo = raiz.hijo("RESP_BODY");
    let mut partes = vec![&inicio];
    partes.extend(cuerpo);
    let dicho = dicho(&partes, |texto| token.tapar(texto));
    let que = match codigo {
        "SOK" | "CRT" | "FOK" | "PDR" => EstadoEnvio::EnProceso,
        "RSC" | "RFR" | "RCT" => EstadoEnvio::SobreRechazado,
        "EPR" => EstadoEnvio::CuentasRaras,
        otro => return Err(error(otro, dicho)),
    };
    let de_quien = inicio.dato("TRACKID").ok_or(NoCuenta::NoSeEntiende)?;
    if track_id(de_quien) != Some(numero) {
        return Err(NoCuenta::DeOtro);
    }
    if que != EstadoEnvio::CuentasRaras {
        return Ok((que, dicho));
    }
    let cuenta = |nombre| {
        let dato = cuerpo.and_then(|cuerpo| cuerpo.dato(nombre));
        dato.and_then(|dato| self::numero(dato, 9))
            .ok_or(NoCuenta::NoSeEntiende)
    };
    if cuenta("TIPO_DOCTO")? != u64::from(tipo) {
        return Err(NoCuenta::DeOtro);
    }
    let informados = cuenta("INFORMADOS")?;
    let que = match (
        informados,
        cuenta("ACEPTADOS")?,
        cuenta("RECHAZADOS")?,
        cuenta("REPAROS")?,
    ) {
        (1, 1, 0, 0) => EstadoEnvio::Aceptado,
        (1, 0, 1, 0) => EstadoEnvio::Rechazado,
        (1, 0, 0, 1) => EstadoEnvio::ConReparos,
        _ => EstadoEnvio::CuentasRaras,
    };
    Ok((que, dicho))
}

/// Esta respuesta no dice de qué documento es: el manual no trae folio ni RUT. Lo que sí se puede
/// revisar es que el código y su número digan lo mismo.
pub fn estado_documento(respuesta: &[u8], token: &Token) -> Leido<EstadoDocumento> {
    let (inicio, _) = servicio(respuesta, "getEstDte")?;
    let codigo = inicio.dato("ESTADO").ok_or(NoCuenta::NoSeEntiende)?;
    let dicho = dicho(&[&inicio], |texto| token.tapar(texto));
    let (que, esperado) = match codigo {
        "DOK" => (EstadoDocumento::Llego, 0),
        "TMD" => (EstadoDocumento::Llego, 10),
        "TMC" => (EstadoDocumento::Llego, 11),
        "MMD" => (EstadoDocumento::Llego, 12),
        "MMC" => (EstadoDocumento::Llego, 13),
        "AND" => (EstadoDocumento::Llego, 14),
        "ANC" => (EstadoDocumento::Llego, 15),
        "DNK" => (EstadoDocumento::NoCalza, 1),
        "FAU" => (EstadoDocumento::NoLlego, 3),
        "FNA" => (EstadoDocumento::Detenido, 4),
        "FAN" => (EstadoDocumento::Anulado, 5),
        "EMP" => (EstadoDocumento::Detenido, 6),
        otro => return Err(error(otro, dicho)),
    };
    if inicio.dato("ERR_CODE").and_then(|codigo| numero(codigo, 3)) != Some(esperado) {
        return Err(NoCuenta::NoSeEntiende);
    }
    Ok((que, dicho))
}

fn error(codigo: &str, dicho: Dicho) -> NoCuenta {
    match codigo {
        "001" | "002" | "003" => NoCuenta::TokenMalo(dicho),
        _ => NoCuenta::Error(dicho),
    }
}

/// `RESP_HDR` y la respuesta entera, que viene como texto dentro de SOAP.
fn servicio(respuesta: &[u8], operacion: &str) -> Result<(Nodo, Nodo), NoCuenta> {
    let leer = || {
        let sobre = xml::leer(&xml::a_texto(respuesta)?)?;
        let hecho = (sobre.nombre() == "Envelope").then_some(sobre)?;
        let texto = hecho
            .hijo("Body")?
            .hijo(&format!("{operacion}Response"))?
            .dato(&format!("{operacion}Return"))?;
        let mut raiz = xml::leer(texto)?;
        let inicio = raiz.sacar("RESP_HDR")?;
        (raiz.nombre() == "RESPUESTA").then_some((inicio, raiz))
    };
    leer().ok_or(NoCuenta::NoSeEntiende)
}

fn numero(texto: &str, cifras: usize) -> Option<u64> {
    let bien = (1..=cifras).contains(&texto.len()) && texto.bytes().all(|b| b.is_ascii_digit());
    bien.then(|| texto.parse().ok())?
}

/// El manual dice hasta 10 cifras; con más se acepta igual, para no perder un envío que sí llegó.
fn track_id(texto: &str) -> Option<u64> {
    numero(texto, 18).filter(|numero| *numero > 0)
}

/// Un ejemplo del manual trae ceros adelante.
fn mismo_rut(uno: &str, otro: &str) -> bool {
    let limpio = |rut: &str| rut.trim_start_matches('0').to_ascii_uppercase();
    limpio(uno) == limpio(otro)
}

/// Los que nombran los manuales. Lo demás no se guarda.
const CAMPOS: [&str; 18] = [
    "STATUS",
    "TRACKID",
    "TIMESTAMP",
    "ERROR",
    "ESTADO",
    "GLOSA",
    "GLOSA_ESTADO",
    "ERR_CODE",
    "GLOSA_ERR",
    "SQL_CODE",
    "SRV_CODE",
    "NUM_ATENCION",
    "TIPO_DOCTO",
    "INFORMADOS",
    "ACEPTADOS",
    "RECHAZADOS",
    "REPAROS",
    "FILE",
];

fn dicho(partes: &[&Nodo], tapar: impl Fn(&str) -> String) -> Dicho {
    let campos = partes
        .iter()
        .flat_map(|parte| parte.hijos())
        .filter_map(|hijo| {
            let valor = hijo.solo_texto().filter(|valor| !valor.is_empty())?;
            // Se tapa antes de cortar: medio secreto también lo es.
            let valor: Vec<String> = tapar(valor).split_whitespace().map(String::from).collect();
            let valor: String = valor.join(" ").chars().take(300).collect();
            // El corte pudo partir un «[tapado]».
            let valor = tapar_ajenos(&valor);
            CAMPOS
                .contains(&hijo.nombre())
                .then(|| format!("{}: {valor}", hijo.nombre()))
        });
    Dicho(campos.take(30).collect::<Vec<_>>().join("\n"))
}
