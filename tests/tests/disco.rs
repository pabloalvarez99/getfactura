//! Sin espacio en el disco y con el disco fallando, en el programa real. Sección 7 del contrato.
//!
//! El disco lleno es de verdad: la prueba se corre a sí misma con un disco chico en memoria, que
//! existe solo para ella (`unshare`, sin permisos especiales). El disco que falla es una capa,
//! `disco/falla.c`.
#![cfg(target_os = "linux")]
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use getfactura_pruebas::*;
use serde_json::{Value, json};

const LLENO: &str = "No queda espacio en el disco. Libera espacio y vuelve a intentarlo.";
const FALLA: &str = "No se pudo usar el disco. Revisa que esté bien y que le quede espacio.";
const NO_GUARDO: &str = "Lo último no quedó guardado.";
const NO_SE_SABE: &str = "No se sabe si lo último quedó guardado: vuelve a intentarlo.";

/// Corre `prueba` de nuevo, dentro de un disco de 2 MB. Ahí adentro devuelve su carpeta.
fn en_disco_chico(prueba: &str) -> Option<PathBuf> {
    if let Some(carpeta) = std::env::var_os("GETFACTURA_DISCO_CHICO") {
        return Some(carpeta.into());
    }
    let carpeta = tempdir().expect("carpeta");
    let montar =
        r#"mount -t tmpfs -o size=2m,mode=700 chico "$GETFACTURA_DISCO_CHICO" && exec "$@""#;
    let salida = Command::new("unshare")
        .args([
            "--user",
            "--map-root-user",
            "--mount",
            "sh",
            "-c",
            montar,
            "sh",
        ])
        .arg(std::env::current_exe().expect("prueba"))
        .args(["--exact", prueba, "--nocapture"])
        .env("GETFACTURA_DISCO_CHICO", carpeta.path())
        .output()
        .expect("unshare");
    let dicho = String::from_utf8_lossy(&salida.stdout);
    assert!(
        salida.status.success() && dicho.contains("1 passed"),
        "{dicho}{}",
        String::from_utf8_lossy(&salida.stderr)
    );
    None
}

/// Ocupa todo lo que queda.
fn llenar(carpeta: &Path) {
    let mut relleno = fs::File::create(carpeta.join("relleno")).expect("relleno");
    for trozo in [4096, 1] {
        while relleno.write_all(&vec![1; trozo]).is_ok() {}
    }
}

fn vaciar(carpeta: &Path) {
    fs::remove_file(carpeta.join("relleno")).expect("vaciar");
}

fn preparar(puerto: u16) -> (Persona, String) {
    let ana = Persona::primera(puerto, "ana");
    let creada = ana.crear("/empresas", "e", &empresa("11111111-1", "Ejemplo"));
    let e = format!("/empresas/{}", id(&creada.json(201)));
    (ana, e)
}

fn cuantos(ana: &Persona, ruta: &str) -> usize {
    ana.ver(ruta)["datos"].as_array().expect("lista").len()
}

fn dicho(respuesta: &Respuesta) -> String {
    respuesta.error(507, "sin_espacio")
}

#[test]
fn con_el_disco_lleno_se_dice_y_reintentar_no_duplica() {
    let Some(carpeta) = en_disco_chico("con_el_disco_lleno_se_dice_y_reintentar_no_duplica") else {
        return;
    };
    let datos = &carpeta.join("datos");
    let programa = Programa::arrancar(datos);
    let (ana, e) = preparar(programa.puerto);
    let (clientes, borradores) = (format!("{e}/clientes"), format!("{e}/borradores"));
    let uno = ana
        .crear(&clientes, "uno", &ficha("22222222-2", "Uno"))
        .json(201);
    let guardado = ana
        .crear(&borradores, "b1", &borrador(&uno["id"]))
        .json(201);
    let suyo = format!("{borradores}/{}", id(&guardado));
    let mut edicion = borrador(&uno["id"]);
    edicion["notas"] = json!("n".repeat(900));
    let edicion = con(&edicion, "version", json!(1));

    llenar(&carpeta);
    let no_guardo = format!("{LLENO} {NO_GUARDO}");
    let dos = ficha("33333333-3", "Dos");
    let nuevo = borrador(&Value::Null);
    let calculo = json!({"descuento_global": null, "items": nuevo["items"]});
    assert_eq!(dicho(&ana.crear(&clientes, "dos", &dos)), no_guardo);
    assert_eq!(dicho(&ana.crear(&borradores, "b2", &nuevo)), no_guardo);
    assert_eq!(dicho(&ana.pedir("PUT", &suyo, Some(&edicion))), no_guardo);
    // Mirar, buscar y calcular siguen andando, y no quedó nada a medias.
    assert_eq!(cuantos(&ana, &format!("{clientes}?buscar=dos")), 0);
    assert_eq!(cuantos(&ana, &format!("{borradores}?buscar=uno")), 1);
    assert_eq!(ana.ver(&suyo), guardado);
    ana.pedir("POST", &format!("{e}/calculo"), Some(&calculo))
        .json(200);

    vaciar(&carpeta);
    let creado = ana.crear(&clientes, "dos", &dos).json(201);
    assert_eq!(ana.crear(&clientes, "dos", &dos).json(201), creado);
    let creado = ana.crear(&borradores, "b2", &nuevo).json(201);
    assert_eq!(ana.crear(&borradores, "b2", &nuevo).json(201), creado);
    ana.pedir("PUT", &suyo, Some(&edicion)).json(200);
    assert_eq!(cuantos(&ana, &clientes), 2);
    assert_eq!(cuantos(&ana, &borradores), 2);
}

#[test]
fn las_ordenes_dicen_que_falta_espacio() {
    let Some(carpeta) = en_disco_chico("las_ordenes_dicen_que_falta_espacio") else {
        return;
    };
    let datos = &carpeta.join("datos");
    let programa = Programa::arrancar(datos);
    let (ana, e) = preparar(programa.puerto);
    let fuera = tempdir().expect("fuera");
    let [bueno, chico] = [fuera.path(), &carpeta].map(|c| c.join("copia.respaldo"));
    let [bueno, chico] = [&bueno, &chico].map(|ruta| ruta.to_str().expect("ruta"));
    assert!(correr(datos, &["respaldar", bueno], "").status.success());

    llenar(&carpeta);
    let falla = |argumentos: &[&str], entrada: &str| {
        let salida = correr(datos, argumentos, entrada);
        assert_eq!(salida.status.code(), Some(1), "{salida:?}");
        String::from_utf8(salida.stderr).expect("texto")
    };
    let texto = format!("getfactura: No se pudo respaldar en '{chico}'. {LLENO}\n");
    assert_eq!(falla(&["respaldar", chico], ""), texto);
    // Al cerrar borra su `-wal` y deja un hueco.
    programa.cerrar();
    llenar(&carpeta);
    // Cerrado, SQLite no alcanza a crear su `-shm` y lo cuenta como falla del disco.
    let texto = format!("getfactura: No se pudo respaldar en '{chico}'. {FALLA}\n");
    assert_eq!(falla(&["respaldar", chico], ""), texto);
    let texto = format!("getfactura: no se pudo recuperar el respaldo. {LLENO}\n");
    assert_eq!(falla(&["restaurar", bueno], ""), texto);
    // Abrir una base nueva.
    let otra = &carpeta.join("otra");
    let sin_abrir = Programa::intentar(otra).err().expect("no hay espacio");
    assert!(
        sin_abrir.ends_with(&format!("getfactura: {LLENO}\n")),
        "{sin_abrir}"
    );
    // Una que ya existe tampoco: le falta su `-shm`.
    let sin_abrir = Programa::intentar(datos).err().expect("no hay espacio");
    assert!(
        sin_abrir.ends_with(&format!("getfactura: {FALLA}\n")),
        "{sin_abrir}"
    );

    vaciar(&carpeta);
    drop(Programa::arrancar(otra));
    let programa = Programa::arrancar(datos);
    let ana = Persona {
        puerto: programa.puerto,
        ..ana
    };
    assert_eq!(id(&ana.ver(&e)), e.rsplit('/').next().expect("id"));
    assert!(!Path::new(chico).exists());
}

/// Cómo arrancar el programa con `falla.c`: falla mientras exista `marca`.
fn con_capa(
    carpeta: &Path,
    datos: &Path,
    marca: &Path,
) -> impl Fn() -> Result<Programa, String> + use<> {
    let capa = carpeta.join("falla.so");
    let fuente = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/disco/falla.c");
    let compilada = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .args([
            "-std=gnu11",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-shared",
            "-fPIC",
        ])
        .args(["-U_FORTIFY_SOURCE", "-o"])
        .args([&capa, &fuente])
        .arg("-ldl")
        .status();
    assert!(compilada.expect("compilador de C").success());
    let (datos, marca) = (datos.to_path_buf(), marca.to_path_buf());
    move || {
        let mut orden = orden(&datos, &["--puerto", "0"]);
        orden
            .env("LD_PRELOAD", &capa)
            .env("FALLA_MARCA", &marca)
            .env("FALLA_BASE", datos.join("getfactura.db"));
        Programa::lanzar(&mut orden)
    }
}

/// Con el disco fallando no se le echa la culpa al espacio.
#[test]
fn si_el_disco_no_responde_tambien_se_dice() {
    let carpeta = tempdir().expect("carpeta");
    let (datos, marca) = (carpeta.path().join("datos"), carpeta.path().join("marca"));
    let con_capa = con_capa(carpeta.path(), &datos, &marca);
    let programa = con_capa().expect("arrancar");
    let (ana, e) = preparar(programa.puerto);
    let clientes = format!("{e}/clientes");
    // Recién abierto no tiene nada en memoria: todo lo que pida hay que leerlo.
    drop(programa);
    let programa = con_capa().expect("arrancar");
    let ana = Persona {
        puerto: programa.puerto,
        ..ana
    };

    fs::write(&marca, "").expect("marca");
    let dicho = |respuesta: Respuesta| respuesta.error(507, "disco_no_responde");
    let nuevo = ficha("22222222-2", "Uno");
    let buscar = format!("{clientes}?buscar=uno");
    assert_eq!(dicho(ana.pedir("GET", &buscar, None)), FALLA);
    assert_eq!(
        dicho(ana.crear(&clientes, "uno", &nuevo)),
        format!("{FALLA} {NO_SE_SABE}")
    );
    let sin_nada = json!({"descuento_global": null, "items": []});
    let calculo = ana.pedir("POST", &format!("{e}/calculo"), Some(&sin_nada));
    assert_eq!(dicho(calculo), FALLA);

    fs::remove_file(&marca).expect("marca");
    let creado = ana.crear(&clientes, "uno", &nuevo).json(201);
    assert_eq!(ana.crear(&clientes, "uno", &nuevo).json(201), creado);
    assert_eq!(cuantos(&ana, &clientes), 1);
    drop(programa);

    fs::write(&marca, "").expect("marca");
    let sin_abrir = con_capa().err().expect("no se puede leer");
    assert!(
        sin_abrir.ends_with(&format!("getfactura: {FALLA}\n")),
        "{sin_abrir}"
    );
}

/// Todo se escribió y falla lo último, asentarlo: el programa dice que falló, muere, y al abrir de
/// nuevo el cliente está. Por eso no se afirma que no quedó. Con la misma clave queda uno solo.
#[test]
fn si_falla_el_ultimo_paso_no_se_afirma_que_no_quedo() {
    let carpeta = tempdir().expect("carpeta");
    let (datos, marca) = (carpeta.path().join("datos"), carpeta.path().join("marca"));
    let con_capa = con_capa(carpeta.path(), &datos, &marca);
    let programa = con_capa().expect("arrancar");
    let (ana, e) = preparar(programa.puerto);
    let clientes = format!("{e}/clientes");
    let nuevo = ficha("22222222-2", "Uno");

    fs::write(&marca, "solo asentar").expect("marca");
    let falla = ana
        .crear(&clientes, "uno", &nuevo)
        .error(507, "disco_no_responde");
    assert_eq!(falla, format!("{FALLA} {NO_SE_SABE}"));
    assert_eq!(
        cuantos(&ana, &clientes),
        0,
        "el programa abierto no lo muestra"
    );
    programa.matar();
    fs::remove_file(&marca).expect("marca");

    let programa = con_capa().expect("arrancar");
    let ana = Persona {
        puerto: programa.puerto,
        ..ana
    };
    assert_eq!(cuantos(&ana, &clientes), 1, "había quedado guardado");
    let creado = ana.crear(&clientes, "uno", &nuevo).json(201);
    assert_eq!(ana.crear(&clientes, "uno", &nuevo).json(201), creado);
    assert_eq!(cuantos(&ana, &clientes), 1);
}
