use crate::texto::{con_mayuscula, limpiar_texto, quitar_invisibles};
use crate::{ErrorValidacion, Perfil};

/// Datos de una empresa o de un cliente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ficha {
    pub identificador: String,
    pub nombre: String,
    pub actividad: String,
    pub direccion: String,
    pub localidad: String,
    pub correo: String,
    pub telefono: String,
}

impl Ficha {
    /// Limpia los textos, normaliza el identificador e informa el primer error.
    pub fn validar(self, perfil: &Perfil) -> Result<Ficha, ErrorValidacion> {
        let nombres = &perfil.nombres;
        let identificador =
            (perfil.validar_identificador)(&quitar_invisibles(&self.identificador))?;
        let nombre = campo(&self.nombre, 100, "nombre_invalido", nombres.nombre)?;
        if nombre.is_empty() {
            return Err(ErrorValidacion::nuevo(
                "nombre_invalido",
                format!("Falta {}.", nombres.nombre),
            ));
        }
        let actividad = campo(
            &self.actividad,
            100,
            "actividad_invalida",
            nombres.actividad,
        )?;
        let direccion = campo(&self.direccion, 100, "direccion_invalida", "la dirección")?;
        let localidad = campo(
            &self.localidad,
            100,
            "localidad_invalida",
            nombres.localidad,
        )?;
        let correo = campo(&self.correo, 100, "correo_invalido", "el correo")?;
        if !correo.is_empty() && !es_correo(&correo) {
            return Err(ErrorValidacion::nuevo(
                "correo_invalido",
                "El correo debe tener la forma nombre@ejemplo.com.",
            ));
        }
        let telefono = campo(&self.telefono, 30, "telefono_invalido", "el teléfono")?;
        if !telefono
            .bytes()
            .all(|b| b.is_ascii_digit() || b" +-()".contains(&b))
        {
            return Err(ErrorValidacion::nuevo(
                "telefono_invalido",
                "El teléfono solo puede llevar números, espacios, +, - y paréntesis.",
            ));
        }
        Ok(Ficha {
            identificador,
            nombre,
            actividad,
            direccion,
            localidad,
            correo,
            telefono,
        })
    }
}

fn campo(
    texto: &str,
    maximo: usize,
    codigo: &'static str,
    nombre: &str,
) -> Result<String, ErrorValidacion> {
    limpiar_texto(texto, maximo).map_err(|problema| {
        let mensaje = format!("{} {problema}.", con_mayuscula(nombre));
        ErrorValidacion::nuevo(codigo, mensaje)
    })
}

/// Forma `algo@algo.algo`, sin espacios.
fn es_correo(texto: &str) -> bool {
    let Some((usuario, dominio)) = texto.split_once('@') else {
        return false;
    };
    !usuario.is_empty()
        && !dominio.contains('@')
        && !texto.contains(char::is_whitespace)
        && dominio.contains('.')
        && dominio.split('.').all(|parte| !parte.is_empty())
}
