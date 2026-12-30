use std::fmt;

use getfactura_domain::perfil;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::{DecodePublicKey, EncodePublicKey};
use rsa::traits::PublicKeyParts;
use rsa::{PrivateKey, PublicKey};
use time::{Date, macros::format_description};
use zeroize::Zeroizing;

use crate::llave::{BITS_FOLIOS, calza_sha1};
use crate::xml::{a_base64, a_latin1, dentro, desde_base64, desde_latin1};
use crate::{ErrorFiscal, Tipo};

/// Folios que puede traer un CAF.
pub(crate) const FOLIOS_POR_VEZ: u32 = 1000;

/// La mitad pública de la autoridad de prueba de una base: dice qué CAF son suyos.
#[derive(Clone, PartialEq, Eq)]
pub struct AutoridadPublica(pub(crate) PublicKey);

impl AutoridadPublica {
    /// Para guardarla. No es secreta.
    pub fn guardar(&self) -> Result<Vec<u8>, ErrorFiscal> {
        let der = self.0.to_public_key_der().map_err(|_| ErrorFiscal::Llave)?;
        Ok(der.into_vec())
    }

    pub fn abrir(bytes: &[u8]) -> Result<AutoridadPublica, ErrorFiscal> {
        PublicKey::from_public_key_der(bytes)
            .map(AutoridadPublica)
            .map_err(|_| ErrorFiscal::Llave)
    }
}

/// Un rango de folios ya revisado, con la llave que timbra. Solo `leer` lo crea.
pub struct Caf {
    pub(crate) rut: String,
    pub(crate) tipo: Tipo,
    pub(crate) desde: u32,
    pub(crate) hasta: u32,
    pub(crate) fecha: Date,
    /// El `<CAF>` que va tal cual en el timbre.
    pub(crate) nodo: String,
    pub(crate) llave: PrivateKey,
}

impl fmt::Debug for Caf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Caf(..)")
    }
}

impl Caf {
    /// Revisa la firma de la autoridad y su número, las llaves, el tipo, el rango y la empresa.
    pub fn leer(xml: &[u8], autoridad: &AutoridadPublica) -> Result<Caf, ErrorFiscal> {
        let xml = Zeroizing::new(desde_latin1(xml));
        let error = |motivo| ErrorFiscal::Caf(motivo);
        let da = dentro(&xml, "DA").ok_or(error("no se entiende"))?;
        let frma = xml
            .split_once("<FRMA algoritmo=\"SHA1withRSA\">")
            .and_then(|(_, resto)| resto.split_once("</FRMA>"))
            .map(|(firma, _)| firma)
            .ok_or(error("no trae la firma de la autoridad"))?;
        let firma = desde_base64(frma).ok_or(error("no trae la firma de la autoridad"))?;
        let da = format!("<DA>{da}</DA>");
        if !calza_sha1(
            &autoridad.0,
            &a_latin1(&da).ok_or(error("no se entiende"))?,
            &firma,
        ) {
            return Err(error("no lo firmó la autoridad de esta base"));
        }

        // Desde aquí se lee solo lo firmado.
        let dato = |etiqueta| dentro(&da, etiqueta).ok_or(error("le falta un dato"));
        // El número de la llave de la autoridad: el de la nuestra es 0, y el SII no usa ese.
        if dato("IDK")? != "0" {
            return Err(error("no es de la autoridad de prueba"));
        }
        let folio = |etiqueta| {
            dato(etiqueta)?
                .parse::<u32>()
                .map_err(|_| error("el rango de folios no es válido"))
        };
        let (desde, hasta) = (folio("D")?, folio("H")?);
        if desde == 0 || desde > hasta || hasta - desde >= FOLIOS_POR_VEZ {
            return Err(error("el rango de folios no es válido"));
        }
        let tipo = dato("TD")?
            .parse()
            .ok()
            .and_then(Tipo::desde_codigo)
            .ok_or(error("es de un tipo de documento que no se conoce"))?;
        let rut = dato("RE")?.to_string();
        let validar = perfil("CL")
            .map_err(|_| error("no se entiende"))?
            .validar_identificador;
        if validar(&rut).ok().as_ref() != Some(&rut) {
            return Err(error("el RUT de la empresa no es válido"));
        }
        let fecha = Date::parse(dato("FA")?, format_description!("[year]-[month]-[day]"))
            .map_err(|_| error("la fecha no es válida"))?;

        let pem = dentro(&xml, "RSASK").ok_or(error("no trae la llave"))?;
        let llave =
            PrivateKey::from_pkcs1_pem(pem.trim()).map_err(|_| error("no trae la llave"))?;
        if llave.n().bit_width() as usize != BITS_FOLIOS {
            return Err(error("su llave no es de 512 bits"));
        }
        if dato("M")? != a_base64(&llave.n_bytes()) || dato("E")? != a_base64(&llave.e_bytes()) {
            return Err(error("la llave no es la de estos folios"));
        }
        let nodo =
            format!("<CAF version=\"1.0\">{da}<FRMA algoritmo=\"SHA1withRSA\">{frma}</FRMA></CAF>");
        Ok(Caf {
            rut,
            tipo,
            desde,
            hasta,
            fecha,
            nodo,
            llave,
        })
    }

    pub fn rut(&self) -> &str {
        &self.rut
    }

    pub fn tipo(&self) -> Tipo {
        self.tipo
    }

    pub fn desde(&self) -> u32 {
        self.desde
    }

    pub fn hasta(&self) -> u32 {
        self.hasta
    }

    pub fn fecha(&self) -> Date {
        self.fecha
    }

    /// El `<CAF>` que va en el timbre, sin la llave.
    pub fn publico(&self) -> &str {
        &self.nodo
    }
}
