//! Programas ajenos que revisan lo nuestro. Si falta uno, la prueba falla y lo dice.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre un programa con `entrada` y devuelve si terminó bien, su salida y sus avisos.
pub fn correr(programa: &str, opciones: &[&str], entrada: &[u8]) -> (bool, Vec<u8>, String) {
    let mut hijo = Command::new(programa)
        .args(opciones)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("esta prueba necesita {programa}: {error}"));
    let mut escribir = hijo.stdin.take().expect("entrada");
    let entrada = entrada.to_vec();
    let hilo = std::thread::spawn(move || {
        // Quien no lee su entrada la cierra antes; no es una falla.
        let _ = escribir.write_all(&entrada);
    });
    let salida = hijo.wait_with_output().expect("esperar");
    hilo.join().expect("hilo");
    let avisos = String::from_utf8_lossy(&salida.stderr).into_owned();
    (salida.status.success(), salida.stdout, avisos)
}

pub fn openssl(opciones: &[&str], entrada: &[u8]) -> Vec<u8> {
    let (bien, salida, avisos) = correr("openssl", opciones, entrada);
    assert!(bien, "openssl {opciones:?}: {avisos}");
    salida
}

/// Los archivos del SII no van en el repositorio: se bajan de su sitio y se comprueba su suma.
fn bajar_del_sii() {
    static UNA_VEZ: std::sync::Once = std::sync::Once::new();
    UNA_VEZ.call_once(|| {
        let guion = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../herramientas/bajar-sii.py");
        let salida = std::process::Command::new("python3")
            .arg("-I")
            .arg(guion)
            .status();
        assert!(
            salida.is_ok_and(|s| s.success()),
            "faltan los archivos del SII y no se pudieron bajar (lo de arriba dice por qué): esta prueba no pasa sin ellos"
        );
    });
}

pub fn esquema(nombre: &str) -> PathBuf {
    bajar_del_sii();
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("esquemas")
        .join(nombre)
}

/// `Err` con lo que reclama xmllint.
pub fn xmllint(xml: &[u8], nombre: &str) -> Result<(), String> {
    let esquema = esquema(nombre);
    let ruta = esquema.to_str().expect("ruta");
    let (bien, _, avisos) = correr(
        "xmllint",
        &["--nonet", "--noout", "--schema", ruta, "-"],
        xml,
    );
    if bien { Ok(()) } else { Err(avisos) }
}

/// `--lax-key-search` existe desde xmlsec 1.3, y ahí hace falta. La 1.2 ya busca así y no la conoce.
fn busqueda_laxa() -> &'static [&'static str] {
    let version = Command::new("xmlsec1").arg("--version").output();
    let version = version.expect("esta prueba necesita xmlsec1").stdout;
    if version.starts_with(b"xmlsec1 1.2.") {
        &[]
    } else {
        &["--lax-key-search"]
    }
}

/// Revisa con xmlsec1 la firma que cuelga de `padre`, con la llave de `certificado` (DER).
pub fn xmlsec1(xml: &[u8], padre: &str, certificado: &[u8]) -> Result<(), String> {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let ruta = |nombre: &str, datos: &[u8]| {
        let ruta = carpeta.path().join(nombre);
        std::fs::write(&ruta, datos).expect("escribir");
        ruta.display().to_string()
    };
    let (xml, certificado) = (ruta("xml", xml), ruta("certificado", certificado));
    let firma = format!("//*[local-name()='{padre}']/*[local-name()='Signature']");
    let opciones = [
        &["--verify"],
        busqueda_laxa(),
        &[
            "--pubkey-cert-der",
            &certificado,
            "--id-attr:ID",
            "http://www.sii.cl/SiiDte:Documento",
            "--id-attr:ID",
            "http://www.sii.cl/SiiDte:SetDTE",
            "--node-xpath",
            &firma,
            &xml,
        ],
    ]
    .concat();
    let (bien, _, avisos) = correr("xmlsec1", &opciones, b"");
    if bien { Ok(()) } else { Err(avisos) }
}

/// Un certificado que hizo openssl y se firma solo, con una llave creada ahora: los dos en DER.
pub fn certificado_ajeno(sujeto: &str) -> (Vec<u8>, Vec<u8>) {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let ruta = |nombre: &str| carpeta.path().join(nombre).display().to_string();
    let (llave, der) = (ruta("llave.der"), ruta("certificado.der"));
    let crear = "req -x509 -newkey rsa:2048 -nodes -keyform DER -outform DER";
    let mut opciones: Vec<_> = crear.split(' ').collect();
    opciones.extend(["-keyout", &llave, "-out", &der, "-subj", sujeto]);
    openssl(&opciones, b"");
    let privada = openssl(
        &[
            "pkcs8", "-topk8", "-nocrypt", "-outform", "DER", "-in", &llave,
        ],
        b"",
    );
    (std::fs::read(der).expect("certificado"), privada)
}
