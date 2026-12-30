//! `--abrir` no puede mostrar los datos de otro ni otro programa.
use getfactura_pruebas::*;
use std::fs::{self, File, TryLockError};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Output, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Datos con la cuenta de Ana, ya cerrados.
fn ya_usados(puerto: u16) -> TempDir {
    let datos = tempdir().expect("datos");
    let programa = Programa::arrancar_en(datos.path(), puerto);
    Persona::primera(programa.puerto, "ana");
    assert_eq!(programa.cerrar().0.code(), Some(0));
    datos
}

/// Uno libre bajo los que reparte el sistema: así, al soltarlo, no lo recibe otra prueba.
fn puerto_apartado() -> u16 {
    let desde = 20_000 + u16::try_from(std::process::id() * 10 % 10_000).expect("puerto");
    let libre = |puerto: &u16| TcpListener::bind(("127.0.0.1", *puerto)).is_ok();
    (desde..30_100).find(libre).expect("puerto")
}

/// Una orden que no es un servidor y tiene los datos tomados: espera la clave.
struct Tomados(Child);

impl Tomados {
    fn tomar(datos: &Path) -> Tomados {
        let orden = orden(datos, &["cambiar-clave", "ana"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let tomados = Tomados(orden.expect("cambiar-clave"));
        let candado = File::open(datos.join("getfactura.db.candado")).expect("candado");
        let limite = Instant::now() + Duration::from_secs(20);
        while !matches!(candado.try_lock(), Err(TryLockError::WouldBlock)) {
            candado.unlock().expect("soltar");
            assert!(Instant::now() < limite, "no tomó los datos");
            std::thread::sleep(Duration::from_millis(50));
        }
        tomados
    }
}

impl Drop for Tomados {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Lo que respondió `--abrir` y lo que le pidió al navegador. El `xdg-open` es de mentira y
/// es el único programa del PATH: nunca se abre el navegador real.
fn abrir(datos: &Path, puerto: u16) -> (Output, String) {
    let navegador = tempdir().expect("navegador");
    let falso = navegador.path().join("xdg-open");
    let anota = "#!/bin/sh\necho \"$1\" >> \"${0%/*}/pedidos\"\n";
    fs::write(&falso, anota).expect("escribir");
    fs::set_permissions(&falso, fs::Permissions::from_mode(0o700)).expect("permiso");
    let salida = orden(datos, &["--abrir", "--puerto", &puerto.to_string()])
        .env("PATH", navegador.path())
        .stdin(Stdio::null())
        .output()
        .expect("abrir");
    let pedidos = fs::read_to_string(navegador.path().join("pedidos"));
    (salida, pedidos.unwrap_or_default())
}

#[test]
fn un_puerto_viejo_no_lleva_a_otros_datos() {
    let puerto = puerto_apartado();
    let mios = ya_usados(puerto);
    let ajenos = tempdir().expect("ajenos");
    let _otro = Programa::arrancar_en(ajenos.path(), puerto);
    let _tomados = Tomados::tomar(mios.path());
    let (salida, pedidos) = abrir(mios.path(), puerto);
    assert_eq!(pedidos, "", "abrió los datos de otro");
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
}

#[test]
fn otro_programa_en_el_puerto_no_se_abre() {
    let mios = ya_usados(0);
    let _tomados = Tomados::tomar(mios.path());
    let ajeno = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = ajeno.local_addr().expect("puerto").port();
    std::thread::spawn(move || {
        for conexion in ajeno.incoming() {
            let mut conexion = conexion.expect("conexión");
            let _ = conexion.read(&mut [0; 1024]);
            let _ = conexion.write_all(b"HTTP/1.1 200 OK\r\n\r\n{\"status\":\"ok\"}");
        }
    });
    let nota = mios.path().join("getfactura.db.puerto");
    fs::write(nota, format!("{puerto}\n")).expect("nota");
    let (salida, pedidos) = abrir(mios.path(), puerto);
    assert_eq!(pedidos, "", "abrió un programa ajeno");
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
}
