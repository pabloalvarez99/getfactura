//! El puente desde un programa en C, `prueba.c`, enlazado con la biblioteca de verdad.
mod disco;
mod documentos;
mod empresa;
mod recuperar;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use getfactura_storage::Almacen;
use serde_json::{Value, json};
use tempfile::TempDir;

/// La biblioteca que Cargo acaba de armar para esta prueba: la más nueva. Según su versión, Cargo
/// la deja junto a la prueba (`deps/`) o en una carpeta hermana (`<huella>/out/`).
fn biblioteca() -> PathBuf {
    let prueba = std::env::current_exe().expect("prueba");
    let junto = prueba.parent().expect("carpeta");
    let hermanas = junto.ancestors().nth(2).expect("carpeta").read_dir();
    let hermanas = hermanas.expect("leer").flatten();
    std::iter::once(junto.to_path_buf())
        .chain(hermanas.map(|huella| huella.path().join("out")))
        .filter_map(|carpeta| carpeta.read_dir().ok())
        .flatten()
        .map(|archivo| archivo.expect("archivo").path())
        .filter(|ruta| {
            let nombre = ruta.file_name().and_then(|nombre| nombre.to_str());
            nombre.is_some_and(|n| n.starts_with("libgetfactura_puente") && n.ends_with(".a"))
        })
        .max_by_key(|ruta| ruta.metadata().and_then(|datos| datos.modified()).ok())
        .expect("la biblioteca")
}

fn programa() -> &'static Path {
    static PROGRAMA: OnceLock<PathBuf> = OnceLock::new();
    PROGRAMA.get_or_init(|| compilar("prueba", &[]))
}

/// Queda siempre con ese nombre dentro de `target`. Se arma aparte y recién entonces toma su
/// lugar: así otra corrida a la vez nunca ve uno a medias, y la que ya lo usa sigue con el suyo.
/// En el simulador de iPhone no hay compilador: `apps/iphone/motor.sh` los deja listos.
fn compilar(nombre: &str, opciones: &[&str]) -> PathBuf {
    if let Some(listos) = std::env::var_os("GETFACTURA_PRUEBAS_C") {
        return Path::new(&listos).join(nombre);
    }
    let destino = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let carpeta = tempfile::tempdir_in(destino).expect("carpeta");
    let programa = carpeta.path().join("prueba");
    let compilador = std::env::var_os("CC").unwrap_or_else(|| "cc".into());
    let salida = Command::new(compilador)
        .args(["-std=c11", "-D_POSIX_C_SOURCE=200809L"])
        .args(["-Wall", "-Wextra", "-Werror"])
        .args(opciones)
        .arg("-o")
        .arg(&programa)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/prueba.c"))
        .arg(biblioteca())
        .args(["-lpthread", "-ldl", "-lm"])
        .output()
        .expect("compilador de C");
    let error = String::from_utf8_lossy(&salida.stderr);
    assert!(salida.status.success(), "{error}");
    let listo = destino.join(nombre);
    std::fs::rename(programa, &listo).expect("dejar el programa");
    listo
}

/// `prueba.c` llama a todo lo que ofrece el puente. Enlazado sin lo que nadie alcanza, como en una
/// app, no quedan las funciones de envío del almacén.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn nada_del_puente_alcanza_el_envio() {
    let sin_lo_que_sobra = if cfg!(target_os = "macos") {
        "-Wl,-dead_strip"
    } else {
        "-Wl,--gc-sections"
    };
    let bytes = std::fs::read(compilar("alcance", &[sin_lo_que_sobra])).expect("leer");
    let tiene = |texto: &str| bytes.windows(texto.len()).any(|v| v == texto.as_bytes());
    assert!(tiene("Falta decir el último folio"), "se busca en otro");
    let aqui = Path::new(env!("CARGO_MANIFEST_DIR"));
    let leer = |ruta: &str| std::fs::read_to_string(aqui.join(ruta)).expect(ruta);
    let (almacen, puente, prueba) = (
        leer("../storage/src/envios.rs"),
        leer("src/lib.rs"),
        leer("tests/prueba.c"),
    );
    for texto in [
        "Las boletas todavía no se pueden enviar.",
        "Este documento no ha salido: no hay por qué preguntar.",
        "Ya se está enviando un documento de esta empresa.",
        "esa respuesta no es de esa pregunta",
        "SELECT sobre, huella FROM envios",
    ] {
        assert!(almacen.contains(texto), "ya no está en el código: {texto}");
        assert!(!tiene(texto), "{texto}");
    }
    let ofrece = puente.split("extern \"C\" fn getfactura_").skip(1);
    let ofrece: Vec<&str> = ofrece.filter_map(|resto| resto.split('(').next()).collect();
    assert!(ofrece.len() >= 7, "{ofrece:?}");
    for nombre in ofrece {
        let llamada = format!("getfactura_{nombre}(");
        assert!(prueba.contains(&llamada), "prueba.c no llama a {nombre}");
    }
}

/// Las respuestas, una por línea, y lo que salió por la salida de errores.
fn correr(modo: &str, base: &Path, pedidos: &[Value]) -> (Vec<Value>, String) {
    correr_en(programa(), modo, base, pedidos)
}

fn correr_en(programa: &Path, modo: &str, base: &Path, pedidos: &[Value]) -> (Vec<Value>, String) {
    terminar(Command::new(programa), modo, base, pedidos)
}

/// `orden` ya trae el programa y lo que necesite para partir.
fn terminar(
    mut orden: Command,
    modo: &str,
    base: &Path,
    pedidos: &[Value],
) -> (Vec<Value>, String) {
    let casa = tempfile::tempdir().expect("casa");
    let salida = orden
        .arg(modo)
        .arg(base)
        .args(pedidos.iter().map(|pedido| match pedido {
            // Un texto va tal cual, para poder mandar lo torcido.
            Value::String(texto) => texto.clone(),
            otro => otro.to_string(),
        }))
        .env("HOME", casa.path())
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_CACHE_HOME")
        .output()
        .expect("correr");
    let error = String::from_utf8(salida.stderr).expect("texto");
    assert!(salida.status.success(), "{:?} {error}", salida.status);
    let respuestas = String::from_utf8(salida.stdout).expect("texto");
    let respuestas = respuestas
        .lines()
        .map(|linea| serde_json::from_str(linea).unwrap_or_else(|_| panic!("{linea}")))
        .collect();
    (respuestas, error)
}

fn base_nueva() -> (TempDir, PathBuf) {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let base = carpeta.path().join("getfactura.db");
    (carpeta, base)
}

/// Cierra la base y espera que su candado quede libre: un proceso que otra prueba esté lanzando
/// justo ahora lo hereda por un instante.
fn soltar(almacen: Almacen, base: &Path) {
    drop(almacen);
    let mut candado = base.as_os_str().to_owned();
    candado.push(".candado");
    let candado = std::fs::File::open(candado).expect("candado");
    candado.lock().expect("esperar");
    // Se suelta a mano por lo mismo: así también lo suelta quien lo haya heredado.
    candado.unlock().expect("soltar");
}

fn pedido(accion: &str, datos: Value) -> Value {
    json!({"accion": accion, "datos": datos})
}

fn items() -> Value {
    json!([{"descripcion": "Harina 25 kg", "cantidad": "3", "precio_unitario": "15990",
             "descuento": {"tipo": "porcentaje", "valor": "10"}, "impuesto": "iva"},
           {"descripcion": "Servicio exento", "cantidad": "1", "precio_unitario": "20000",
             "descuento": null, "impuesto": "exento"}])
}

fn borrador(notas: &str) -> Value {
    json!({"cliente_id": null, "fecha": "2026-12-24", "notas": notas, "descuento_global": "5",
        "items": items()})
}

fn guardar(notas: &str, version: Option<i64>) -> Value {
    let datos = json!({"pais": "CL", "borrador": borrador(notas), "version": version});
    pedido("guardar", datos)
}

fn empresa() -> Value {
    json!({"pais": "CL", "identificador": "11111111-1", "nombre": "Ejemplo SpA",
        "actividad": "Panadería", "direccion": "Calle Inventada 123", "localidad": "Ñuñoa",
        "correo": "", "telefono": ""})
}

#[track_caller]
fn es_error(respuesta: &Value, codigo: &str) {
    let error = &respuesta["error"];
    let mensaje = error["message"].as_str().expect("mensaje");
    assert!(!mensaje.is_empty());
    let esperado = json!({"error": {"code": codigo, "message": mensaje}});
    assert_eq!(*respuesta, esperado);
}

#[test]
fn recorrido_de_una_app() {
    let (_carpeta, base) = base_nueva();
    let inicio = pedido("inicio", json!({}));
    let calculo = json!({"items": items(), "descuento_global": "5"});
    let empezar = pedido("empezar", json!({"empresa": empresa(), "clave": "k-1"}));
    let pedidos = [
        inicio.clone(),
        pedido("calcular", json!({"pais": "CL", "borrador": calculo})),
        guardar("Ñandú «ají»", None),
        json!("-"),
        inicio.clone(),
        guardar("sin mirar", None),
        guardar("editado", Some(1)),
        empezar.clone(),
        empezar,
        json!("-"),
        inicio,
    ];
    let (respuestas, error) = correr("pedidos", &base, &pedidos);
    let [
        vacio,
        totales,
        guardado,
        abierto,
        choque,
        editado,
        empezado,
        repetido,
        final_,
    ] = &respuestas[..]
    else {
        panic!("{respuestas:?}");
    };
    assert_eq!(*vacio, json!({"ok": {"empresas": [], "inicial": null}}));
    assert_eq!(totales["ok"]["total"], "67807");
    let guardado = &guardado["ok"];
    assert_eq!(guardado["version"], 1);
    assert_eq!(guardado["contenido"], borrador("Ñandú «ají»"));
    assert_eq!(guardado["totales"], totales["ok"]);
    assert_eq!(
        *abierto,
        json!({"ok": {"empresas": [], "inicial": guardado}})
    );
    es_error(choque, "version_desactualizada");
    assert_eq!(editado["ok"]["version"], 2);

    let creada = &empezado["ok"];
    assert_eq!(creada["empresa"]["nombre"], "Ejemplo SpA");
    assert_eq!(creada["borrador"]["notas"], "editado");
    assert_eq!(creada["borrador"]["totales"], totales["ok"]);
    assert_eq!(repetido, empezado);
    let final_ = &final_["ok"];
    assert_eq!(final_["inicial"], Value::Null);
    assert_eq!(final_["empresas"].as_array().map(Vec::len), Some(1));
    assert_eq!(final_["empresas"][0]["id"], creada["empresa"]["id"]);
    assert_eq!(error, "");

    // La cuenta nunca sale.
    let almacen = Almacen::abrir(&base).expect("abrir");
    let yo = almacen.cuenta_local(1).expect("cuenta").id;
    assert!(!json!(respuestas).to_string().contains(&yo));
}

#[test]
fn punteros_nulos_y_textos_que_no_son_utf8() {
    let (_carpeta, base) = base_nueva();
    let (respuestas, error) = correr("raros", &base, &[]);
    assert_eq!(respuestas.len(), 5, "{respuestas:?}");
    for respuesta in &respuestas {
        es_error(respuesta, "json_invalido");
    }
    assert_eq!(error, "");
}

#[test]
fn lo_torcido_se_rechaza_sin_mostrar_datos() {
    let (_carpeta, base) = base_nueva();
    let con_id = pedido("inicio", json!({"usuario_id": "Rosa Secreta"}));
    let sin_version = json!({"pais": "CL", "borrador": borrador("Rosa Secreta")});
    let mal_item = json!({"descuento_global": null, "items": [{"descripcion": "Rosa Secreta",
        "cantidad": "0", "precio_unitario": "1", "descuento": null, "impuesto": "iva"}]});
    // Un campo repetido, como texto: `json!` se quedaría con el último.
    let repetido = |pedido: Value, campo: &str| {
        let campo = format!("\"{campo}\":");
        let pedido = pedido.to_string();
        assert_eq!(pedido.matches(&campo).count(), 1, "{pedido}");
        json!(pedido.replace(&campo, &format!("{campo}\"\",{campo}")))
    };
    let empezar = json!({"empresa": empresa(), "clave": "k"});
    let casos = [
        (repetido(guardar("", None), "notas"), "datos_invalidos"),
        (repetido(guardar("", None), "version"), "datos_invalidos"),
        (
            repetido(pedido("empezar", empezar), "nombre"),
            "datos_invalidos",
        ),
        (json!(""), "json_invalido"),
        (json!(r#"{"accion":"inicio","datos":{"#), "json_invalido"),
        (json!("[".repeat(100_000)), "json_invalido"),
        (json!(r#"["inicio",{}]"#), "datos_invalidos"),
        (json!({"accion": "inicio"}), "datos_invalidos"),
        (
            json!({"accion": "inicio", "datos": {}, "x": 1}),
            "datos_invalidos",
        ),
        (pedido("inicio", json!([])), "datos_invalidos"),
        (con_id, "datos_invalidos"),
        (pedido("guardar", sin_version), "datos_invalidos"),
        (
            pedido("calcular", json!({"pais": "CL", "borrador": []})),
            "datos_invalidos",
        ),
        (
            pedido("calcular", json!({"pais": "CL", "borrador": mal_item})),
            "cantidad_invalida",
        ),
        (
            pedido("empezar", json!({"empresa": empresa(), "clave": ""})),
            "clave_repeticion_invalida",
        ),
        (
            pedido("quitar_iva", json!({"pais": "XX", "con_iva": "119"})),
            "pais_no_soportado",
        ),
        (
            pedido("quitar_iva", json!({"pais": "CL", "con_iva": "$34.000"})),
            "precio_invalido",
        ),
        (
            pedido("quitar_iva", json!({"pais": "CL", "con_iva": 34000})),
            "datos_invalidos",
        ),
        (pedido("Rosa Secreta", json!({})), "ruta_no_existe"),
        (pedido("INICIO", json!({})), "ruta_no_existe"),
    ];
    let pedidos: Vec<Value> = casos.iter().map(|(pedido, _)| pedido.clone()).collect();
    let (respuestas, error) = correr("pedidos", &base, &pedidos);
    assert_eq!(respuestas.len(), casos.len());
    for (respuesta, (pedido, codigo)) in respuestas.iter().zip(&casos) {
        println!("{:.80}", pedido.to_string());
        es_error(respuesta, codigo);
    }
    let respuestas = json!(respuestas).to_string();
    assert!(!respuestas.contains("Secreta"));
    // Una app no sabe de encabezados.
    assert!(!respuestas.contains("encabezado") && !respuestas.contains("Idempotency"));
    assert_eq!(error, "");
}

#[test]
fn una_falla_interna_deja_su_detalle_afuera_y_sin_datos() {
    let (_carpeta, base) = base_nueva();
    let almacen = Almacen::abrir(&base).expect("abrir");
    let yo = almacen.cuenta_local(1).expect("cuenta").id;
    let malo = r#"{"notas":"Rosa Secreta"}"#;
    let guardado = almacen.guardar_inicial(&yo, "CL", malo, None, 1);
    guardado.expect("guardar");
    soltar(almacen, &base);
    let (respuestas, error) = correr("pedidos", &base, &[pedido("inicio", json!({}))]);
    es_error(&respuestas[0], "error_interno");
    assert!(error.contains("borrador inicial guardado"), "{error}");
    assert!(!respuestas[0].to_string().contains("borrador inicial"));
    assert!(
        !error.contains("Secreta") && !error.contains(&yo),
        "{error}"
    );
}

/// Los textos exactos que recibe la app, y que cada opción calza con `calcular`.
#[test]
fn quitar_el_iva_de_un_precio_acordado() {
    let (_carpeta, base) = base_nueva();
    let quitar = |texto: &str| pedido("quitar_iva", json!({"pais": "CL", "con_iva": texto}));
    let calcular = |precio: &str| {
        let item = json!({"descripcion": "Acordado", "cantidad": "1", "precio_unitario": precio,
            "descuento": null, "impuesto": "iva"});
        let borrador = json!({"items": [item], "descuento_global": null});
        pedido("calcular", json!({"pais": "CL", "borrador": borrador}))
    };
    let pedidos = [
        quitar("119000"),
        quitar("34000"),
        quitar("0"),
        quitar("-1"),
        quitar("1.5"),
        quitar("11900000000"),
        calcular("28571"),
        calcular("28572"),
        pedido("inicio", json!({})),
    ];
    let (respuestas, error) = correr("pedidos", &base, &pedidos);
    assert_eq!(error, "");
    let exacto = json!({"precio": "100000", "total": "119000"});
    assert_eq!(
        respuestas[0],
        json!({"ok": {"exacto": exacto, "cercanos": []}})
    );
    let cercanos = json!([{"precio": "28571", "total": "33999"},
        {"precio": "28572", "total": "34001"}]);
    assert_eq!(
        respuestas[1],
        json!({"ok": {"exacto": null, "cercanos": cercanos}})
    );
    for respuesta in &respuestas[2..6] {
        es_error(respuesta, "precio_invalido");
    }
    assert_eq!(respuestas[6]["ok"]["total"], "33999");
    assert_eq!(respuestas[7]["ok"]["total"], "34001");
    // No guarda nada.
    assert_eq!(
        respuestas[8],
        json!({"ok": {"empresas": [], "inicial": null}})
    );
}

#[test]
fn ocho_hilos_a_la_vez() {
    let (_carpeta, base) = base_nueva();
    let calculo = json!({"items": items(), "descuento_global": "5"});
    let pedidos = [
        pedido("calcular", json!({"pais": "CL", "borrador": calculo})),
        guardar("a la vez", None),
        pedido("empezar", json!({"empresa": empresa(), "clave": "una"})),
        pedido("inicio", json!({})),
    ];
    let (respuestas, error) = correr("hilos", &base, &pedidos);
    assert_eq!(respuestas.len(), 8 * 25);
    assert_eq!(error, "");
    for respuesta in &respuestas {
        if respuesta["ok"].is_null() {
            es_error(respuesta, "version_desactualizada");
        }
    }
    // Una sola clave: una sola empresa.
    let (respuestas, _) = correr("pedidos", &base, &pedidos[3..]);
    let empresas = respuestas[0]["ok"]["empresas"].as_array();
    assert_eq!(empresas.map(Vec::len), Some(1));
}

#[test]
fn si_no_abre_dice_por_que() {
    let (carpeta, base) = base_nueva();
    let sin_abrir = |base: &Path, pista: &str| {
        let (respuestas, error) = correr("pedidos", base, &[pedido("inicio", json!({}))]);
        assert_eq!(respuestas.len(), 1, "{respuestas:?}");
        es_error(&respuestas[0], "base_no_disponible");
        let mensaje = respuestas[0]["error"]["message"].as_str().expect("mensaje");
        assert!(mensaje.contains(pista), "{mensaje}");
        assert_eq!(error, "");
    };
    let almacen = Almacen::abrir(&base).expect("abrir");
    sin_abrir(&base, "Ciérralo primero");
    soltar(almacen, &base);
    let ajeno = carpeta.path().join("notas.txt");
    std::fs::write(&ajeno, "mis notas").expect("escribir");
    sin_abrir(&ajeno, "no es de getfactura");

    // Una base con otra cuenta no es de una app.
    let otra = carpeta.path().join("otra.db");
    let almacen = Almacen::abrir(&otra).expect("abrir");
    almacen.crear_primer_usuario("ana", "x", 1).expect("ana");
    soltar(almacen, &otra);
    let (respuestas, _) = correr("pedidos", &otra, &[]);
    es_error(&respuestas[0], "ya_configurado");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let cerrada = carpeta.path().join("cerrada");
        std::fs::create_dir(&cerrada).expect("crear");
        let permiso = |modo| std::fs::Permissions::from_mode(modo);
        std::fs::set_permissions(&cerrada, permiso(0o500)).expect("cerrar");
        sin_abrir(&cerrada.join("getfactura.db"), "No hay permiso");
        std::fs::set_permissions(&cerrada, permiso(0o700)).expect("abrir");
    }
}
