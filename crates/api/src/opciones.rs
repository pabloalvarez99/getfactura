//! Lo que se escribe después de `getfactura`. Sección 10 del contrato.
use std::ffi::OsString;
use std::path::PathBuf;

const PUERTO: u16 = 7373;
const DIRECCION: &str = "127.0.0.1";

pub const AYUDA: &str = "\
Uso: getfactura [opciones]
     getfactura <orden> [--datos <carpeta>] [--prueba]

Sin orden, levanta getfactura en este equipo y muestra la dirección para abrirlo.

Órdenes:
  respaldar <archivo>      Copia todos los datos a un archivo nuevo
  restaurar <archivo>      Vuelve a los datos de un respaldo. Cierra getfactura antes
  cambiar-clave <usuario>  Pide una clave nueva. Cierra getfactura antes
  reanudar                 Solo con --prueba. Después de volver a una copia, pregunta el último
                           folio que usaste de cada tipo. Cierra getfactura antes

Opciones:
  --abrir             Abre también el navegador
  --datos <carpeta>   Dónde se guardan los datos
                      (por defecto, $XDG_DATA_HOME/getfactura o ~/.local/share/getfactura)
  --prueba            Usa otra base, para probar documentos con datos inventados.
                      No toca los datos de siempre
  --puerto <n>        Puerto, por defecto 7373. Con 0 usa uno libre
  --direccion <ip>    Solo acepta 127.0.0.1: getfactura no se abre a otros equipos
  --version           Muestra la versión
  --ayuda             Muestra esta ayuda
  --licencias         Muestra los avisos de las bibliotecas que usa
";

/// Qué hacer, en qué carpeta si se dijo una, y si es con la base de prueba.
#[derive(Debug, PartialEq)]
pub enum Orden {
    Servir {
        datos: Option<PathBuf>,
        prueba: bool,
        puerto: u16,
        abrir: bool,
    },
    Respaldar {
        datos: Option<PathBuf>,
        prueba: bool,
        archivo: PathBuf,
    },
    Restaurar {
        datos: Option<PathBuf>,
        prueba: bool,
        archivo: PathBuf,
    },
    CambiarClave {
        datos: Option<PathBuf>,
        prueba: bool,
        usuario: String,
    },
    /// Siempre con la base de prueba.
    Reanudar {
        datos: Option<PathBuf>,
    },
    Version,
    Ayuda,
    Licencias,
}

/// El error es un mensaje para quien escribió la orden.
pub fn leer(mut argumentos: impl Iterator<Item = OsString>) -> Result<Orden, String> {
    let mut datos = None;
    let mut puerto = PUERTO;
    let mut abrir = false;
    let mut prueba = false;
    let mut orden: Option<(String, OsString)> = None;
    // La última opción que solo sirve para levantar el servidor.
    let mut de_servir = None;
    while let Some(argumento) = argumentos.next() {
        let mut valor = |falta: &str| {
            argumentos
                .next()
                .filter(|valor| !valor.is_empty() && !valor.to_string_lossy().starts_with("--"))
                .ok_or_else(|| falta.to_string())
        };
        match argumento.to_str() {
            Some("--version") => return Ok(Orden::Version),
            Some("--ayuda") => return Ok(Orden::Ayuda),
            Some("--licencias") => return Ok(Orden::Licencias),
            Some("--datos") => {
                datos = Some(PathBuf::from(valor(
                    "falta la carpeta después de --datos.",
                )?));
            }
            Some("--prueba") => prueba = true,
            Some("--abrir") => {
                abrir = true;
                de_servir = Some("--abrir");
            }
            Some("--puerto") => {
                let mensaje = "--puerto necesita un número entre 0 y 65535.";
                puerto = valor(mensaje)?
                    .to_str()
                    .and_then(|numero| numero.parse().ok())
                    .ok_or(mensaje)?;
                de_servir = Some("--puerto");
            }
            Some("--direccion") => {
                if valor("falta la dirección después de --direccion.")? != DIRECCION {
                    return Err(format!(
                        "--direccion solo acepta {DIRECCION}: getfactura no se abre a otros equipos."
                    ));
                }
                de_servir = Some("--direccion");
            }
            Some(nombre @ ("respaldar" | "restaurar" | "cambiar-clave")) if orden.is_none() => {
                let que = if nombre == "cambiar-clave" {
                    "usuario"
                } else {
                    "archivo"
                };
                let dato = valor(&format!("falta el {que} después de {nombre}."))?;
                orden = Some((nombre.to_string(), dato));
            }
            Some(nombre @ "reanudar") if orden.is_none() => {
                orden = Some((nombre.to_string(), OsString::new()));
            }
            // Lo que sobra puede ser la clave: no se repite en la pantalla.
            _ if orden.as_ref().is_some_and(|(n, _)| n == "cambiar-clave")
                || argumentos.any(|otro| otro == "cambiar-clave") =>
            {
                return Err("cambiar-clave recibe solo el usuario. \
                            La clave se escribe después, nunca en la orden."
                    .to_string());
            }
            _ => {
                let argumento = argumento.to_string_lossy();
                return Err(format!("no conozco «{argumento}»."));
            }
        }
    }
    let Some((nombre, dato)) = orden else {
        return Ok(Orden::Servir {
            datos,
            prueba,
            puerto,
            abrir,
        });
    };
    if let Some(opcion) = de_servir {
        return Err(format!("{opcion} no se usa con {nombre}."));
    }
    if nombre == "reanudar" && !prueba {
        return Err(
            "reanudar es solo para los documentos de prueba. Escribe: getfactura --prueba reanudar"
                .into(),
        );
    }
    Ok(match nombre.as_str() {
        "reanudar" => Orden::Reanudar { datos },
        "respaldar" => Orden::Respaldar {
            datos,
            prueba,
            archivo: dato.into(),
        },
        "restaurar" => Orden::Restaurar {
            datos,
            prueba,
            archivo: dato.into(),
        },
        _ => Orden::CambiarClave {
            datos,
            prueba,
            // Un nombre que no es texto no es de ninguna cuenta.
            usuario: dato.to_string_lossy().into_owned(),
        },
    })
}

/// Recibe `XDG_DATA_HOME` y `HOME`. Una ruta relativa en la primera no vale (norma XDG).
pub fn carpeta_por_defecto(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let datos = xdg.map(PathBuf::from).filter(|xdg| xdg.is_absolute());
    let en_home = || {
        let home = home.filter(|home| !home.is_empty())?;
        Some(PathBuf::from(home).join(".local/share"))
    };
    Some(datos.or_else(en_home)?.join("getfactura"))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn leer_texto(argumentos: &[&str]) -> Result<Orden, String> {
        leer(argumentos.iter().map(OsString::from))
    }

    #[test]
    fn sin_opciones_sirve_en_el_puerto_del_contrato() {
        let esperado = Orden::Servir {
            datos: None,
            prueba: false,
            puerto: 7373,
            abrir: false,
        };
        assert_eq!(leer_texto(&[]), Ok(esperado));
    }

    #[test]
    fn lee_todas_las_opciones() {
        let leido = leer_texto(&[
            "--datos",
            "/tmp/x",
            "--puerto",
            "0",
            "--direccion",
            "127.0.0.1",
            "--abrir",
        ]);
        let esperado = Orden::Servir {
            datos: Some("/tmp/x".into()),
            prueba: false,
            puerto: 0,
            abrir: true,
        };
        assert_eq!(leido, Ok(esperado));
        assert_eq!(leer_texto(&["--version"]), Ok(Orden::Version));
        assert_eq!(leer_texto(&["--ayuda"]), Ok(Orden::Ayuda));
        assert_eq!(leer_texto(&["--licencias"]), Ok(Orden::Licencias));
    }

    #[test]
    fn rechaza_lo_mal_escrito_y_explica() {
        for (argumentos, pista) in [
            (&["--puerto"][..], "--puerto"),
            (&["--puerto", "abc"], "--puerto"),
            (&["--puerto", "70000"], "--puerto"),
            (&["--datos"], "--datos"),
            (&["--datos", ""], "--datos"),
            (&["--datos", "--puerto", "0"], "--datos"),
            (&["--direccion"], "--direccion"),
            (&["--direccion", "0.0.0.0"], "127.0.0.1"),
            (&["--direccion", "127.0.0.2"], "127.0.0.1"),
            (&["--otra"], "--otra"),
            (&["respaldar"], "falta el archivo"),
            (&["restaurar", "--datos", "/x"], "falta el archivo"),
            (&["cambiar-clave", ""], "falta el usuario"),
            (&["respaldar", "a.db", "b.db"], "b.db"),
            (&["respaldar", "a.db", "restaurar", "a.db"], "restaurar"),
            (&["respaldar", "a.db", "--puerto", "0"], "--puerto"),
            (&["--abrir", "restaurar", "a.db"], "--abrir"),
            (&["reanudar"], "--prueba"),
            (&["reanudar", "5", "--prueba"], "5"),
            (&["--prueba", "reanudar", "--abrir"], "--abrir"),
        ] {
            let error = leer_texto(argumentos).expect_err("debía rechazarse");
            assert!(error.contains(pista), "{argumentos:?}: {error}");
        }
    }

    /// La clave escrita de más, antes o después de la orden, no vuelve a la pantalla.
    #[test]
    fn cambiar_clave_no_repite_lo_que_sobra() {
        for argumentos in [
            &["secreto", "cambiar-clave", "ana"][..],
            &["secreto", "--datos", "/d", "cambiar-clave", "ana"],
            &["cambiar-clave", "ana", "secreto"],
        ] {
            let error = leer_texto(argumentos).expect_err("debía rechazarse");
            assert!(!error.contains("secreto"), "{error}");
            assert!(error.contains("nunca en la orden"), "{error}");
        }
    }

    #[test]
    fn lee_las_ordenes_con_su_carpeta() {
        let datos = || Some(PathBuf::from("/d"));
        let respaldar = Orden::Respaldar {
            datos: datos(),
            prueba: false,
            archivo: "a.db".into(),
        };
        let leido = leer_texto(&["respaldar", "a.db", "--datos", "/d"]);
        assert_eq!(leido, Ok(respaldar));
        let restaurar = Orden::Restaurar {
            datos: datos(),
            prueba: false,
            archivo: "a.db".into(),
        };
        let leido = leer_texto(&["--datos", "/d", "restaurar", "a.db"]);
        assert_eq!(leido, Ok(restaurar));
        let cambiar = Orden::CambiarClave {
            datos: None,
            prueba: true,
            usuario: "ana".into(),
        };
        assert_eq!(
            leer_texto(&["cambiar-clave", "ana", "--prueba"]),
            Ok(cambiar)
        );
    }

    #[test]
    fn una_clave_escrita_en_la_orden_no_se_repite() {
        for sobra in ["mi clave secreta", "--clave=mi clave secreta"] {
            let error = leer_texto(&["cambiar-clave", "ana", sobra]).expect_err("sobra");
            assert!(!error.contains("secreta"), "{error}");
            assert!(error.contains("solo el usuario"), "{error}");
        }
    }

    #[test]
    fn carpeta_segun_el_entorno() {
        let carpeta = |xdg: Option<&str>, home: Option<&str>| {
            carpeta_por_defecto(xdg.map(OsString::from), home.map(OsString::from))
        };
        let en_xdg = Some(PathBuf::from("/x/getfactura"));
        let en_home = Some(PathBuf::from("/h/.local/share/getfactura"));
        assert_eq!(carpeta(Some("/x"), Some("/h")), en_xdg);
        assert_eq!(carpeta(None, Some("/h")), en_home);
        assert_eq!(carpeta(Some(""), Some("/h")), en_home);
        assert_eq!(carpeta(Some("relativa"), Some("/h")), en_home);
        assert_eq!(carpeta(None, None), None);
        assert_eq!(carpeta(None, Some("")), None);
    }
}
