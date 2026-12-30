use base64::{Engine, engine::general_purpose::STANDARD};

/// Las cinco entidades que nombra el SII.
pub(crate) fn escapar(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for letra in texto.chars() {
        match letra {
            '&' => salida.push_str("&amp;"),
            '<' => salida.push_str("&lt;"),
            '>' => salida.push_str("&gt;"),
            '"' => salida.push_str("&quot;"),
            '\'' => salida.push_str("&apos;"),
            _ => salida.push(letra),
        }
    }
    salida
}

/// Al revés de `escapar`.
pub(crate) fn sin_escapar(texto: &str) -> String {
    // `&amp;` va al final, o `&amp;lt;` terminaría en `<`.
    texto
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// `None` si una letra no existe en ISO-8859-1.
pub(crate) fn a_latin1(texto: &str) -> Option<Vec<u8>> {
    texto
        .chars()
        .map(|letra| u8::try_from(u32::from(letra)).ok())
        .collect()
}

pub(crate) fn desde_latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// Lo que hay dentro de la primera `<etiqueta>`, sin atributos.
pub(crate) fn dentro<'a>(xml: &'a str, etiqueta: &str) -> Option<&'a str> {
    let (_, resto) = xml.split_once(&format!("<{etiqueta}>"))?;
    let (dentro, _) = resto.split_once(&format!("</{etiqueta}>"))?;
    Some(dentro)
}

pub fn a_base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn desde_base64(texto: &str) -> Option<Vec<u8>> {
    STANDARD.decode(texto).ok()
}
