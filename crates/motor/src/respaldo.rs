//! Respaldar, mirar un respaldo y recuperarlo, y por qué no se pudo. Secciones 10 y 12 del
//! contrato.
use std::path::Path;

use getfactura_storage::{Almacen, ErrorAlmacen, Resumen};
use serde::Serialize;

use crate::inicial::se_entiende;
use crate::{ErrorMotor, Motor, instante};

/// Lo que hay en una base o en un respaldo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResumenVisto {
    empresas: Vec<EmpresaRespaldada>,
    primer_borrador: bool,
    ultimo_cambio: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RespaldoVisto {
    #[serde(flatten)]
    resumen: ResumenVisto,
    con_huella: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct EmpresaRespaldada {
    nombre: String,
    clientes: i64,
    borradores: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recuperado {
    /// Dónde quedó la base que había.
    anterior: Option<String>,
    con_huella: bool,
}

/// Qué trae un respaldo de una app. No cambia nada y sirve con la base abierta.
pub fn revisar_respaldo(respaldo: &Path, base: &Path) -> Result<RespaldoVisto, ErrorMotor> {
    exigir_completas(respaldo, base)?;
    let resumen = Almacen::resumir_respaldo(respaldo, base, se_entiende);
    let (resumen, con_huella) = resumen.map_err(|error| explicar_recuperacion(error, respaldo))?;
    Ok(RespaldoVisto {
        resumen: ver(resumen)?,
        con_huella,
    })
}

fn ver(resumen: Resumen) -> Result<ResumenVisto, ErrorMotor> {
    let empresas = resumen.empresas.into_iter();
    Ok(ResumenVisto {
        empresas: empresas
            .map(|empresa| EmpresaRespaldada {
                nombre: empresa.nombre,
                clientes: empresa.clientes,
                borradores: empresa.borradores,
            })
            .collect(),
        primer_borrador: resumen.primer_borrador,
        ultimo_cambio: resumen.ultimo_cambio.map(instante).transpose()?,
    })
}

/// Cambia la base de una app por el respaldo. La que había queda al lado, con otro nombre.
pub fn recuperar_respaldo(
    respaldo: &Path,
    base: &Path,
    ahora: i64,
) -> Result<Recuperado, ErrorMotor> {
    exigir_completas(respaldo, base)?;
    let hecho = Almacen::recuperar(respaldo, base, ahora, se_entiende);
    let hecho = hecho.map_err(|error| explicar_recuperacion(error, respaldo))?;
    Ok(Recuperado {
        anterior: hecho.anterior.map(|ruta| ruta.display().to_string()),
        con_huella: hecho.con_huella,
    })
}

fn exigir_completas(respaldo: &Path, base: &Path) -> Result<(), ErrorMotor> {
    if respaldo.is_absolute() && base.is_absolute() {
        return Ok(());
    }
    Err(no_disponible("Falta la ruta completa del respaldo."))
}

fn explicar_recuperacion(error: ErrorAlmacen, respaldo: &Path) -> ErrorMotor {
    let respaldo = respaldo.display();
    match error {
        ErrorAlmacen::NoSePuede(texto) => no_disponible(texto),
        ErrorAlmacen::EnUso => ErrorMotor {
            codigo: "base_no_disponible",
            ..no_disponible(error.to_string())
        },
        ErrorAlmacen::NoEncontrado => {
            no_disponible(format!("El archivo '{respaldo}' ya no está. Elige otro."))
        }
        ErrorAlmacen::NoEsGetfactura => no_disponible(format!(
            "'{respaldo}' no es un respaldo de getfactura. Tus datos no cambiaron."
        )),
        ErrorAlmacen::RespaldoDanado => no_disponible(
            "El respaldo está dañado. Tus datos no cambiaron: prueba con otro respaldo.",
        ),
        ErrorAlmacen::BaseMasNueva { .. } => no_disponible(
            "Este respaldo es de una versión más nueva de getfactura. Actualiza la app y prueba \
             de nuevo. Tus datos no cambiaron.",
        ),
        ErrorAlmacen::Interno(detalle) => ErrorMotor {
            detalle: Some(detalle),
            ..no_disponible(format!(
                "No se pudo usar el respaldo. Revisa que puedas leer '{respaldo}'."
            ))
        },
        ErrorAlmacen::SinEspacio(ref detalle) | ErrorAlmacen::DiscoNoResponde(ref detalle) => {
            ErrorMotor {
                detalle: Some(detalle.clone()),
                ..no_disponible(format!("No se pudo usar el respaldo. {error}"))
            }
        }
        otro => no_disponible(format!("No se pudo usar el respaldo. {otro}")),
    }
}

impl Motor {
    /// De la base abierta, para comparar con un respaldo.
    pub fn resumen(&self) -> Result<ResumenVisto, ErrorMotor> {
        ver(self.almacen.resumir()?)
    }

    pub fn respaldar(&self, destino: &Path) -> Result<(), ErrorMotor> {
        if !destino.is_absolute() {
            return Err(no_disponible(
                "Falta la ruta completa del archivo donde guardar el respaldo.",
            ));
        }
        let hecho = self.almacen.respaldar(destino);
        hecho.map_err(|error| explicar_respaldo(error, destino))
    }
}

/// Lo que se le dice a la persona, en la terminal y en las apps.
pub fn explicar_respaldo(error: ErrorAlmacen, destino: &Path) -> ErrorMotor {
    match error {
        ErrorAlmacen::NoSePuede(texto) => no_disponible(texto),
        ErrorAlmacen::DestinoExiste => no_disponible(format!(
            "Ya hay un archivo en '{}' y no se toca. Elige otro nombre.",
            destino.display()
        )),
        ErrorAlmacen::RespaldoDanado => {
            no_disponible("Los datos de este equipo están dañados. Recupera tu último respaldo.")
        }
        ErrorAlmacen::EnUso => {
            no_disponible("Los datos están ocupados en este momento. Inténtalo de nuevo.")
        }
        ErrorAlmacen::Interno(detalle) => ErrorMotor {
            detalle: Some(detalle),
            ..no_disponible(format!(
                "No se pudo respaldar en '{}'. Revisa que esa carpeta exista y que puedas \
                 escribir en ella.",
                destino.display()
            ))
        },
        // Puede ser otro disco, como un pendrive: se dice cuál. Los datos siguen guardados.
        ErrorAlmacen::SinEspacio(ref detalle) | ErrorAlmacen::DiscoNoResponde(ref detalle) => {
            ErrorMotor {
                detalle: Some(detalle.clone()),
                ..no_disponible(format!(
                    "No se pudo respaldar en '{}'. {error}",
                    destino.display()
                ))
            }
        }
        otro => no_disponible(format!("No se pudo respaldar. {otro}")),
    }
}

fn no_disponible(mensaje: impl Into<String>) -> ErrorMotor {
    ErrorMotor {
        codigo: "respaldo_no_disponible",
        mensaje: mensaje.into(),
        detalle: None,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Son para la terminal y para las apps, que no tienen órdenes.
    #[test]
    fn los_textos_son_oraciones_y_no_nombran_ordenes() {
        for error in [
            ErrorAlmacen::DestinoExiste,
            ErrorAlmacen::RespaldoDanado,
            ErrorAlmacen::EnUso,
            ErrorAlmacen::Interno("detalle".into()),
            ErrorAlmacen::SinEspacio("detalle".into()),
            ErrorAlmacen::DiscoNoResponde("detalle".into()),
            ErrorAlmacen::NoEsGetfactura,
        ] {
            let recuperar = explicar_recuperacion(error.clone(), Path::new("/copia"));
            for error in [explicar_respaldo(error, Path::new("/copia")), recuperar] {
                let texto = error.mensaje;
                assert!(
                    texto.starts_with(['\'', 'A', 'E', 'L', 'N', 'O', 'Y']),
                    "{texto}"
                );
                assert!(texto.ends_with('.'), "{texto}");
                for orden in ["restaurar", "respaldar <", "--", "detalle"] {
                    assert!(!texto.contains(orden), "{texto}");
                }
            }
        }
    }
}
