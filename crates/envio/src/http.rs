//! Lo justo de HTTP, a mano: así se sabe si ya salió algo del cuerpo, y no hay redirecciones,
//! proxy, nombres ni TLS que apagar.
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use getfactura_fiscal::Zeroizing;

use crate::Destino;

/// Una respuesta buena tiene unos pocos miles de bytes.
const TOPE: usize = 1024 * 1024;

pub struct Pedido<'a> {
    pub ruta: &'a str,
    pub encabezados: &'a [(&'a str, &'a str)],
    pub cuerpo: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Falla {
    /// Si el equipo alcanzó a tomar algún byte del cuerpo: desde ahí, pudo haber llegado.
    pub salio: bool,
    pub motivo: Motivo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    NoConecto,
    SeCorto,
    /// Se acabó el plazo.
    NoContesto,
    /// Contestó otra cosa que 200. Una redirección cae aquí: no se sigue.
    Codigo(u16),
    NoSeEntiende,
}

/// Manda un `POST` y espera la respuesta entera. El plazo es para todo junto. Lo mandado y lo
/// recibido puede traer el token o la semilla: se borra de la memoria al soltarlo.
pub fn pedir(
    destino: Destino,
    pedido: &Pedido,
    plazo: Duration,
) -> Result<Zeroizing<Vec<u8>>, Falla> {
    let mut salio = false;
    conversar(destino, pedido, Instant::now() + plazo, &mut salio)
        .map_err(|motivo| Falla { salio, motivo })
}

fn conversar(
    destino: Destino,
    pedido: &Pedido,
    hasta: Instant,
    salio: &mut bool,
) -> Result<Zeroizing<Vec<u8>>, Motivo> {
    let mut conexion = TcpStream::connect_timeout(&destino.direccion(), queda(hasta)?)
        .map_err(|_| Motivo::NoConecto)?;
    let (lugar, largo) = (destino.to_string(), pedido.cuerpo.len().to_string());
    let fijos = [
        ("Host", &*lugar),
        ("Content-Length", &largo),
        ("Connection", "close"),
    ];
    let mut partes = vec!["POST ", pedido.ruta, " HTTP/1.0\r\n"];
    for (nombre, valor) in fijos.iter().chain(pedido.encabezados) {
        partes.extend([*nombre, ": ", *valor, "\r\n"]);
    }
    partes.push("\r\n");
    let inicio = Zeroizing::new(partes.concat());
    escribir(&mut conexion, inicio.as_bytes(), hasta, &mut false)?;
    escribir(&mut conexion, pedido.cuerpo, hasta, salio)?;
    leer(&mut conexion, hasta)
}

fn queda(hasta: Instant) -> Result<Duration, Motivo> {
    let queda = hasta.saturating_duration_since(Instant::now());
    (!queda.is_zero())
        .then_some(queda)
        .ok_or(Motivo::NoContesto)
}

fn al_fallar(error: &std::io::Error) -> Motivo {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Motivo::NoContesto,
        _ => Motivo::SeCorto,
    }
}

fn escribir(
    conexion: &mut TcpStream,
    mut bytes: &[u8],
    hasta: Instant,
    salio: &mut bool,
) -> Result<(), Motivo> {
    while !bytes.is_empty() {
        let plazo = conexion.set_write_timeout(Some(queda(hasta)?));
        plazo.map_err(|error| al_fallar(&error))?;
        match conexion.write(bytes) {
            Ok(0) => return Err(Motivo::SeCorto),
            Ok(cuantos) => {
                *salio = true;
                bytes = &bytes[cuantos..];
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(al_fallar(&error)),
        }
    }
    Ok(())
}

/// Hasta el largo que anuncia, o hasta que cierren si no lo dice.
fn leer(conexion: &mut TcpStream, hasta: Instant) -> Result<Zeroizing<Vec<u8>>, Motivo> {
    // Con lugar para una respuesta normal: al crecer se copia, y lo viejo no se borra.
    let mut leido = Zeroizing::new(Vec::with_capacity(64 * 1024));
    let mut parte = Zeroizing::new([0; 8192]);
    let mut inicio: Option<(usize, Option<usize>)> = None;
    loop {
        if inicio.is_none()
            && let Some(fin) = leido.windows(4).position(|v| v == b"\r\n\r\n")
        {
            inicio = Some((fin + 4, revisar_inicio(&leido[..fin])?));
        }
        if let Some((cuerpo, Some(largo))) = inicio
            && leido.len() >= cuerpo + largo
        {
            // De más tampoco se entiende.
            return (leido.len() == cuerpo + largo)
                .then(|| Zeroizing::new(leido.split_off(cuerpo)))
                .ok_or(Motivo::NoSeEntiende);
        }
        let plazo = conexion.set_read_timeout(Some(queda(hasta)?));
        plazo.map_err(|error| al_fallar(&error))?;
        match conexion.read(&mut *parte) {
            Ok(0) => {
                return match inicio {
                    Some((cuerpo, None)) => Ok(Zeroizing::new(leido.split_off(cuerpo))),
                    _ => Err(Motivo::SeCorto),
                };
            }
            Ok(cuantos) => leido.extend_from_slice(&parte[..cuantos]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(al_fallar(&error)),
        }
        if leido.len() > TOPE {
            return Err(Motivo::NoSeEntiende);
        }
    }
}

/// El largo que anuncia, si lo dice. Exige 200, y el cuerpo tal cual, sin trozos ni comprimir.
fn revisar_inicio(inicio: &[u8]) -> Result<Option<usize>, Motivo> {
    let entendido = || {
        let mut lineas = std::str::from_utf8(inicio).ok()?.split("\r\n");
        let (version, resto) = lineas.next()?.split_once(' ')?;
        let codigo = resto.get(..3)?.parse::<u16>().ok()?;
        if !["HTTP/1.0", "HTTP/1.1"].contains(&version)
            || !matches!(resto.get(3..4), None | Some(" "))
        {
            return None;
        }
        let mut largo = None;
        for linea in lineas {
            let (nombre, valor) = linea.split_once(':')?;
            // Pegado a los dos puntos, y sin nada raro.
            let letra = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
            if nombre.is_empty() || !nombre.bytes().all(letra) {
                return None;
            }
            let (nombre, valor) = (nombre.to_ascii_lowercase(), valor.trim());
            match &*nombre {
                "content-length"
                    if largo.is_none() && valor.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    largo = Some(valor.parse().ok()?);
                }
                "content-length" | "transfer-encoding" | "content-encoding" => return None,
                _ => {}
            }
        }
        Some((codigo, largo))
    };
    match entendido() {
        // Enorme antes de leerlo.
        Some((200, Some(largo))) if largo > TOPE => Err(Motivo::NoSeEntiende),
        Some((200, largo)) => Ok(largo),
        Some((codigo, _)) => Err(Motivo::Codigo(codigo)),
        None => Err(Motivo::NoSeEntiende),
    }
}
