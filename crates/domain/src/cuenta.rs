use crate::ErrorValidacion;

pub fn validar_usuario(nombre: &str) -> Result<(), ErrorValidacion> {
    let permitido = |b: u8| b.is_ascii_alphanumeric() || b".-_".contains(&b);
    if (3..=40).contains(&nombre.len()) && nombre.bytes().all(permitido) {
        return Ok(());
    }
    Err(ErrorValidacion::nuevo(
        "usuario_invalido",
        "El usuario debe tener de 3 a 40 letras sin tilde ni ñ, números, puntos o guiones.",
    ))
}

/// No recorta: los espacios cuentan.
pub fn validar_clave(clave: &str) -> Result<(), ErrorValidacion> {
    if (10..=128).contains(&clave.chars().count()) {
        return Ok(());
    }
    Err(ErrorValidacion::nuevo(
        "clave_invalida",
        "La clave debe tener de 10 a 128 caracteres.",
    ))
}
