//! El computador se perdió y queda solo el respaldo: se recupera en otro, limpio.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use getfactura_pruebas::*;
use serde_json::{Value, json};

/// Como en el computador de una persona: sin `--datos`, y sin nada heredado de esta prueba.
fn en_casa(casa: &Path, argumentos: &[&str]) -> Command {
    let mut orden = Command::new(binario());
    orden.env_clear().env("HOME", casa).args(argumentos);
    orden.current_dir(casa);
    orden
}

fn abrir(casa: &Path) -> Programa {
    Programa::lanzar(&mut en_casa(casa, &["--puerto", "0"])).expect("arrancar")
}

fn bien(orden: &mut Command) -> String {
    let salida = orden.output().expect("correr");
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    String::from_utf8(salida.stdout).expect("texto")
}

/// Todas las páginas de una lista.
fn todos(persona: &Persona, ruta: &str) -> Vec<Value> {
    let mut lista = vec![];
    for pagina in 1.. {
        let union = if ruta.contains('?') { '&' } else { '?' };
        let datos = persona.ver(&format!("{ruta}{union}pagina={pagina}"));
        let datos = datos["datos"].as_array().expect("datos").clone();
        if datos.is_empty() {
            break;
        }
        lista.extend(datos);
    }
    lista
}

/// Todo lo que esa persona puede ver, por ruta. Los borradores traen sus totales.
fn todo(persona: &Persona) -> BTreeMap<String, Value> {
    let mut visto = BTreeMap::new();
    let mut ver = |ruta: String| {
        let valor = persona.ver(&ruta);
        visto.insert(ruta, valor.clone());
        valor
    };
    let empresas = ver("/empresas".into());
    for empresa in empresas["datos"].as_array().expect("empresas") {
        let e = format!("/empresas/{}", id(empresa));
        ver(e.clone());
        if empresa["rol"] == "dueno" {
            ver(format!("{e}/miembros"));
        }
        for cliente in todos(persona, &format!("{e}/clientes")) {
            ver(format!("{e}/clientes/{}", id(&cliente)));
        }
        for estado in ["borrador", "completo", "descartado"] {
            for borrador in todos(persona, &format!("{e}/borradores?estado={estado}")) {
                ver(format!("{e}/borradores/{}", id(&borrador)));
            }
        }
    }
    visto
}

fn archivos(carpeta: &Path) -> Vec<PathBuf> {
    let mut lista = vec![];
    for entrada in fs::read_dir(carpeta).expect("carpeta") {
        let ruta = entrada.expect("entrada").path();
        if ruta.is_dir() {
            lista.extend(archivos(&ruta));
        } else {
            lista.push(ruta);
        }
    }
    lista
}

#[test]
fn recuperar_en_un_computador_que_nunca_tuvo_getfactura() {
    let perdido = tempdir().expect("computador");
    let pendrive = tempdir().expect("pendrive");
    let respaldo = pendrive.path().join("mi respaldo ñ.db");
    let respaldo = respaldo.to_str().expect("ruta");

    let programa = abrir(perdido.path());
    let ana = Persona::primera(programa.puerto, "ana");
    let mut empresas = vec![];
    for (n, nombre) in ["Panadería Ñandú", "Taller"].iter().enumerate() {
        let rut_empresa = rut(76_000_000 + n as u32);
        let creada = ana.crear(
            "/empresas",
            &format!("e{n}"),
            &empresa(&rut_empresa, nombre),
        );
        let e = format!("/empresas/{}", id(&creada.json(201)));
        // Más de una página de clientes y de borradores.
        for i in 0..57_u32 {
            let datos = ficha(&rut(10_000_000 + i), &format!("Cliente {n}-{i} ñ 😀"));
            let cliente = ana.crear(&format!("{e}/clientes"), &format!("c{i}"), &datos);
            let cliente = cliente.json(201)["id"].clone();
            let mut lleno = borrador(&cliente);
            lleno["notas"] = json!(format!("primera línea\nsegunda {i} «ñ»"));
            lleno["items"][0]["cantidad"] = json!(format!("{}.25", i + 1));
            if i % 5 == 0 {
                lleno["items"] = json!([]);
            }
            let creado = ana.crear(&format!("{e}/borradores"), &format!("b{i}"), &lleno);
            let b = format!("{e}/borradores/{}", id(&creado.json(201)));
            let estado = match i % 5 {
                1 | 2 => "completo",
                3 => "descartado",
                _ => continue,
            };
            let cambio = json!({"estado":estado,"version":1});
            ana.pedir("POST", &format!("{b}/estado"), Some(&cambio))
                .json(200);
        }
        empresas.push(e);
    }
    // Beto solo ve la primera, y no manda.
    let beto = json!({"usuario":"beto","clave":CLAVE,"rol":"lector"});
    ana.pedir("POST", &format!("{}/miembros", empresas[0]), Some(&beto))
        .json(201);
    let antes = [&ana, &Persona::entrar(programa.puerto, "beto")].map(todo);
    assert!(antes[0].len() > 220, "{}", antes[0].len());
    assert!(antes[1].len() < antes[0].len());
    let totales = |visto: &BTreeMap<String, Value>| -> Vec<Value> {
        let totales = visto.values().map(|v| v["totales"]["total"].clone());
        totales.filter(|t| t.is_string()).collect()
    };
    assert_eq!(totales(&antes[0]).len(), 114);

    // Se respalda con el programa abierto. Después, ese computador deja de existir.
    bien(&mut en_casa(perdido.path(), &["respaldar", respaldo]));
    programa.matar();
    let ruta_perdida = perdido.path().to_str().expect("ruta").to_owned();
    perdido.close().expect("borrar");
    assert!(!Path::new(&ruta_perdida).exists());
    let bytes = fs::read(respaldo).expect("respaldo");

    let nuevo = tempdir().expect("computador");
    assert!(archivos(nuevo.path()).is_empty());
    let dicho = bien(&mut en_casa(nuevo.path(), &["restaurar", respaldo]));
    assert!(dicho.contains("Respaldo recuperado"), "{dicho}");
    assert!(!dicho.contains("Los datos que había"), "{dicho}");
    assert_eq!(fs::read(respaldo).expect("respaldo"), bytes);
    // Ni el respaldo hace falta después.
    pendrive.close().expect("borrar");

    let programa = abrir(nuevo.path());
    let puerto = programa.puerto;
    Persona { puerto, ..ana }
        .pedir("GET", "/empresas", None)
        .error(401, "sesion_requerida");
    let mala = json!({"usuario":"ana","clave":"esta no es la clave"});
    Persona::nadie(puerto)
        .pedir("POST", "/sesion", Some(&mala))
        .error(401, "credenciales_invalidas");
    let ana = Persona::entrar(puerto, "ana");
    let despues = [&ana, &Persona::entrar(puerto, "beto")].map(todo);
    for (antes, despues) in antes.iter().zip(&despues) {
        assert!(antes.keys().eq(despues.keys()));
        for (ruta, valor) in antes {
            assert_eq!(valor, &despues[ruta], "{ruta}");
        }
    }
    println!(
        "Recuperado: {} respuestas de ana y {} de beto iguales, con {} totales.",
        antes[0].len(),
        antes[1].len(),
        totales(&despues[0]).len()
    );

    // Se sigue trabajando, y nada recuerda al computador perdido.
    ana.crear(
        &format!("{}/borradores", empresas[1]),
        "nuevo",
        &borrador(&Value::Null),
    )
    .json(201);
    assert_eq!(programa.cerrar().0.code(), Some(0));
    let datos = nuevo.path().join(".local/share/getfactura");
    let modo = |ruta: &Path| fs::metadata(ruta).expect("datos").permissions().mode() & 0o777;
    assert_eq!(modo(&datos), 0o700);
    for archivo in archivos(nuevo.path()) {
        assert!(
            archivo.starts_with(&datos),
            "fuera de su carpeta: {archivo:?}"
        );
        assert_eq!(modo(&archivo), 0o600, "{archivo:?}");
        let bytes = fs::read(&archivo).expect("leer");
        let aparece = |texto: &str| bytes.windows(texto.len()).any(|v| v == texto.as_bytes());
        assert!(!aparece(&ruta_perdida), "{archivo:?}");
    }
}
