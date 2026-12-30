//! Lee el XML de una respuesta. Es estricto: lo que no se entiende entero no se entiende.
//! Los textos se borran de la memoria al soltarlos: pueden traer el token o la semilla.
use getfactura_fiscal::Zeroizing;

/// Una respuesta tiene cinco o seis niveles.
const HONDO: usize = 12;

#[derive(Debug, Default)]
pub struct Nodo {
    /// Sin el prefijo.
    nombre: String,
    texto: Zeroizing<String>,
    hijos: Vec<Nodo>,
}

impl Nodo {
    /// El único hijo con ese nombre: repetido no se sabe cuál vale.
    pub fn hijo(&self, nombre: &str) -> Option<&Nodo> {
        let mut suyos = self.hijos.iter().filter(|hijo| hijo.nombre == nombre);
        suyos.next().filter(|_| suyos.next().is_none())
    }

    /// El texto de ese hijo, si no trae nada más adentro.
    pub fn dato(&self, nombre: &str) -> Option<&str> {
        self.hijo(nombre).and_then(Nodo::solo_texto)
    }

    /// Lo mismo, y lo quita.
    pub fn sacar(&mut self, nombre: &str) -> Option<Nodo> {
        self.hijo(nombre)?;
        let lugar = self.hijos.iter().position(|hijo| hijo.nombre == nombre)?;
        Some(self.hijos.remove(lugar))
    }

    pub fn solo_texto(&self) -> Option<&str> {
        self.hijos.is_empty().then(|| self.texto.trim())
    }

    pub fn hijos(&self) -> &[Nodo] {
        &self.hijos
    }

    pub fn nombre(&self) -> &str {
        &self.nombre
    }
}

/// UTF-8, o ISO-8859-1 si lo dice.
pub fn a_texto(bytes: &[u8]) -> Option<Zeroizing<String>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let largo = bytes.windows(2).position(|v| v == b"?>").unwrap_or(0);
    let declaracion = bytes[..largo].to_ascii_lowercase();
    let dice = |letras: &[u8]| declaracion.windows(letras.len()).any(|v| v == letras);
    if dice(b"iso-8859-1") {
        // Cada letra ocupa uno o dos bytes: con lugar de sobra no se copia al crecer.
        let mut texto = Zeroizing::new(String::with_capacity(bytes.len() * 2));
        texto.extend(bytes.iter().copied().map(char::from));
        Some(texto)
    } else if dice(b"encoding") && !dice(b"utf-8") {
        None
    } else {
        let texto = std::str::from_utf8(bytes).ok()?;
        Some(Zeroizing::new(texto.to_string()))
    }
}

/// El elemento de afuera. `None` si algo sobra, falta o no se conoce: comentarios, `CDATA`,
/// `DOCTYPE` o entidades propias.
pub fn leer(texto: &str) -> Option<Nodo> {
    let mut resto = texto.trim_start();
    if let Some(sigue) = resto.strip_prefix("<?xml ") {
        resto = sigue.split_once("?>")?.1.trim_start();
    }
    let raiz = elemento(&mut resto, HONDO)?;
    resto.trim().is_empty().then_some(raiz)
}

fn elemento(resto: &mut &str, hondo: usize) -> Option<Nodo> {
    let hondo = hondo.checked_sub(1)?;
    *resto = resto.strip_prefix('<')?;
    let completo = nombre(resto)?;
    let (_, corto) = completo.split_once(':').unwrap_or(("", completo));
    let mut nodo = Nodo {
        nombre: corto.to_string(),
        ..Nodo::default()
    };
    if atributos(resto)? {
        return Some(nodo);
    }
    loop {
        let corte = resto.find('<')?;
        let (texto, sigue) = resto.split_at(corte);
        *resto = sigue;
        let vacio = texto.bytes().all(|b| b.is_ascii_whitespace());
        if nodo.hijos.is_empty() && resto.starts_with("</") {
            nodo.texto = sin_escapar(texto)?;
        } else if !vacio {
            // Texto suelto entre los campos.
            return None;
        }
        if let Some(cierre) = resto.strip_prefix("</") {
            *resto = cierre
                .strip_prefix(completo)?
                .trim_start()
                .strip_prefix('>')?;
            return Some(nodo);
        }
        nodo.hijos.push(elemento(resto, hondo)?);
    }
}

fn nombre<'a>(resto: &mut &'a str) -> Option<&'a str> {
    let sigue = |c: char| c.is_alphanumeric() || "_-.:".contains(c);
    let largo = resto.find(|c| !sigue(c))?;
    let (nombre, otro) = resto.split_at(largo);
    let empieza = |c: char| c.is_alphabetic() || c == '_';
    *resto = otro;
    nombre.starts_with(empieza).then_some(nombre)
}

/// Los pasa de largo. `true` si el elemento se cierra ahí mismo.
fn atributos(resto: &mut &str) -> Option<bool> {
    loop {
        let sigue = resto.trim_start();
        if let Some(otro) = sigue.strip_prefix("/>") {
            *resto = otro;
            return Some(true);
        }
        if let Some(otro) = sigue.strip_prefix('>') {
            *resto = otro;
            return Some(false);
        }
        // Entre uno y otro va un espacio.
        if sigue.len() == resto.len() {
            return None;
        }
        *resto = sigue;
        nombre(resto)?;
        let valor = resto.trim_start().strip_prefix('=')?.trim_start();
        let comilla = valor.chars().next().filter(|c| "\"'".contains(*c))?;
        let (valor, otro) = valor[1..].split_once(comilla)?;
        if valor.contains('<') {
            return None;
        }
        *resto = otro;
    }
}

fn sin_escapar(texto: &str) -> Option<Zeroizing<String>> {
    let mut salida = Zeroizing::new(String::with_capacity(texto.len()));
    let mut resto = texto;
    while let Some((antes, despues)) = resto.split_once('&') {
        let (entidad, sigue) = despues.split_once(';')?;
        salida.push_str(antes);
        salida.push(match entidad {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let numero = entidad.strip_prefix('#')?;
                let (numero, base) = match numero.strip_prefix('x') {
                    Some(hexa) => (hexa, 16),
                    None => (numero, 10),
                };
                if numero.starts_with('+') {
                    return None;
                }
                char::from_u32(u32::from_str_radix(numero, base).ok()?)?
            }
        });
        resto = sigue;
    }
    salida.push_str(resto);
    let permitido = |c: char| !c.is_control() || "\t\r\n".contains(c);
    salida.chars().all(permitido).then_some(salida)
}
