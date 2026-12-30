//! Lo que dice una celda. Cada error completa la frase «Fila 7, precio: …».

use rust_decimal::Decimal;
use time::{Date, Month};

const NUMERO: &str = "escribe 1500 o 1,5.";

/// Los de Excel y LibreOffice, en español y en inglés, sin `¡` ni `¿`.
const ERRORES: &[&str] = &[
    "#N/A",
    "#N/D",
    "#REF!",
    "#VALOR!",
    "#VALUE!",
    "#DIV/0!",
    "#NOMBRE?",
    "#NAME?",
    "#NUM!",
    "#NULO!",
    "#NULL!",
    "#DERRAME!",
    "#DESBORDAMIENTO!",
    "#SPILL!",
    "#CALC!",
    "#CAMPO!",
    "#FIELD!",
    "#BLOQUEADO!",
    "#BLOCKED!",
    "#DESCONOCIDO!",
    "#UNKNOWN!",
    "#CONECTAR!",
    "#CONNECT!",
    "#EXTERNO!",
    "#EXTERNAL!",
    "#OCUPADO!",
    "#BUSY!",
    "#PYTHON!",
    "#ERROR!",
    "#OBTENIENDO_DATOS",
    "#GETTING_DATA",
];

pub(super) fn es_error_de_planilla(celda: &str) -> bool {
    let son_digitos = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let columna_angosta = celda.len() >= 3 && celda.bytes().all(|b| b == b'#');
    columna_angosta
        || celda.strip_prefix("Err:").is_some_and(son_digitos)
        || celda.starts_with('#') && ERRORES.contains(&celda.replace(['¡', '¿'], "").as_str())
}

/// Para comparar sin mirar mayúsculas ni tildes.
pub(super) fn sin_tildes(texto: &str) -> String {
    texto
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36F}').contains(c))
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            otra => otra,
        })
        .collect()
}

/// El punto es siempre miles y la coma, decimales. Lo que se puede leer de dos formas es error.
pub(super) fn leer_numero(celda: &str) -> Result<Decimal, String> {
    let texto = celda.strip_prefix('$').unwrap_or(celda).trim_start();
    let (entero, decimales) = match texto.split_once(',') {
        Some((entero, decimales)) => (entero, Some(decimales)),
        None => (texto, None),
    };
    let son_digitos = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let mut grupos = entero.split('.');
    let primero = grupos.next().unwrap_or_default();
    let con_puntos = primero.len() < entero.len();
    let bien = son_digitos(primero)
        && (primero == "0" && !con_puntos || !primero.starts_with('0'))
        && (!con_puntos || primero.len() <= 3)
        && grupos.all(|grupo| grupo.len() == 3 && son_digitos(grupo))
        && decimales.is_none_or(son_digitos);
    if !bien {
        return Err(NUMERO.into());
    }
    let entero = entero.replace('.', "");
    let Some(decimales) = decimales else {
        return entero.parse().map_err(|_| NUMERO.into());
    };
    if decimales.len() == 3 && entero != "0" {
        return Err(format!(
            "no se sabe si es con decimales o de miles. Si es {entero} coma {decimales}, escribe \
             {entero},{decimales}0. Si es de miles, escribe {entero}{decimales}."
        ));
    }
    Decimal::from_str_exact(&format!("{entero}.{decimales}")).map_err(|_| NUMERO.into())
}

/// `2026-12-24`, o día primero: `24-12-2026` y `24/12/2026`.
pub(super) fn leer_fecha(celda: &str) -> Option<Date> {
    let separador = if celda.contains('/') { '/' } else { '-' };
    let partes: Vec<&str> = celda.split(separador).collect();
    let largos: Vec<usize> = partes.iter().map(|parte| parte.len()).collect();
    let (año, mes, dia) = match (&partes[..], &largos[..]) {
        ([año, mes, dia], [4, 2, 2]) if separador == '-' => (año, mes, dia),
        ([dia, mes, año], [1 | 2, 1 | 2, 4]) => (año, mes, dia),
        _ => return None,
    };
    if !partes.concat().bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mes = Month::try_from(mes.parse::<u8>().ok()?).ok()?;
    Date::from_calendar_date(año.parse().ok()?, mes, dia.parse().ok()?).ok()
}

/// `1,23E+13`: Excel ya perdió las últimas cifras.
pub(super) fn es_numero_cortado(celda: &str) -> bool {
    celda
        .to_ascii_uppercase()
        .split_once("E+")
        .is_some_and(|(antes, despues)| {
            let de_numero = |b: u8| b.is_ascii_digit() || b == b',' || b == b'.';
            !antes.is_empty()
                && antes.bytes().all(de_numero)
                && !despues.is_empty()
                && despues.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Lo que queda de un nombre sin lo que casi no se ve: mayúsculas, espacios, guiones y ceros a la
/// izquierda de cada número. Un guion entre dos cifras sí se ve, y queda uno solo. Las tildes quedan todas escritas aparte de su letra.
pub(super) fn a_la_vista(nombre: &str) -> String {
    let mut visto = String::with_capacity(nombre.len());
    let mut letras = nombre.chars().flat_map(char::to_lowercase).peekable();
    let (mut antes, mut ultima, mut hubo_guion) = (' ', ' ', false);
    while let Some(letra) = letras.next() {
        let sigue_el_numero = letras.peek().is_some_and(char::is_ascii_digit);
        let cero_de_mas = letra == '0' && !antes.is_ascii_digit() && sigue_el_numero;
        // Un cero que se quita no empieza el número.
        if !cero_de_mas {
            antes = letra;
        }
        let guion = matches!(
            letra,
            '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}'
        );
        // El que une emojis tampoco se ve.
        if cero_de_mas || guion || letra.is_whitespace() || letra == '\u{200D}' {
            hubo_guion |= guion;
            continue;
        }
        if hubo_guion && ultima.is_ascii_digit() && letra.is_ascii_digit() {
            visto.push('-');
        }
        (ultima, hubo_guion) = (letra, false);
        let (letra, tilde) = separar_tilde(letra);
        visto.push(letra);
        visto.extend(tilde);
    }
    visto
}

pub(super) fn quitar_tildes(visto: &str) -> String {
    visto.replace(|c| ('\u{300}'..='\u{36F}').contains(&c), "")
}

/// Las del español y sus vecinos. Ya en minúscula.
fn separar_tilde(letra: char) -> (char, Option<char>) {
    const JUNTAS: &[(&str, &str, char)] = &[
        ("àèìòù", "aeiou", '\u{300}'),
        ("áéíóúý", "aeiouy", '\u{301}'),
        ("âêîôû", "aeiou", '\u{302}'),
        ("ãñõ", "ano", '\u{303}'),
        ("äëïöüÿ", "aeiouy", '\u{308}'),
        ("å", "a", '\u{30A}'),
        ("ç", "c", '\u{327}'),
    ];
    for (juntas, solas, tilde) in JUNTAS {
        let mut pares = juntas.chars().zip(solas.chars());
        if let Some((_, sola)) = pares.find(|(junta, _)| *junta == letra) {
            return (sola, Some(*tilde));
        }
    }
    (letra, None)
}
