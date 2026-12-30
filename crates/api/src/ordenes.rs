//! Las órdenes que trabajan y terminan: respaldar, restaurar, cambiar la clave y reanudar.
//! Sección 10 del contrato, y sección 4 del contrato fiscal.
use std::io::{self, BufRead, ErrorKind, IsTerminal, Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use getfactura_domain::validar_clave;
use getfactura_motor::{ErrorMotor, FolioDicho, Motor, ahora_local, explicar_respaldo};
use getfactura_storage::{Almacen, ErrorAlmacen};
use time::OffsetDateTime;
use tokio::signal::unix::{SignalKind, signal};

use crate::{Datos, claves, explicar, pedido_de_cierre};

pub fn respaldar(datos: &Datos, destino: &Path) -> Result<(), String> {
    Almacen::respaldar_archivo(&datos.ruta(), destino).map_err(|error| match error {
        ErrorAlmacen::NoEncontrado => sin_datos(datos),
        ErrorAlmacen::RespaldoDanado => format!(
            "{} Escribe: getfactura restaurar <archivo>{}",
            explicar_respaldo(error, destino),
            if datos.prueba { " --prueba" } else { "" }
        ),
        otro => {
            let interno = matches!(otro, ErrorAlmacen::Interno(_));
            let error = explicar_respaldo(otro, destino);
            match error.detalle {
                Some(detalle) if interno => format!("{} Detalle: {detalle}", error.mensaje),
                _ => error.mensaje,
            }
        }
    })?;
    decir(&format!(
        "Respaldo listo en '{}'. Trae todos tus datos: guarda una copia fuera de este equipo.",
        destino.display()
    ));
    if datos.prueba {
        decir(
            "El respaldo no lleva la llave con que se firman los documentos de prueba. En otro \
             equipo se ve todo, y para hacer más se crea otra llave y se piden otros folios.",
        );
    }
    Ok(())
}

pub fn restaurar(datos: &Datos, respaldo: &Path) -> Result<(), String> {
    let ahora = OffsetDateTime::now_utc().unix_timestamp();
    let restaurar = if datos.prueba {
        Almacen::restaurar_prueba
    } else {
        Almacen::restaurar
    };
    let hecho = restaurar(respaldo, &datos.ruta(), ahora).map_err(|error| match error {
        ErrorAlmacen::NoSePuede(texto) => texto,
        ErrorAlmacen::NoEncontrado => format!(
            "no existe el archivo '{}'. Revisa el nombre del respaldo.",
            respaldo.display()
        ),
        ErrorAlmacen::NoEsGetfactura => format!(
            "'{}' no es un respaldo de getfactura. Tus datos no cambiaron.",
            respaldo.display()
        ),
        ErrorAlmacen::RespaldoDanado => {
            "el respaldo está dañado. Tus datos no cambiaron: prueba con otro respaldo.".to_string()
        }
        ErrorAlmacen::Interno(detalle) => format!(
            "no se pudo recuperar el respaldo. Revisa que puedas leer '{}'. \
             Detalle: {detalle}",
            respaldo.display()
        ),
        otro => format!("no se pudo recuperar el respaldo. {otro}"),
    })?;
    if datos.prueba {
        decir(
            "Respaldo recuperado. Abre con: getfactura --prueba, y entra de nuevo. Antes de hacer \
             más documentos, el programa pide el último folio que usaste de cada tipo.",
        );
    } else {
        decir("Respaldo recuperado. Abre getfactura y entra de nuevo.");
    }
    if !hecho.con_huella {
        decir(
            "Este respaldo no trae huella: no se puede asegurar que sus datos estén iguales. \
             Revísalos antes de seguir.",
        );
    }
    if let Some(anterior) = hecho.anterior {
        decir(&format!(
            "Los datos que había quedaron en '{}'.",
            anterior.display()
        ));
    }
    Ok(())
}

pub fn cambiar_clave(datos: &Datos, usuario: &str) -> Result<(), String> {
    let ruta = datos.ruta();
    // `abrir` crearía una base vacía. Un enlace roto sí llega hasta ahí: lo explica mejor.
    let enlace_roto = ruta.ancestors().any(|r| r.is_symlink() && !r.exists());
    if !ruta.exists() && !enlace_roto {
        return Err(sin_datos(datos));
    }
    let base = datos.abrir().map_err(|error| explicar(&ruta, error))?;
    // No se repite lo escrito: alguien pudo poner ahí su clave.
    let no_existe = || "ese usuario no existe. Escríbelo igual que al entrar.".to_string();
    let cuenta = base.usuario_y_clave(usuario);
    if cuenta.map_err(|error| explicar(&ruta, error))?.is_none() {
        return Err(no_existe());
    }

    let clave = if io::stdin().is_terminal() {
        leer_sin_mostrar()
    } else {
        leer_linea()
    }?;
    validar_clave(&clave).map_err(|error| error.mensaje)?;
    let hash = claves::calcular(clave.as_bytes())?;
    base.cambiar_clave(usuario, &hash)
        .map_err(|error| match error {
            ErrorAlmacen::NoEncontrado => no_existe(),
            ErrorAlmacen::SinEspacio(_) | ErrorAlmacen::DiscoNoResponde(_) => {
                ErrorMotor::from(error).al_guardar().mensaje
            }
            otro => explicar(&ruta, otro),
        })?;
    decir("Clave cambiada. Hay que entrar de nuevo con la clave nueva.");
    Ok(())
}

const NO_CAMBIO: &str = "No se cambió nada.";

/// Levanta la pausa de la base de prueba. Pregunta por todos los folios que conoce, y antes de
/// confirmar dice cuáles se saltan.
pub fn reanudar(datos: &Datos) -> Result<(), String> {
    let ruta = datos.ruta();
    if !ruta.exists() {
        return Err(sin_datos(datos));
    }
    let base = datos.abrir().map_err(|error| explicar(&ruta, error))?;
    let motor = Motor::nuevo(Arc::new(base));
    let falla = |error: ErrorMotor| match error.detalle {
        Some(detalle) => format!("{} Detalle: {detalle}", error.mensaje),
        None => error.mensaje,
    };
    let pausa = motor.pausa_del_equipo().map_err(falla)?;
    decir(&pausa.mensaje);
    let mut dichos = Vec::new();
    for conocido in pausa.conocidos {
        let (nombre, rut, minimo) = (conocido.nombre, conocido.rut, conocido.folio);
        let pregunta =
            format!("Último folio de {nombre} del RUT {rut}, {minimo} o más (0 es ninguno): ");
        let folio = loop {
            let folio = preguntar(&pregunta)?.parse().ok();
            if let Some(folio) = folio.filter(|folio| *folio >= minimo) {
                break folio;
            }
        };
        dichos.push(FolioDicho {
            rut,
            tipo: conocido.tipo,
            folio,
        });
    }
    // La copia puede ser de antes de pedir folios de ese tipo.
    loop {
        let otro = preguntar(
            "Si usaste otro tipo que no salió aquí, escribe RUT, tipo y último folio, como \
             11111111-1 61 25. Si no, aprieta Enter: ",
        )?;
        if otro.is_empty() {
            break;
        }
        let partes: Vec<&str> = otro.split_whitespace().collect();
        if let [rut, tipo, folio] = partes[..]
            && let (Ok(tipo), Ok(folio)) = (tipo.parse(), folio.parse())
        {
            dichos.push(FolioDicho {
                rut: rut.to_string(),
                tipo,
                folio,
            });
        }
    }
    let ahora = ahora_local().map_err(|error| falla(error.into()))?;
    let antes = motor.reanudar_en_el_equipo(&dichos, false, ahora);
    let antes = antes.map_err(|error| format!("{} {NO_CAMBIO}", falla(error)))?;
    decir("Estos folios ya no se van a usar aquí:");
    for salto in &antes.se_saltan {
        let (nombre, rut) = (salto.nombre, &salto.rut);
        decir(&format!(
            "  {nombre} del RUT {rut}: del {} al {}",
            salto.desde, salto.hasta
        ));
    }
    if antes.se_saltan.is_empty() {
        decir("  ninguno");
    }
    let confirma = preguntar("Escribe sí para reanudar: ")?.to_lowercase();
    if !["sí", "si"].contains(&confirma.as_str()) {
        return Err(NO_CAMBIO.into());
    }
    motor
        .reanudar_en_el_equipo(&dichos, true, ahora)
        .map_err(falla)?;
    decir("Listo: ya se pueden hacer documentos de prueba. Abre con: getfactura --prueba");
    Ok(())
}

/// Lo que se escribe, sin espacios a los lados.
fn preguntar(pregunta: &str) -> Result<String, String> {
    let sin_respuesta = |_| format!("faltó una respuesta. {NO_CAMBIO}");
    let mut salida = io::stdout();
    write!(salida, "{pregunta}")
        .and_then(|()| salida.flush())
        .map_err(sin_respuesta)?;
    let mut linea = String::new();
    let leido = io::stdin().lock().take(4096).read_line(&mut linea);
    if leido.map_err(sin_respuesta)? == 0 {
        return Err(sin_respuesta(ErrorKind::UnexpectedEof.into()));
    }
    Ok(linea.trim().to_string())
}

fn sin_datos(datos: &Datos) -> String {
    format!(
        "no hay datos de {} en '{}'. Si están en otra carpeta, indícala con --datos. \
         Si están en otro disco, conéctalo.",
        if datos.prueba { "prueba" } else { "getfactura" },
        datos.carpeta.display()
    )
}

/// Si nadie lee la salida, la orden igual quedó hecha.
fn decir(texto: &str) {
    let _ = writeln!(io::stdout(), "{texto}");
}

/// Una línea, sin su final. Los espacios cuentan.
fn leer_linea() -> Result<String, String> {
    // Una clave tiene hasta 128 caracteres: esto sobra, y nadie llena la memoria.
    let mut linea = Vec::new();
    io::stdin()
        .lock()
        .take(4096)
        .read_until(b'\n', &mut linea)
        .map_err(|error| format!("no se pudo leer la clave: {error}"))?;
    let linea = linea.strip_suffix(b"\n").unwrap_or(&linea);
    let linea = linea.strip_suffix(b"\r").unwrap_or(linea);
    String::from_utf8(linea.to_vec()).map_err(|_| "la clave debe ser texto UTF-8.".to_string())
}

/// Apaga el eco de la terminal mientras se escribe, y lo repone también con Ctrl+C o Ctrl+\\.
#[tokio::main(flavor = "current_thread")]
async fn leer_sin_mostrar() -> Result<String, String> {
    let cierre = pedido_de_cierre()?;
    let mut abandono = signal(SignalKind::quit())
        .map_err(|error| format!("no se pudo preparar la terminal: {error}"))?;
    if !eco("-echo") {
        let _ = eco("echo");
        return Err("no se pudo ocultar la clave en esta terminal: no se cambió nada.".into());
    }
    eprint!("Escribe la clave nueva y aprieta Enter (no se verá): ");
    // En un hilo suelto: si se cancela, el programa termina sin esperar la línea.
    let (avisa, aviso) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || avisa.send(leer_linea()));
    let cancelada = || Err("no se cambió la clave.".to_string());
    let clave = tokio::select! {
        leida = aviso => leida.unwrap_or_else(|_| cancelada()),
        () = cierre => cancelada(),
        _ = abandono.recv() => cancelada(),
    };
    let _ = eco("echo");
    eprintln!();
    clave
}

fn eco(modo: &str) -> bool {
    Command::new("stty")
        .arg(modo)
        .status()
        .is_ok_and(|estado| estado.success())
}
