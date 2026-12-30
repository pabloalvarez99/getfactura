//! El envío está apagado: ni los servidores del SII ni TLS están en lo que se entrega.
use std::fs;
use std::path::{Path, PathBuf};

use getfactura_pruebas::binario;

const SERVIDORES: [&str; 2] = ["maullin", "palena"];
const TLS: [&str; 14] = [
    "rustls",
    "native-tls",
    "openssl",
    "boring",
    "schannel",
    "security-framework",
    "mbedtls",
    "wolfssl",
    "gnutls",
    "s2n",
    "webpki",
    "aws-lc",
    "ring",
    "tls",
];

fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn nombrados(bytes: &[u8]) -> Vec<&'static str> {
    // Sin los ceros se ve igual uno escrito en UTF-16.
    let limpio: Vec<u8> = bytes
        .iter()
        .filter(|b| **b != 0)
        .map(u8::to_ascii_lowercase)
        .collect();
    let esta = |nombre: &&str| limpio.windows(nombre.len()).any(|v| v == nombre.as_bytes());
    SERVIDORES
        .into_iter()
        .filter(|nombre| esta(nombre))
        .collect()
}

#[test]
fn los_servidores_del_sii_no_estan_en_el_binario() {
    assert_eq!(nombrados(b"https://Palena.sii"), ["palena"]);
    assert_eq!(nombrados(b"m\0a\0u\0l\0l\0i\0n\0"), ["maullin"]);
    revisar_entregado(&binario());
    let bytes = fs::read(binario()).expect("leer");
    for texto in DEL_ALMACEN {
        let esta = bytes.windows(texto.len()).any(|v| v == texto.as_bytes());
        assert!(!esta, "{texto}");
    }
}

/// El puente es lo que llevan las apps de Mac e iPhone.
#[test]
fn ni_en_el_puente() {
    revisar_entregado(&puente());
}

/// Lo que solo sabe `getfactura-envio`.
const DE_LA_RED: [&str; 3] = ["/cgi_dte/UPL/DTEUpload", "GetTokenFromSeed", "QueryEstDte"];
/// Lo que el almacén dice solo al enviar o al preguntar. Si algo del programa llegara a esas
/// funciones, estaría adentro. El puente sin enlazar las trae igual: ahí se mira ya enlazado, en
/// `crates/puente/tests/desde_c.rs`.
const DEL_ALMACEN: [&str; 5] = [
    "Las boletas todavía no se pueden enviar.",
    "Este documento no ha salido: no hay por qué preguntar.",
    "Ya se está enviando un documento de esta empresa.",
    "esa respuesta no es de esa pregunta",
    "SELECT sobre, huella FROM envios",
];

/// Que siga siendo el texto de verdad: uno que ya no está en el código no prueba nada.
#[test]
fn los_textos_del_envio_son_los_del_codigo() {
    let leer = |ruta: &str| fs::read_to_string(raiz().join(ruta)).expect(ruta);
    let codigo = leer("crates/storage/src/envios.rs") + &leer("crates/envio/src/mensajes.rs");
    for texto in DE_LA_RED.iter().chain(&DEL_ALMACEN) {
        assert!(codigo.contains(texto), "ya no está: {texto}");
    }
}

/// Ninguna ruta, orden ni acción nombra las funciones de envío del almacén. `salir` y `sobre` se
/// llaman como otras cosas, así que se busca `Momento`: sin uno no se las puede llamar.
#[test]
fn nada_de_lo_entregado_llama_al_envio() {
    const FUNCIONES: [&str; 5] = [
        "pedir_envio",
        "que_toca",
        "preguntar_ahora",
        "contestaron",
        "envio",
    ];
    let llama = |codigo: &str| -> Vec<&str> {
        let palabra = |c: char| c.is_alphanumeric() || c == '_';
        let con = |funcion: &&str| {
            codigo.match_indices(*funcion).any(|(i, _)| {
                let antes = codigo[..i].trim_end();
                let despues = &codigo[i + funcion.len()..];
                (antes.ends_with('.') || antes.ends_with("::")) && !despues.starts_with(palabra)
            })
        };
        let mut hay: Vec<&str> = FUNCIONES.into_iter().filter(con).collect();
        hay.extend(
            ["Momento", "getfactura_envio", "getfactura_sii_falso"]
                .iter()
                .filter(|c| codigo.contains(**c)),
        );
        hay
    };
    assert_eq!(llama("almacen\n    .que_toca(m)"), ["que_toca"]);
    assert_eq!(llama("Almacen::envio"), ["envio"]);
    assert_eq!(llama("almacen.salir(&t, Momento { hora })"), ["Momento"]);
    assert_eq!(llama("x.envios() y salir()"), [""; 0]);
    let mut vistos = 0;
    for parte in ["api", "motor", "puente"] {
        let mut quedan = vec![raiz().join("crates").join(parte).join("src")];
        while let Some(ruta) = quedan.pop() {
            if ruta.is_dir() {
                quedan.extend(
                    fs::read_dir(&ruta)
                        .expect("carpeta")
                        .map(|a| a.expect("a").path()),
                );
            } else if ruta.extension().is_some_and(|e| e == "rs") {
                vistos += 1;
                let codigo = fs::read_to_string(&ruta).expect("leer");
                assert_eq!(llama(&codigo), [""; 0], "{}", ruta.display());
            }
        }
    }
    assert!(vistos > 20, "{vistos}");
}

fn revisar_entregado(ruta: &Path) {
    let bytes = fs::read(ruta).expect("leer");
    let tiene = |texto: &[u8]| bytes.windows(texto.len()).any(|v| v == texto);
    assert!(tiene(b"www.sii.cl"), "se busca en otro archivo");
    assert_eq!(nombrados(&bytes), [""; 0], "{}", ruta.display());
    assert!(!tiene(b"SII FALSO DE GETFACTURA"), "{}", ruta.display());
    for texto in DE_LA_RED {
        assert!(!tiene(texto.as_bytes()), "{texto} en {}", ruta.display());
    }
}

/// La biblioteca más nueva. Según su versión, Cargo la deja junto a la prueba (`deps/`) o en una
/// carpeta hermana (`<huella>/out/`).
fn puente() -> PathBuf {
    let prueba = std::env::current_exe().expect("prueba");
    let junto = prueba.parent().expect("carpeta");
    let hermanas = junto.ancestors().nth(3).expect("carpeta").read_dir();
    let paquetes = hermanas.expect("leer").flatten();
    let huellas = paquetes.filter_map(|paquete| paquete.path().read_dir().ok());
    std::iter::once(junto.to_path_buf())
        .chain(
            huellas
                .flatten()
                .flatten()
                .map(|huella| huella.path().join("out")),
        )
        .filter_map(|carpeta| carpeta.read_dir().ok())
        .flatten()
        .map(|archivo| archivo.expect("archivo").path())
        .filter(|ruta| {
            let nombre = ruta.file_name().and_then(|nombre| nombre.to_str());
            nombre.is_some_and(|n| n.starts_with("libgetfactura_puente") && n.ends_with(".a"))
        })
        .max_by_key(|ruta| ruta.metadata().and_then(|datos| datos.modified()).ok())
        .expect("Falta el puente. Compílalo antes con: cargo test --locked --workspace --no-run")
}

#[test]
fn ni_en_el_codigo() {
    fn revisar(carpeta: &Path, vistos: &mut usize) {
        for archivo in fs::read_dir(carpeta).expect("carpeta") {
            let ruta = archivo.expect("archivo").path();
            let nombre = ruta
                .file_name()
                .expect("nombre")
                .to_string_lossy()
                .into_owned();
            if ruta.is_symlink() || nombre.starts_with('.') || nombre == "target" {
                continue;
            }
            if ruta.is_dir() {
                revisar(&ruta, vistos);
            } else {
                *vistos += 1;
                let bytes = fs::read(&ruta).expect("leer");
                assert_eq!(nombrados(&bytes), [""; 0], "{}", ruta.display());
            }
        }
    }
    let mut vistos = 0;
    revisar(&raiz().join("crates"), &mut vistos);
    revisar(&raiz().join("apps"), &mut vistos);
    assert!(vistos > 100, "{vistos}");
}

#[test]
fn no_hay_tls_en_ninguna_dependencia() {
    let lista = fs::read_to_string(raiz().join("Cargo.lock")).expect("Cargo.lock");
    let nombres = |lista: &str| -> Vec<String> {
        let nombres = lista
            .lines()
            .filter_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"'));
        nombres.map(String::from).collect()
    };
    // Solo leen y escriben datos con el formato de TLS: las usa `x509-cert`. No se conectan.
    const FORMATO: [&str; 2] = ["tls_codec", "tls_codec_derive"];
    let es_tls = |nombre: &String| {
        if FORMATO.contains(&&**nombre) {
            return false;
        }
        // `ring` y `tls` son también parte de otras palabras: van solas o entre guiones.
        TLS.iter()
            .any(|tls| nombre.starts_with(tls) && tls.len() > 4)
            || nombre.split(['-', '_']).any(|parte| TLS.contains(&parte))
    };
    let malos = |lista: &str| {
        nombres(lista)
            .into_iter()
            .filter(es_tls)
            .collect::<Vec<_>>()
    };
    let control =
        "name = \"rustls-pki-types\"\nname = \"tokio-tls\"\nname = \"ring\"\nname = \"string\"";
    assert_eq!(malos(control), ["rustls-pki-types", "tokio-tls", "ring"]);
    assert!(nombres(&lista).len() > 100);
    assert_eq!(malos(&lista), [""; 0]);
}
