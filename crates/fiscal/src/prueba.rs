//! Lo inventado: la autoridad que hace el papel del SII, sus folios y el certificado.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use getfactura_domain::{Ficha, perfil};
use rsa::PrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, LineEnding};
use rsa::rand_core::CryptoRng;
use rsa::sha2::Sha256;
use rsa::traits::PublicKeyParts;
use time::{Date, macros::datetime};
use x509_cert::builder::{Builder, CertificateBuilder, profile::BuilderProfile};
use x509_cert::der::{DateTime, Encode};
use x509_cert::ext::Extension;
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{SubjectPublicKeyInfo, SubjectPublicKeyInfoRef};
use x509_cert::time::{Time, Validity};
use x509_cert::{TbsCertificate, builder};
use zeroize::Zeroizing;

use crate::caf::FOLIOS_POR_VEZ;
use crate::certificado::MARCA;
use crate::llave::{crear, crear_de_folios, firmar_sha1};
use crate::texto::revisar_texto;
use crate::xml::{a_base64, a_latin1, escapar};
use crate::{AutoridadPublica, Certificado, ErrorFiscal, Tipo};

/// Su firma va en el timbre. De esta llave depende que no entre un CAF ajeno.
const BITS_AUTORIDAD: usize = 1024;
const BITS_CERTIFICADO: usize = 2048;

/// La autoridad de prueba de una base. Hace el papel del SII.
pub struct Autoridad(PrivateKey);

impl fmt::Debug for Autoridad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Autoridad(..)")
    }
}

impl Autoridad {
    pub fn publica(&self) -> AutoridadPublica {
        AutoridadPublica(self.0.to_public_key())
    }

    /// La llave privada, para guardarla cifrada.
    pub fn llave_secreta(&self) -> Result<Zeroizing<Vec<u8>>, ErrorFiscal> {
        let der = self.0.to_pkcs8_der().map_err(|_| ErrorFiscal::Llave)?;
        Ok(Zeroizing::new(der.as_bytes().to_vec()))
    }

    pub fn abrir(llave: &[u8]) -> Result<Autoridad, ErrorFiscal> {
        PrivateKey::from_pkcs8_der(llave)
            .map(Autoridad)
            .map_err(|_| ErrorFiscal::Llave)
    }
}

/// El CAF completo, con su llave privada en texto: se guarda solo cifrado.
pub struct CafCifrable(Zeroizing<Vec<u8>>);

impl fmt::Debug for CafCifrable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CafCifrable(..)")
    }
}

impl CafCifrable {
    pub fn secreto(&self) -> &[u8] {
        &self.0
    }
}

pub fn autoridad(azar: &mut impl CryptoRng) -> Result<Autoridad, ErrorFiscal> {
    crear(BITS_AUTORIDAD, azar).map(Autoridad)
}

/// Un rango de folios, de hasta 1.000, firmado por la autoridad.
pub fn caf(
    autoridad: &Autoridad,
    empresa: &Ficha,
    tipo: Tipo,
    desde: u32,
    hasta: u32,
    fecha: Date,
    azar: &mut impl CryptoRng,
) -> Result<CafCifrable, ErrorFiscal> {
    if desde == 0 || desde > hasta || hasta - desde >= FOLIOS_POR_VEZ {
        return Err(ErrorFiscal::Caf("pide de 1 a 1.000 folios seguidos"));
    }
    let empresa = perfil("CL")
        .and_then(|chile| empresa.clone().validar(chile))
        .map_err(|_| ErrorFiscal::Caf("los datos de la empresa no son válidos"))?;
    revisar_texto(&empresa.nombre, 100)
        .map_err(|_| ErrorFiscal::Caf("la razón social tiene letras que no se admiten"))?;
    let llave = crear_de_folios(azar)?;
    // `IDK` es el número de su llave: aquí, ninguna.
    let da = format!(
        "<DA><RE>{}</RE><RS>{}</RS><TD>{}</TD><RNG><D>{desde}</D><H>{hasta}</H></RNG>\
         <FA>{fecha}</FA><RSAPK><M>{}</M><E>{}</E></RSAPK><IDK>0</IDK></DA>",
        empresa.identificador,
        razon_social(&empresa.nombre),
        tipo.codigo(),
        a_base64(&llave.n_bytes()),
        a_base64(&llave.e_bytes()),
    );
    let bytes = a_latin1(&da).ok_or(ErrorFiscal::Caf("tiene letras que no se admiten"))?;
    let firma = firmar_sha1(&autoridad.0, &bytes, azar)?;
    let pem = llave
        .to_pkcs1_pem(LineEnding::LF)
        .map_err(|_| ErrorFiscal::Llave)?;
    let mut xml = Zeroizing::new(Vec::with_capacity(4096));
    xml.extend_from_slice(b"<AUTORIZACION><CAF version=\"1.0\">");
    xml.extend_from_slice(&bytes);
    xml.extend_from_slice(b"<FRMA algoritmo=\"SHA1withRSA\">");
    xml.extend_from_slice(a_base64(&firma).as_bytes());
    xml.extend_from_slice(b"</FRMA></CAF><RSASK>");
    xml.extend_from_slice(pem.as_bytes());
    xml.extend_from_slice(b"</RSASK></AUTORIZACION>");
    Ok(CafCifrable(xml))
}

/// La razón social del CAF, ya escapada. El SII la corta en 40 letras.
///
/// SIN CONFIRMAR: aquí tampoco pasa de 160 bytes. Con puras comillas serían 240, y el timbre no
/// cabría ni con una sola letra del cliente.
fn razon_social(nombre: &str) -> String {
    let mut corta = String::new();
    for letra in nombre.chars().take(40) {
        let letra = escapar(&letra.to_string());
        // Una letra es un byte en ISO-8859-1.
        if corta.chars().count() + letra.chars().count() > 160 {
            break;
        }
        corta.push_str(&letra);
    }
    corta
}

/// Un certificado que se firma solo, con la marca en el nombre. Sirve para cualquier fecha
/// de documento, porque aquí no hay reloj.
///
/// SIN CONFIRMAR: en qué campo llevan el RUT los certificados reales. Aquí va en `serialNumber`.
pub fn certificado(
    nombre: &str,
    rut: &str,
    azar: &mut impl CryptoRng,
) -> Result<Certificado, ErrorFiscal> {
    let error = |motivo| ErrorFiscal::Certificado(motivo);
    let rut = perfil("CL")
        .and_then(|chile| (chile.validar_identificador)(rut))
        .map_err(|_| error("el RUT no es válido"))?;
    revisar_texto(nombre, 100).map_err(|_| error("el nombre no es válido"))?;
    // El nombre de un certificado llega hasta 64 letras.
    let nombre: String = MARCA.chars().chain(nombre.chars()).take(64).collect();
    let mut escapado = String::new();
    for letra in nombre.trim_end().chars() {
        if ",+\"\\<>;=#".contains(letra) {
            escapado.push('\\');
        }
        escapado.push(letra);
    }
    let sujeto = Name::from_str(&format!("CN={escapado},serialNumber={rut}"))
        .map_err(|_| error("el nombre no es válido"))?;

    let llave = crear(BITS_CERTIFICADO, azar)?;
    let armar = || -> builder::Result<Vec<u8>> {
        let hasta = |fecha: time::PrimitiveDateTime| {
            let segundos = fecha.assume_utc().unix_timestamp().unsigned_abs();
            DateTime::from_unix_duration(Duration::from_secs(segundos)).map(Time::from)
        };
        let vigencia = Validity::new(
            hasta(datetime!(2003-04-01 0:00))?,
            hasta(datetime!(2050-12-31 23:59:59))?,
        );
        let publica = SubjectPublicKeyInfo::from_key(&llave.to_public_key())?;
        let serie = SerialNumber::generate(azar);
        let firmante = SigningKey::<Sha256>::new(llave.clone());
        let certificado = CertificateBuilder::new(Propio(sujeto), serie, vigencia, publica)?
            .build_with_rng(&firmante, azar)?;
        Ok(certificado.to_der()?)
    };
    let der = armar().map_err(|_| error("no se pudo crear"))?;
    Ok(Certificado { rut, der, llave })
}

/// Un certificado sin otra autoridad que él mismo.
struct Propio(Name);

impl BuilderProfile for Propio {
    fn get_issuer(&self, sujeto: &Name) -> Name {
        sujeto.clone()
    }

    fn get_subject(&self) -> Name {
        self.0.clone()
    }

    fn build_extensions(
        &self,
        _: SubjectPublicKeyInfoRef<'_>,
        _: SubjectPublicKeyInfoRef<'_>,
        _: &TbsCertificate,
    ) -> builder::Result<Vec<Extension>> {
        Ok(Vec::new())
    }
}
