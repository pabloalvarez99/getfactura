//! `--abrir`: el navegador, y saber si getfactura ya está abierto. Sección 10 del contrato.
//!
//! El servidor anota su puerto junto a la base y deja un candado sobre esa nota mientras
//! atiende. Sin el candado la nota es vieja, y en ese puerto puede haber otros datos.
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn direccion(puerto: u16) -> String {
    format!("http://127.0.0.1:{puerto}")
}

/// Sigue los enlaces, igual que el candado.
fn anotacion(base: &Path) -> PathBuf {
    let real = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let mut nombre = real.into_os_string();
    nombre.push(".puerto");
    nombre.into()
}

/// La nota de este servidor, con su candado. Se suelta a propósito: no basta cerrar el archivo,
/// porque un programa recién lanzado tiene, hasta que parte, una copia de todo lo abierto.
pub struct Anotado(File);

impl Drop for Anotado {
    fn drop(&mut self) {
        // Si falla, queda lo de siempre: se suelta al cerrar el archivo.
        let _ = self.0.unlock();
    }
}

/// Anota el puerto y deja un candado sobre la nota: vale mientras no se suelte lo que devuelve.
///
/// La arma aparte y la pone de una vez. Así nadie la lee a medias, y quien mira la nota
/// anterior no tiene nada que ver con el candado de esta.
pub fn anotar_puerto(base: &Path, puerto: u16) -> std::io::Result<Anotado> {
    let nota = anotacion(base);
    let nueva = nota.with_added_extension("nueva");
    match fs::remove_file(&nueva) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut archivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&nueva)?;
    archivo.try_lock()?;
    writeln!(archivo, "{puerto}")?;
    if let Err(error) = fs::rename(&nueva, nota) {
        let _ = fs::remove_file(&nueva);
        return Err(error);
    }
    Ok(Anotado(archivo))
}

pub struct Nota {
    archivo: File,
    pub puerto: u16,
}

impl Nota {
    /// `None` si no hay o es vieja: su servidor ya no atiende, o el de ahora está partiendo.
    pub fn leer(base: &Path) -> Option<Nota> {
        let mut archivo = File::open(anotacion(base)).ok()?;
        let mut texto = String::new();
        (&mut archivo).take(8).read_to_string(&mut texto).ok()?;
        let puerto = texto.strip_suffix('\n')?.parse().ok()?;
        let nota = Nota { archivo, puerto };
        nota.vigente().then_some(nota)
    }

    /// Si el servidor que la escribió sigue atendiendo. Se mira con un candado compartido
    /// para que dos que miran a la vez no se confundan con un servidor.
    pub fn vigente(&self) -> bool {
        matches!(
            self.archivo.try_lock_shared(),
            Err(TryLockError::WouldBlock)
        )
    }
}

/// Si en ese puerto responde getfactura antes de ese momento.
pub fn responde(puerto: u16, hasta: Instant) -> bool {
    let queda = || hasta.saturating_duration_since(Instant::now());
    // Sin tiempo, los topes en cero dan error.
    let pedir = || -> std::io::Result<String> {
        let lugar = SocketAddr::from((Ipv4Addr::LOCALHOST, puerto));
        let mut conexion = TcpStream::connect_timeout(&lugar, queda())?;
        conexion.set_write_timeout(Some(queda()))?;
        write!(
            conexion,
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{puerto}\r\nConnection: close\r\n\r\n"
        )?;
        let (mut respuesta, mut parte) = (Vec::new(), [0; 1024]);
        while respuesta.len() < 4096 {
            conexion.set_read_timeout(Some(queda()))?;
            match conexion.read(&mut parte)? {
                0 => break,
                leidos => respuesta.extend_from_slice(&parte[..leidos]),
            }
        }
        Ok(String::from_utf8_lossy(&respuesta).into_owned())
    };
    let Ok(respuesta) = pedir() else { return false };
    let Some((inicio, cuerpo)) = respuesta.split_once("\r\n\r\n") else {
        return false;
    };
    let salud: serde_json::Value = serde_json::from_str(cuerpo).unwrap_or_default();
    inicio.starts_with("HTTP/1.1 200 ") && salud["estado"] == "ok" && salud["version"].is_string()
}

/// `false` si no se pudo. Un navegador que sigue abierto después de la espera está bien.
pub fn abrir(direccion: &str) -> bool {
    let hijo = Command::new("xdg-open")
        .arg(direccion)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Grupo propio: cerrar esta ventana o apretar Ctrl+C no cierra el navegador.
        .process_group(0)
        .spawn();
    let Ok(mut hijo) = hijo else { return false };
    for _ in 0..30 {
        match hijo.try_wait() {
            Ok(Some(estado)) => return estado.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return false,
        }
    }
    true
}

#[cfg(test)]
mod pruebas {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// Un hijo recién lanzado tiene, por un momento, una copia de todo lo abierto: también del
    /// candado. Al soltar la nota, nadie la toma por la de un servidor que atiende.
    #[test]
    fn la_nota_soltada_es_vieja_aunque_se_lancen_programas() {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let base = carpeta.path().join("getfactura.db");
        let sigue = AtomicBool::new(true);
        let vivas = std::thread::scope(|hilos| {
            for _ in 0..2 {
                hilos.spawn(|| {
                    while sigue.load(Ordering::Relaxed) {
                        Command::new("true").status().expect("true");
                    }
                });
            }
            let vivas = (0..2000)
                .filter(|_| {
                    drop(anotar_puerto(&base, 7373).expect("anotar"));
                    Nota::leer(&base).is_some()
                })
                .count();
            sigue.store(false, Ordering::Relaxed);
            vivas
        });
        assert_eq!(vivas, 0, "de 2000");
    }
}
