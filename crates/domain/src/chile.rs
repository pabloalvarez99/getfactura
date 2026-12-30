//! Lo propio de Chile: moneda, impuestos y RUT. El resto del crate no nombra nada de esto.

use rust_decimal::Decimal;

use crate::{ErrorValidacion, Moneda, Nombres, Perfil, ReglaImpuesto};

pub(crate) static PERFIL: Perfil = Perfil {
    pais: "CL",
    nombres: Nombres {
        identificador: "el RUT",
        nombre: "la razón social",
        actividad: "el giro",
        localidad: "la comuna",
    },
    moneda: Moneda {
        codigo: "CLP",
        decimales: 0,
    },
    impuestos: &[
        ReglaImpuesto {
            codigo: "iva",
            nombre: "IVA 19 %",
            tasa: Some(Decimal::from_parts(19, 0, 0, false, 0)),
        },
        ReglaImpuesto {
            codigo: "exento",
            nombre: "Exento",
            tasa: None,
        },
    ],
    validar_identificador: validar_rut,
};

/// Acepta `11.111.111-1` o `11111111-1` y devuelve `11111111-1`.
fn validar_rut(texto: &str) -> Result<String, ErrorValidacion> {
    let error = |mensaje: &str| ErrorValidacion::nuevo("identificador_invalido", mensaje);
    if texto.is_empty() {
        return Err(error("Falta el RUT."));
    }
    let (cuerpo, digito) = texto
        .split_once('-')
        .and_then(|(cuerpo, digito)| Some((leer_cuerpo(cuerpo)?, digito.to_ascii_uppercase())))
        .ok_or_else(|| error("El RUT debe tener la forma 11.111.111-1."))?;
    if digito != digito_verificador(&cuerpo) {
        return Err(error(
            "El RUT no es válido: revisa los números y el dígito después del guion.",
        ));
    }
    Ok(format!("{cuerpo}-{digito}"))
}

/// Quita los puntos si están cada tres dígitos. `None` si la forma es mala.
fn leer_cuerpo(texto: &str) -> Option<String> {
    let mut grupos = texto.split('.');
    let primero = grupos.next()?;
    let con_puntos = primero.len() < texto.len();
    let puntos_bien = !con_puntos || (primero.len() <= 3 && grupos.all(|grupo| grupo.len() == 3));
    let cuerpo = texto.replace('.', "");
    let forma_buena = (1..=8).contains(&cuerpo.len())
        && !cuerpo.starts_with('0')
        && cuerpo.bytes().all(|b| b.is_ascii_digit());
    (puntos_bien && !primero.is_empty() && forma_buena).then_some(cuerpo)
}

/// Módulo 11: factores 2 a 7 desde la derecha.
fn digito_verificador(cuerpo: &str) -> String {
    let suma: u32 = cuerpo
        .bytes()
        .rev()
        .zip((2..=7).cycle())
        .map(|(digito, factor)| u32::from(digito - b'0') * factor)
        .sum();
    match 11 - suma % 11 {
        11 => "0".to_string(),
        10 => "K".to_string(),
        numero => numero.to_string(),
    }
}
