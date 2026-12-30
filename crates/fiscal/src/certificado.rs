use std::fmt;

use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey};
use rsa::{PrivateKey, PublicKey};
use x509_cert::Certificate;
use x509_cert::der::{Decode, Encode, oid::ObjectIdentifier};
use zeroize::Zeroizing;

use crate::ErrorFiscal;
use crate::llave::calza_sha256;

/// El nombre de todo certificado inventado empieza así.
pub(crate) const MARCA: &str = "PRUEBA SIN VALIDEZ - ";

const RUT: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.5");
const NOMBRE: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.3");

/// Con qué firma una persona. Solo sale de `prueba::certificado`.
pub struct Certificado {
    pub(crate) rut: String,
    /// El certificado, sin la llave privada.
    pub(crate) der: Vec<u8>,
    pub(crate) llave: PrivateKey,
}

impl fmt::Debug for Certificado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Certificado(..)")
    }
}

/// El RUT y la llave pública de un certificado de `prueba::certificado`. Exige la marca y que se haya
/// firmado a sí mismo: así, lo que se le cambie se nota.
pub(crate) fn revisar(der: &[u8]) -> Result<(String, PublicKey), ErrorFiscal> {
    let error = |motivo| ErrorFiscal::Certificado(motivo);
    let certificado = Certificate::from_der(der).map_err(|_| error("no se entiende"))?;
    let datos = certificado.tbs_certificate();
    let texto = |oid| {
        datos
            .subject()
            .iter()
            .find(|atributo| atributo.oid == oid)
            .and_then(|atributo| String::from_utf8(atributo.value.value().to_vec()).ok())
    };
    if !texto(NOMBRE).is_some_and(|nombre| nombre.starts_with(MARCA)) {
        return Err(error("no es de prueba"));
    }
    let rut = texto(RUT).ok_or(error("no dice el RUT"))?;
    let bytes = |lo_que_es: Result<Vec<u8>, _>| lo_que_es.map_err(|_| error("no se entiende"));
    let llave = PublicKey::from_public_key_der(&bytes(datos.subject_public_key_info().to_der())?)
        .map_err(|_| ErrorFiscal::Llave)?;
    // Lo que queda fuera de lo firmado tiene una sola forma: la que se escribe de vuelta.
    let firmado = bytes(datos.to_der())?;
    let calza = bytes(certificado.to_der())? == der
        && certificado.signature_algorithm() == datos.signature()
        && certificado
            .signature()
            .as_bytes()
            .is_some_and(|firma| calza_sha256(&llave, &firmado, firma));
    if !calza {
        return Err(error("no se firmó a sí mismo"));
    }
    Ok((rut, llave))
}

impl Certificado {
    /// Lo que creó `prueba::certificado` y se guardó. Exige que esté intacto y que la llave sea la suya.
    pub fn abrir(der: &[u8], llave: &[u8]) -> Result<Certificado, ErrorFiscal> {
        let (rut, publica) = revisar(der)?;
        let llave = PrivateKey::from_pkcs8_der(llave).map_err(|_| ErrorFiscal::Llave)?;
        if llave.to_public_key() != publica {
            return Err(ErrorFiscal::Certificado("la llave es de otro"));
        }
        Ok(Certificado {
            rut,
            der: der.to_vec(),
            llave,
        })
    }

    pub fn rut(&self) -> &str {
        &self.rut
    }

    pub fn der(&self) -> &[u8] {
        &self.der
    }

    /// La llave privada, para guardarla cifrada.
    pub fn llave_secreta(&self) -> Result<Zeroizing<Vec<u8>>, ErrorFiscal> {
        let der = self.llave.to_pkcs8_der().map_err(|_| ErrorFiscal::Llave)?;
        Ok(Zeroizing::new(der.as_bytes().to_vec()))
    }
}
