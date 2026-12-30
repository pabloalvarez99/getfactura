//! Lo que llega: el JSON y la clave de repetición. Secciones 1 y 6 del contrato.
use std::fmt;
use std::marker::PhantomData;

use getfactura_storage::Repeticion;
use serde::de::value::MapAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use crate::error::{ErrorMotor, avisos};

/// Lo que distingue una petición que crea algo. Sin `clave` da `falta_clave_repeticion`.
#[derive(Debug, Clone, PartialEq)]
pub struct Clave<'a> {
    pub ruta: &'a str,
    pub clave: Option<&'a str>,
}

impl Clave<'_> {
    pub(crate) fn repeticion(
        self,
        usuario_id: &str,
        cuerpo: &[u8],
    ) -> Result<Repeticion, ErrorMotor> {
        let clave = self.clave.ok_or(avisos::FALTA_CLAVE_REPETICION)?;
        if !(1..=64).contains(&clave.len()) || !clave.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(avisos::CLAVE_REPETICION_INVALIDA.into());
        }
        Ok(Repeticion {
            usuario_id: usuario_id.to_string(),
            ruta: self.ruta.to_string(),
            clave: clave.to_string(),
            cuerpo_hash: Sha256::digest(cuerpo).into(),
        })
    }
}

/// El dato, si el JSON está bien escrito y tiene justo la estructura esperada.
pub fn leer_json<'a, T: Deserialize<'a>>(cuerpo: &'a [u8]) -> Result<T, ErrorMotor> {
    let texto = std::str::from_utf8(cuerpo).map_err(|_| avisos::JSON_INVALIDO)?;
    // Primero todo el texto: así un tipo equivocado no esconde un JSON mal escrito.
    serde_json::from_str::<IgnoredAny>(texto).map_err(|_| avisos::JSON_INVALIDO)?;
    let Objeto(datos) = serde_json::from_str(texto).map_err(|_| avisos::DATOS_INVALIDOS)?;
    Ok(datos)
}

/// Un objeto JSON. Sin esto, serde también acepta una lista con los campos en orden.
pub struct Objeto<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Objeto<T> {
    fn deserialize<D: Deserializer<'de>>(lector: D) -> Result<Self, D::Error> {
        struct SoloObjeto<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for SoloObjeto<T> {
            type Value = Objeto<T>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("un objeto")
            }

            fn visit_map<A: MapAccess<'de>>(self, mapa: A) -> Result<Objeto<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(mapa)).map(Objeto)
            }
        }

        lector.deserialize_map(SoloObjeto(PhantomData))
    }
}

/// Para un campo que acepta `null` pero no puede faltar.
pub fn presente<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    lector: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(lector)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Datos {
        nombre: String,
        cantidad: i64,
        #[serde(deserialize_with = "presente")]
        fecha: Option<String>,
    }

    #[track_caller]
    fn falla(cuerpo: &[u8], codigo: &str) {
        let error = leer_json::<Datos>(cuerpo).expect_err("debía rechazarse");
        let texto = String::from_utf8_lossy(cuerpo);
        assert_eq!(error.codigo, codigo, "{texto}");
    }

    #[test]
    fn json_bueno() {
        let leido =
            leer_json::<Datos>(r#" {"nombre":"Ñuñoa","cantidad":3,"fecha":null} "#.as_bytes());
        let esperado = Datos {
            nombre: "Ñuñoa".into(),
            cantidad: 3,
            fecha: None,
        };
        assert_eq!(leido.ok(), Some(esperado));
    }

    #[test]
    fn json_mal_escrito() {
        for cuerpo in [
            &b""[..],
            b"{",
            b"hola",
            br#"{"nombre":"a","cantidad":3,"fecha":null,}"#,
            br#"{"nombre":"a","cantidad":3,"fecha":null} sobra"#,
            b"{\"nombre\":\"\xff\",\"cantidad\":3,\"fecha\":null}",
            // Un tipo equivocado antes no esconde que el resto está mal escrito.
            br#"{"nombre":5,"cantidad":"#,
        ] {
            falla(cuerpo, "json_invalido");
        }
    }

    #[test]
    fn json_con_otra_estructura() {
        for cuerpo in [
            r#"{"nombre":5,"cantidad":3,"fecha":null}"#,
            r#"{"nombre":"a","cantidad":"3","fecha":null}"#,
            r#"{"nombre":"a","cantidad":3.5,"fecha":null}"#,
            r#"{"nombre":"a","cantidad":1e999,"fecha":null}"#,
            r#"{"nombre":"a","cantidad":3}"#,
            r#"{"nombre":"a","cantidad":3,"fecha":null,"otro":1}"#,
            r#"{"nombre":"a","nombre":"b","cantidad":3,"fecha":null}"#,
            r#"["a",3,null]"#,
            "null",
            "3",
        ] {
            falla(cuerpo.as_bytes(), "datos_invalidos");
        }
    }
}
