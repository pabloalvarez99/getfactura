use getfactura_domain::ErrorValidacion;

pub(crate) fn error(campo: &'static str, mensaje: impl Into<String>) -> ErrorValidacion {
    ErrorValidacion {
        codigo: campo,
        mensaje: mensaje.into(),
    }
}

/// Largo y letras: solo ISO-8859-1. El error completa la frase «el giro …».
pub(crate) fn revisar_texto(texto: &str, maximo: usize) -> Result<(), String> {
    if texto.contains(char::is_control) {
        return Err("no puede llevar saltos de línea ni caracteres de control".to_string());
    }
    if let Some(letra) = texto.chars().find(|letra| u32::from(*letra) > 0xFF) {
        return Err(format!(
            "tiene «{letra}», que no se puede usar en un documento tributario"
        ));
    }
    if texto.chars().count() > maximo {
        return Err(format!("puede tener hasta {maximo} caracteres"));
    }
    Ok(())
}
