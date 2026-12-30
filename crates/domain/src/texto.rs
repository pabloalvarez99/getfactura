/// Quita los espacios de los extremos y revisa largo y caracteres.
/// El error completa la frase «el giro …».
pub(crate) fn limpiar_texto(texto: &str, maximo: usize) -> Result<String, String> {
    limpiar(texto, maximo, |c| c.is_control())
}

/// Igual que `limpiar_texto`, pero acepta saltos de línea.
pub(crate) fn limpiar_notas(texto: &str, maximo: usize) -> Result<String, String> {
    limpiar(texto, maximo, |c| c.is_control() && c != '\n')
}

fn limpiar(texto: &str, maximo: usize, prohibido: fn(char) -> bool) -> Result<String, String> {
    let limpio = quitar_invisibles(texto);
    if limpio.contains(prohibido) {
        return Err("tiene caracteres que no se permiten".to_string());
    }
    if limpio.chars().count() > maximo {
        return Err(format!("puede tener hasta {maximo} caracteres"));
    }
    Ok(limpio)
}

/// Une emojis: es el único carácter de formato que se conserva.
const UNION: char = '\u{200D}';

/// Categoría `Cf` de Unicode 16.0 (caracteres de formato), sin `UNION`.
const INVISIBLES: &[(char, char)] = &[
    ('\u{AD}', '\u{AD}'),
    ('\u{600}', '\u{605}'),
    ('\u{61C}', '\u{61C}'),
    ('\u{6DD}', '\u{6DD}'),
    ('\u{70F}', '\u{70F}'),
    ('\u{890}', '\u{891}'),
    ('\u{8E2}', '\u{8E2}'),
    ('\u{180E}', '\u{180E}'),
    ('\u{200B}', '\u{200C}'),
    ('\u{200E}', '\u{200F}'),
    ('\u{202A}', '\u{202E}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206F}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFF9}', '\u{FFFB}'),
    ('\u{110BD}', '\u{110BD}'),
    ('\u{110CD}', '\u{110CD}'),
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    ('\u{E0001}', '\u{E0001}'),
    ('\u{E0020}', '\u{E007F}'),
];

/// Quita los caracteres invisibles y los espacios de los extremos.
/// Si solo quedan uniones y espacios, el texto está vacío.
pub(crate) fn quitar_invisibles(texto: &str) -> String {
    let es_invisible = |c: char| INVISIBLES.iter().any(|&(de, a)| (de..=a).contains(&c));
    let visible = texto.replace(es_invisible, "");
    if visible.chars().all(|c| c == UNION || c.is_whitespace()) {
        return String::new();
    }
    visible.trim().to_string()
}

/// Para empezar una frase: «la comuna» → «La comuna».
pub(crate) fn con_mayuscula(texto: &str) -> String {
    let mut letras = texto.chars();
    match letras.next() {
        Some(primera) => primera.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}
