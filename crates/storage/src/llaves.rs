//! Las llaves privadas se guardan cifradas. Contrato fiscal, sección 5.

use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use zeroize::Zeroizing;

use crate::ErrorAlmacen;
use crate::archivo::{
    al_azar, borrar, con_sufijo, crear_archivo, llenar_al_azar, poner_nuevo, preparar_ruta,
    sincronizar_carpeta, solo_del_dueno,
};

const LARGO_NONCE: usize = 12;

/// La llave maestra de una base de prueba: abre las demás. Se borra de la memoria al soltarla. Va
/// en una caja: al pasar de mano se copia el puntero y no la llave.
pub struct Llave(Box<Zeroizing<[u8; 32]>>);

impl fmt::Debug for Llave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Llave(..)")
    }
}

impl Llave {
    /// `escribir` la pone directo en su lugar final, y dice si había una. 32 ceros no son una
    /// llave: es lo que queda si quien dijo que la puso no la puso.
    pub fn desde(
        escribir: impl FnOnce(&mut [u8; 32]) -> Result<bool, ErrorAlmacen>,
    ) -> Result<Option<Llave>, ErrorAlmacen> {
        let mut llave = Llave(Box::new(Zeroizing::new([0; 32])));
        if !escribir(&mut llave.0)? {
            return Ok(None);
        }
        if llave.secreto() == &[0; 32] {
            return Err(no_se_guardo_bien());
        }
        Ok(Some(llave))
    }

    /// Para guardarla en su lugar, y en ningún otro.
    pub fn secreto(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Dónde se guarda la llave maestra. La pone quien abre la base.
pub trait Llavero: Send + Sync {
    /// `None` solo si no hay ninguna: una dañada es un error.
    fn leer(&self) -> Result<Option<Llave>, ErrorAlmacen>;
    /// Nunca pisa una que ya está.
    fn guardar(&self, llave: &Llave) -> Result<(), ErrorAlmacen>;
}

/// El llavero de Linux: un archivo al lado de la base, solo del dueño.
#[derive(Debug)]
pub struct ArchivoDeLlave(PathBuf);

impl ArchivoDeLlave {
    pub fn junto_a(base: &Path) -> Result<ArchivoDeLlave, ErrorAlmacen> {
        Ok(ArchivoDeLlave(con_sufijo(&preparar_ruta(base)?, LLAVE)))
    }
}

pub(crate) const LLAVE: &str = ".llave";

impl Llavero for ArchivoDeLlave {
    fn leer(&self) -> Result<Option<Llave>, ErrorAlmacen> {
        let mut archivo = match File::open(&self.0) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            abierto => abierto?,
        };
        solo_del_dueno(&self.0)?;
        if archivo.metadata()?.len() != 32 {
            return Err(ErrorAlmacen::LlaveNoSirve(
                "La llave de tus documentos de prueba está dañada. Recupera el archivo original, \
                 que termina en «.llave», o muévelo a otra carpeta para que se cree otro.",
            ));
        }
        Llave::desde(|llave| {
            archivo.read_exact(llave)?;
            Ok(true)
        })
    }

    fn guardar(&self, llave: &Llave) -> Result<(), ErrorAlmacen> {
        let nueva = con_sufijo(&self.0, ".nueva");
        borrar(&nueva)?;
        crear_archivo(&nueva)?.write_all(llave.secreto())?;
        poner_nuevo(&nueva, &self.0).inspect_err(|_| {
            let _ = borrar(&nueva);
        })?;
        sincronizar_carpeta(&self.0)
    }
}

/// La del llavero, o una nueva si no hay ninguna.
pub(crate) fn llave_o_nueva(llavero: &dyn Llavero) -> Result<Llave, ErrorAlmacen> {
    if let Some(llave) = llavero.leer()? {
        return Ok(llave);
    }
    let mut llave = Llave(Box::new(Zeroizing::new([0; 32])));
    llenar_al_azar(&mut **llave.0)?;
    llavero.guardar(&llave)?;
    // Al llavero no se le cree: lo cifrado con una llave que no quedó guardada se pierde.
    match llavero.leer()? {
        Some(guardada) if guardada.secreto() == llave.secreto() => Ok(guardada),
        _ => Err(no_se_guardo_bien()),
    }
}

fn no_se_guardo_bien() -> ErrorAlmacen {
    ErrorAlmacen::LlaveNoSirve(
        "La llave de tus documentos de prueba no quedó bien guardada en este equipo. Vuelve a \
         intentarlo.",
    )
}

/// Dónde va un secreto. Es parte del cifrado: en otro lugar no se abre.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Lugar<'a> {
    Autoridad { id: &'a str },
    Certificado { empresa: &'a str, id: &'a str },
    Folios { empresa: &'a str, id: &'a str },
}

impl Lugar<'_> {
    fn datos(&self) -> Vec<u8> {
        let (tipo, empresa, id) = match *self {
            Lugar::Autoridad { id } => ("autoridad", "", id),
            Lugar::Certificado { empresa, id } => ("certificado", empresa, id),
            Lugar::Folios { empresa, id } => ("folios", empresa, id),
        };
        // El cero separa: ninguno de los tres lo lleva.
        [tipo, empresa, id].join("\0").into_bytes()
    }
}

/// El nonce, siempre nuevo, y lo cifrado.
pub(crate) fn cifrar(llave: &Llave, lugar: Lugar, claro: &[u8]) -> Result<Vec<u8>, ErrorAlmacen> {
    let nonce: [u8; LARGO_NONCE] = al_azar()?;
    let cifrado = cifrador(llave)
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: claro,
                aad: &lugar.datos(),
            },
        )
        .map_err(|_| ErrorAlmacen::Interno("no se pudo cifrar una llave".into()))?;
    Ok([&nonce[..], &cifrado].concat())
}

/// `None` si la llave no es la suya, si cambió algo o si es de otro lugar.
pub(crate) fn descifrar(
    llave: &Llave,
    lugar: Lugar,
    guardado: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, cifrado) = guardado.split_first_chunk::<LARGO_NONCE>()?;
    cifrador(llave)
        .decrypt(
            &Nonce::from(*nonce),
            Payload {
                msg: cifrado,
                aad: &lugar.datos(),
            },
        )
        .ok()
        .map(Zeroizing::new)
}

fn cifrador(llave: &Llave) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(<&Key>::from(llave.secreto()))
}

#[cfg(test)]
#[path = "pruebas_llaves.rs"]
mod pruebas;
