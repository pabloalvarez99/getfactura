//! Sin espacio en el disco y con el disco fallando, desde C. Sección 7 del contrato.
use super::*;

const LLENO: &str = "No queda espacio en el disco. Libera espacio y vuelve a intentarlo.";
const FALLA: &str = "No se pudo usar el disco. Revisa que esté bien y que le quede espacio.";
const NO_GUARDO: &str = "Lo último no quedó guardado.";
const NO_SE_SABE: &str = "No se sabe si lo último quedó guardado: vuelve a intentarlo.";

fn error(codigo: &str, mensaje: &str) -> Value {
    json!({"error": {"code": codigo, "message": mensaje}})
}

fn llenar(carpeta: &Path) -> Value {
    json!(format!("llenar:{}", carpeta.join("relleno").display()))
}

fn borrar(archivo: &Path) -> Value {
    json!(format!("borrar:{}", archivo.display()))
}

/// Los pasos, con la carpeta en un disco de 2 MB que existe solo para ese programa: es de
/// memoria y no pide permisos especiales.
fn en_disco_chico(carpeta: &Path, pasos: &[Value]) -> Vec<Value> {
    let montar = r#"mount -t tmpfs -o size=2m,mode=700 chico "$0" && exec "$@""#;
    let mut orden = Command::new("unshare");
    orden
        .args(["--user", "--map-root-user", "--mount", "sh", "-c", montar])
        .arg(carpeta)
        .arg(programa());
    terminar(orden, "respaldo", &carpeta.join("getfactura.db"), pasos).0
}

fn cliente(nombre: &str) -> Value {
    json!({"identificador": "22222222-2", "nombre": nombre, "actividad": "", "direccion": "",
        "localidad": "", "correo": "", "telefono": ""})
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: monta un disco chico"
)]
fn con_el_disco_lleno_se_dice_y_reintentar_no_duplica() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let carpeta = carpeta.path();
    let copia = carpeta.join("copia.respaldo");
    let empezar = pedido("empezar", json!({"empresa": empresa(), "clave": "e"}));
    let respaldar = pedido("respaldar", json!({"archivo": copia}));
    let resumen = pedido("resumen", json!({}));
    let respuestas = en_disco_chico(
        carpeta,
        &[
            json!("abrir"),
            guardar("primero", None),
            llenar(carpeta),
            guardar(&"n".repeat(900), Some(1)),
            empezar.clone(),
            respaldar.clone(),
            resumen.clone(),
            borrar(&carpeta.join("relleno")),
            guardar(&"n".repeat(900), Some(1)),
            empezar.clone(),
            empezar,
            respaldar,
            resumen,
        ],
    );
    let [
        guardado,
        sin_guardar,
        sin_empezar,
        sin_respaldar,
        igual,
        guardado_despues,
        empezado,
        repetido,
        respaldado,
        al_final,
    ] = &respuestas[..]
    else {
        panic!("{respuestas:?}")
    };
    assert_eq!(guardado["ok"]["version"], 1);
    let no_guardo = error("sin_espacio", &format!("{LLENO} {NO_GUARDO}"));
    assert_eq!(*sin_guardar, no_guardo);
    assert_eq!(*sin_empezar, no_guardo);
    // Los datos están guardados: solo faltó el respaldo.
    let texto = format!("No se pudo respaldar en '{}'. {LLENO}", copia.display());
    assert_eq!(*sin_respaldar, error("respaldo_no_disponible", &texto));
    assert_eq!(igual["ok"]["primer_borrador"], true);
    assert_eq!(guardado_despues["ok"]["version"], 2);
    assert!(empezado["ok"]["empresa"]["id"].is_string(), "{empezado}");
    assert_eq!(repetido, empezado);
    assert_eq!(*respaldado, json!({"ok": {}}));
    let empresas = json!([{"nombre": "Ejemplo SpA", "clientes": 0, "borradores": 1}]);
    assert_eq!(al_final["ok"]["empresas"], empresas);
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: monta un disco chico"
)]
fn abrir_con_el_disco_lleno_lo_dice_y_despues_abre() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let carpeta = carpeta.path();
    let respuestas = en_disco_chico(
        carpeta,
        &[
            llenar(carpeta),
            json!("abrir"),
            borrar(&carpeta.join("relleno")),
            json!("abrir"),
            pedido("inicio", json!({})),
        ],
    );
    let vacia = json!({"ok": {"empresas": [], "inicial": null}});
    assert_eq!(respuestas, [error("base_no_disponible", LLENO), vacia]);
}

/// Lo que solo lee no habla de lo guardado; lo que escribe, siempre.
pub fn compilar_falla(carpeta: &Path) -> PathBuf {
    let capa = carpeta.join("falla.so");
    let fuente = "../../tests/tests/disco/falla.c";
    let compilada = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .args([
            "-std=gnu11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-shared",
            "-fPIC",
            "-o",
        ])
        .arg(&capa)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(fuente))
        .arg("-ldl")
        .status();
    assert!(compilada.expect("compilador de C").success());
    capa
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "solo en Linux: usa LD_PRELOAD")]
fn si_el_disco_no_responde_tambien_se_dice() {
    let (carpeta, base) = base_nueva();
    let marca = carpeta.path().join("marca");
    let capa = compilar_falla(carpeta.path());
    let correr = |pasos: &[Value]| {
        let mut orden = Command::new(programa());
        orden
            .env("LD_PRELOAD", &capa)
            .env("FALLA_MARCA", &marca)
            .env("FALLA_BASE", &base);
        terminar(orden, "respaldo", &base, pasos).0
    };
    let marcar = json!(format!("crear:{}", marca.display()));
    let empezar = pedido("empezar", json!({"empresa": empresa(), "clave": "e"}));
    let empezado = &correr(&[json!("abrir"), empezar])[0]["ok"];
    let (e, b) = (&empezado["empresa"]["id"], "b");

    let leen = [
        pedido("inicio", json!({})),
        pedido("empresa", json!({"empresa_id": e})),
        pedido(
            "clientes",
            json!({"empresa_id": e, "buscar": "x", "pagina": 1}),
        ),
        pedido("cliente", json!({"empresa_id": e, "cliente_id": b})),
        pedido(
            "calcular_borrador",
            json!({"empresa_id": e, "borrador": json!({"descuento_global": null, "items": []})}),
        ),
        pedido(
            "borradores",
            json!({"empresa_id": e, "estado": null, "buscar": "x", "pagina": 1}),
        ),
        pedido("borrador", json!({"empresa_id": e, "borrador_id": b})),
        pedido("resumen", json!({})),
    ];
    let crear = pedido(
        "crear_cliente",
        json!({"empresa_id": e, "clave": "c", "cliente": cliente("Uno")}),
    );
    let escriben = [
        guardar("otro", None),
        pedido("empezar", json!({"empresa": empresa(), "clave": "otra"})),
        pedido("editar_empresa", json!({"empresa_id": e, "empresa": {}})),
        crear.clone(),
        pedido(
            "editar_cliente",
            json!({"empresa_id": e, "cliente_id": b, "cliente": {}}),
        ),
        pedido(
            "crear_borrador",
            json!({"empresa_id": e, "clave": "c", "borrador": borrador("")}),
        ),
        pedido(
            "editar_borrador",
            json!({"empresa_id": e, "borrador_id": b, "borrador": {}}),
        ),
        pedido(
            "cambiar_estado",
            json!({"empresa_id": e, "borrador_id": b, "cambio": {}}),
        ),
    ];
    for (pedidos, mensaje) in [
        (&leen, FALLA.to_string()),
        (&escriben, format!("{FALLA} {NO_SE_SABE}")),
    ] {
        for pedido in pedidos {
            // Recién abierta no tiene nada en memoria: hay que leerlo.
            let pasos = [
                json!("abrir"),
                marcar.clone(),
                pedido.clone(),
                borrar(&marca),
            ];
            let respuestas = correr(&pasos);
            assert_eq!(
                respuestas,
                [error("disco_no_responde", &mensaje)],
                "{pedido}"
            );
        }
    }

    let respuestas = correr(&[
        json!("abrir"),
        marcar.clone(),
        crear.clone(),
        borrar(&marca),
        crear.clone(),
        crear,
        pedido("resumen", json!({})),
        json!("cerrar"),
        marcar,
        json!("abrir"),
        borrar(&marca),
    ]);
    assert!(respuestas[1]["ok"]["id"].is_string(), "{}", respuestas[1]);
    assert_eq!(respuestas[1], respuestas[2]);
    assert_eq!(respuestas[3]["ok"]["empresas"][0]["clientes"], 1);
    assert_eq!(respuestas[4], error("base_no_disponible", FALLA));
}
