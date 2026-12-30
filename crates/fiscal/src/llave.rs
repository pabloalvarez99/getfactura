use rsa::pkcs1v15::{Signature, SigningKey, VerifyingKey};
use rsa::rand_core::CryptoRng;
use rsa::sha2::Sha256;
use rsa::signature::{RandomizedSigner, SignatureEncoding, Verifier};
use rsa::{PrivateKey, PublicKey};
use sha1::Sha1;

use crate::ErrorFiscal;

/// Como la del ejemplo del SII (`F60T33`). SIN CONFIRMAR: el largo que usa hoy.
pub(crate) const BITS_FOLIOS: usize = 512;

/// Para los folios inventados. Tan corta no protege nada: sirve solo para que el timbre quepa.
pub(crate) fn crear_de_folios(azar: &mut impl CryptoRng) -> Result<PrivateKey, ErrorFiscal> {
    PrivateKey::new_unchecked(azar, BITS_FOLIOS).map_err(|_| ErrorFiscal::Llave)
}

pub(crate) fn crear(bits: usize, azar: &mut impl CryptoRng) -> Result<PrivateKey, ErrorFiscal> {
    PrivateKey::new(azar, bits).map_err(|_| ErrorFiscal::Llave)
}

/// SHA1 con RSA (PKCS#1 v1.5), lo que pide el SII. El azar es para el cegado
/// (RUSTSEC-2023-0071) y no cambia la firma.
pub(crate) fn firmar_sha1(
    llave: &PrivateKey,
    datos: &[u8],
    azar: &mut impl CryptoRng,
) -> Result<Vec<u8>, ErrorFiscal> {
    SigningKey::<Sha1>::new(llave.clone())
        .try_sign_with_rng(azar, datos)
        .map(|firma| firma.to_vec())
        .map_err(|_| ErrorFiscal::Llave)
}

/// Con SHA-256 se firma el certificado.
pub(crate) fn calza_sha256(llave: &PublicKey, datos: &[u8], firma: &[u8]) -> bool {
    Signature::try_from(firma).is_ok_and(|firma| {
        VerifyingKey::<Sha256>::new(llave.clone())
            .verify(datos, &firma)
            .is_ok()
    })
}

pub(crate) fn calza_sha1(llave: &PublicKey, datos: &[u8], firma: &[u8]) -> bool {
    Signature::try_from(firma).is_ok_and(|firma| {
        VerifyingKey::<Sha1>::new(llave.clone())
            .verify(datos, &firma)
            .is_ok()
    })
}
