//! El programa de verdad: sus órdenes y su API.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

use serde_json::Value;

use super::TOKEN;

/// Está en `target/debug`, más arriba que esta prueba. Cuánto más, depende de la versión de Cargo.
fn getfactura() -> PathBuf {
    let prueba = std::env::current_exe().expect("prueba");
    let nombre = format!("getfactura{}", std::env::consts::EXE_SUFFIX);
    let mut programas = prueba.ancestors().skip(1).map(|c| c.join(&nombre));
    programas
        .find(|ruta| ruta.is_file())
        .expect("Falta el programa. Compílalo antes con: cargo build --locked -p getfactura")
}

fn en(carpeta: &Path) -> Command {
    let mut orden = Command::new(getfactura());
    orden
        .env("HOME", carpeta)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_CACHE_HOME")
        .arg("--datos")
        .arg(carpeta);
    orden
}

pub fn orden(carpeta: &Path, argumentos: &[&str]) -> Output {
    en(carpeta).args(argumentos).output().expect("correr")
}

pub struct Servidor {
    hijo: Child,
    puerto: String,
}

pub struct Respuesta {
    pub estado: u16,
    pub repetida: bool,
    pub cuerpo: Value,
}

impl Servidor {
    pub fn arrancar(carpeta: &Path) -> Servidor {
        let mut hijo = en(carpeta)
            .args(["--puerto", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("arrancar");
        let mut linea = String::new();
        let mut salida = BufReader::new(hijo.stdout.take().expect("salida"));
        salida.read_line(&mut linea).expect("leer");
        let puerto = linea
            .strip_prefix("Abre http://127.0.0.1:")
            .and_then(|resto| resto.split(' ').next())
            .unwrap_or_default()
            .to_string();
        let servidor = Servidor { hijo, puerto };
        assert!(!servidor.puerto.is_empty(), "no arrancó: {linea}");
        servidor
    }

    pub fn pedir(
        &self,
        metodo: &str,
        ruta: &str,
        cuerpo: Option<&str>,
        clave: Option<&str>,
    ) -> Respuesta {
        let mut peticion = format!(
            "{metodo} /api/v1/empresas/{ruta} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
             Authorization: Bearer {TOKEN}\r\nConnection: close\r\n",
            self.puerto
        );
        if let Some(clave) = clave {
            peticion += &format!("Idempotency-Key: {clave}\r\n");
        }
        if let Some(cuerpo) = cuerpo {
            let largo = cuerpo.len();
            peticion += &format!("Content-Type: application/json\r\nContent-Length: {largo}\r\n");
        }
        peticion += "\r\n";
        peticion += cuerpo.unwrap_or_default();
        let direccion = format!("127.0.0.1:{}", self.puerto);
        let mut red = TcpStream::connect(direccion).expect("conectar");
        red.write_all(peticion.as_bytes()).expect("pedir");
        let mut respuesta = String::new();
        red.read_to_string(&mut respuesta).expect("respuesta");
        let (cabeza, cuerpo) = respuesta.split_once("\r\n\r\n").expect("cabeza");
        let estado = cabeza.split(' ').nth(1).and_then(|n| n.parse().ok());
        Respuesta {
            estado: estado.expect("estado"),
            repetida: cabeza.contains("idempotency-replayed: true"),
            cuerpo: serde_json::from_str(cuerpo).unwrap_or_else(|_| panic!("{respuesta}")),
        }
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let _ = self.hijo.kill();
        let _ = self.hijo.wait();
    }
}
