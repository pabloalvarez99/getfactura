//! Revisar y recuperar un respaldo desde una app. Contrato, sección 12.
use std::collections::BTreeMap;
use std::fs;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

use super::empresa::servidor::orden;
use super::*;

type Foto = BTreeMap<PathBuf, Vec<u8>>;

/// Todo lo que hay en una carpeta, byte por byte, salvo los candados: están siempre vacíos.
fn foto(carpeta: &Path) -> Foto {
    fs::read_dir(carpeta)
        .expect("carpeta")
        .map(|archivo| archivo.expect("archivo").path())
        .filter(|ruta| !ruta.ends_with("getfactura.db.candado"))
        .filter(|ruta| !ruta.ends_with("getfactura.db.nueva-revision.candado"))
        .map(|ruta| (ruta.clone(), fs::read(&ruta).unwrap_or_default()))
        .collect()
}

fn paso(que: &str, ruta: &Path) -> Value {
    json!(format!("{que}:{}", ruta.display()))
}

fn pasos(base: &Path, pasos: &[Value]) -> Vec<Value> {
    let (respuestas, error) = correr("respaldo", base, pasos);
    assert_eq!(error, "");
    respuestas
}

/// Con la ruta real, que es la que responde el programa: en Mac la temporal está tras un enlace.
fn temporal() -> TempDir {
    let carpeta = std::env::temp_dir().canonicalize().expect("temporal");
    tempfile::tempdir_in(carpeta).expect("carpeta")
}

/// Una app con datos «viejos», cortada: lo último está solo en el `-wal`. Y un respaldo de otra,
/// con una empresa, un cliente y tres borradores, uno descartado.
struct Escena {
    carpeta: TempDir,
    datos: PathBuf,
    base: PathBuf,
    respaldo: PathBuf,
    ultimo_cambio: Value,
}

fn escena() -> Escena {
    let carpeta = temporal();
    let datos = carpeta.path().join("datos");
    let origen = carpeta.path().join("origen");
    for carpeta in [&datos, &origen] {
        fs::create_dir(carpeta).expect("crear");
        solo_mia(carpeta);
    }
    let base = datos.join("getfactura.db");
    dejar_vieja(&base);

    let otra = origen.join("getfactura.db");
    let empezar = pedido("empezar", json!({"empresa": empresa(), "clave": "1"}));
    let creada = &pasos(&otra, &[json!("abrir"), guardar("nueva", None), empezar])[1]["ok"];
    let id = creada["empresa"]["id"].as_str().expect("id");
    let cliente = json!({"identificador": "22222222-2", "nombre": "Almacén Ñandú",
        "actividad": "", "direccion": "", "localidad": "", "correo": "", "telefono": ""});
    let nuevo = |clave: &str| {
        let datos = json!({"empresa_id": id, "clave": clave, "borrador": borrador("nota")});
        pedido("crear_borrador", datos)
    };
    let cambio = json!({"estado": "descartado", "version": 1});
    let cambiar = json!({"empresa_id": id, "borrador_id": creada["borrador"]["id"],
        "cambio": cambio});
    let respaldo = carpeta.path().join("Mi respaldo ñ.respaldo");
    let hechos = pasos(
        &otra,
        &[
            json!("abrir"),
            pedido(
                "crear_cliente",
                json!({"empresa_id": id, "clave": "c", "cliente": cliente}),
            ),
            nuevo("a"),
            nuevo("b"),
            pedido("cambiar_estado", cambiar),
            pedido("respaldar", json!({"archivo": respaldo})),
        ],
    );
    for hecho in &hechos {
        assert!(hecho["error"].is_null(), "{hecho}");
    }
    Escena {
        ultimo_cambio: hechos[3]["ok"]["actualizado_en"].clone(),
        carpeta,
        datos,
        base,
        respaldo,
    }
}

fn solo_mia(carpeta: &Path) {
    #[cfg(unix)]
    permisos(carpeta, 0o700);
    #[cfg(not(unix))]
    let _ = carpeta;
}

#[cfg(unix)]
fn permisos(ruta: &Path, modo: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(ruta, fs::Permissions::from_mode(modo)).expect("permisos");
}

fn dejar_vieja(base: &Path) {
    let viva = temporal();
    let viva = viva.path().join("getfactura.db");
    let almacen = Almacen::abrir(&viva).expect("abrir");
    let yo = almacen.cuenta_local(1).expect("cuenta").id;
    let contenido = borrador("vieja").to_string();
    let guardado = almacen.guardar_inicial(&yo, "CL", &contenido, None, 1);
    guardado.expect("guardar");
    for sufijo in ["", "-wal"] {
        fs::copy(junto_a(&viva, sufijo), junto_a(base, sufijo)).expect("copiar");
    }
}

fn junto_a(ruta: &Path, sufijo: &str) -> PathBuf {
    let mut nombre = ruta.as_os_str().to_owned();
    nombre.push(sufijo);
    nombre.into()
}

/// Abre la app y dice de quién son los datos. Tienen que estar enteros.
fn cual(base: &Path) -> &'static str {
    let inicio = &pasos(base, &[json!("abrir"), pedido("inicio", json!({}))])[0]["ok"];
    if inicio["inicial"].is_null() {
        assert_eq!(inicio["empresas"][0]["nombre"], "Ejemplo SpA", "{inicio}");
        let id = &inicio["empresas"][0]["id"];
        let todos = json!({"empresa_id": id, "estado": null, "buscar": "", "pagina": 1});
        let lista = &pasos(base, &[json!("abrir"), pedido("borradores", todos)])[0]["ok"];
        assert_eq!(lista["datos"].as_array().map(Vec::len), Some(2), "{lista}");
        "nueva"
    } else {
        assert_eq!(inicio["inicial"]["contenido"], borrador("vieja"));
        "vieja"
    }
}

#[test]
fn se_revisa_y_se_recupera() {
    let e = escena();
    let bytes = fs::read(&e.respaldo).expect("leer");
    let antes = foto(&e.datos);
    let trae = json!({"ok": {
        "empresas": [{"nombre": "Ejemplo SpA", "clientes": 1, "borradores": 3}],
        "primer_borrador": false, "ultimo_cambio": e.ultimo_cambio, "con_huella": true}});
    let revisar = paso("revisar", &e.respaldo);
    assert_eq!(
        pasos(&e.base, &[revisar.clone(), revisar]),
        [trae.clone(), trae]
    );
    assert!(foto(&e.datos) == antes, "revisar cambió algo");

    // En un disco de solo lectura también sirve.
    #[cfg(unix)]
    permisos(&e.respaldo, 0o400);
    let hecho = &pasos(&e.base, &[paso("recuperar", &e.respaldo)])[0]["ok"];
    let anterior = PathBuf::from(hecho["anterior"].as_str().expect("anterior"));
    assert_eq!(*hecho, json!({"anterior": anterior, "con_huella": true}));
    assert_eq!(
        foto(&e.datos).into_keys().collect::<Vec<_>>(),
        [e.base.clone(), anterior.clone()]
    );
    assert!(fs::read(&e.respaldo).expect("leer") == bytes);
    assert_eq!(cual(&e.base), "nueva");

    // La anterior es un respaldo sin huella: se puede volver atrás.
    let [visto, hecho] = &pasos(
        &e.base,
        &[paso("revisar", &anterior), paso("recuperar", &anterior)],
    )[..] else {
        panic!("dos respuestas");
    };
    assert_eq!(
        *visto,
        json!({"ok": {"empresas": [], "primer_borrador": true,
            "ultimo_cambio": "1970-01-01T00:00:01Z", "con_huella": false}})
    );
    assert_eq!(hecho["ok"]["con_huella"], false);
    assert_eq!(cual(&e.base), "vieja");
}

/// Lo que dice la app de su base es lo mismo que dirá después de su respaldo.
#[test]
fn el_resumen_calza_con_el_respaldo() {
    let carpeta = temporal();
    let base = carpeta.path().join("getfactura.db");
    let comparar = |nombre: &str| {
        let respaldo = carpeta.path().join(nombre);
        let respuestas = pasos(
            &base,
            &[
                json!("abrir"),
                pedido("resumen", json!({})),
                pedido("respaldar", json!({"archivo": respaldo})),
                paso("revisar", &respaldo),
            ],
        );
        let resumen = respuestas[0]["ok"].clone();
        let mut con_huella = resumen.clone();
        con_huella["con_huella"] = json!(true);
        assert_eq!(respuestas[2], json!({"ok": con_huella}), "{nombre}");
        resumen
    };
    let hacer = |accion: &str, datos: Value| {
        let respuesta = &pasos(&base, &[json!("abrir"), pedido(accion, datos)])[0];
        assert!(respuesta["error"].is_null(), "{respuesta}");
        respuesta["ok"].clone()
    };

    let nada = json!({"empresas": [], "primer_borrador": false, "ultimo_cambio": null});
    assert_eq!(comparar("sin nada"), nada);

    pasos(&base, &[json!("abrir"), guardar("primero", None)]);
    let primero = comparar("primer borrador");
    assert!(primero["ultimo_cambio"].is_string());
    let mut esperado = nada;
    esperado["primer_borrador"] = json!(true);
    esperado["ultimo_cambio"] = primero["ultimo_cambio"].clone();
    assert_eq!(primero, esperado);

    let mut empresas = Vec::new();
    for (clave, nombre) in [("1", "Zapatos SpA"), ("2", "Ñandú SpA")] {
        let mut empresa = empresa();
        empresa["nombre"] = json!(nombre);
        let creada = hacer("empezar", json!({"empresa": empresa, "clave": clave}));
        empresas.push(creada["empresa"]["id"].clone());
    }
    for (rut, estado) in [("22222222-2", "completo"), ("33333333-3", "descartado")] {
        let cliente = json!({"identificador": rut, "nombre": "Almacén", "actividad": "Comercio",
            "direccion": "Calle Falsa 1", "localidad": "Maipú", "correo": "", "telefono": ""});
        let datos = json!({"empresa_id": empresas[0], "clave": rut, "cliente": cliente});
        let cliente = hacer("crear_cliente", datos);
        // Ya hay uno en `borrador`: el primero. Estos quedan completo y descartado.
        let mut nuevo = borrador("nota");
        nuevo["cliente_id"] = cliente["id"].clone();
        let datos =
            json!({"empresa_id": empresas[0], "clave": format!("b{rut}"), "borrador": nuevo});
        let creado = hacer("crear_borrador", datos);
        let cambio = json!({"estado": estado, "version": 1});
        let datos =
            json!({"empresa_id": empresas[0], "borrador_id": creado["id"], "cambio": cambio});
        hacer("cambiar_estado", datos);
    }
    let datos = json!({"empresa_id": empresas[1], "clave": "c", "borrador": borrador("otra")});
    let ultimo = hacer("crear_borrador", datos);
    assert_eq!(
        comparar("dos empresas"),
        json!({"empresas": [
                {"nombre": "Ñandú SpA", "clientes": 0, "borradores": 1},
                {"nombre": "Zapatos SpA", "clientes": 2, "borradores": 3}],
            "primer_borrador": false, "ultimo_cambio": ultimo["actualizado_en"]})
    );
}

/// El de la terminal, uno sin datos y uno sobre un equipo sin base.
#[test]
fn otros_respaldos_sanos() {
    let e = escena();
    let copia = e.carpeta.path().join("terminal.respaldo");
    let salida = orden(
        &e.carpeta.path().join("origen"),
        &["respaldar", copia.to_str().expect("ruta")],
    );
    assert!(salida.status.success(), "{salida:?}");
    let otra = e.carpeta.path().join("nueva carpeta/getfactura.db");
    let hechos = pasos(&otra, &[paso("revisar", &copia), paso("recuperar", &copia)]);
    assert_eq!(hechos[0]["ok"]["empresas"][0]["borradores"], 3);
    assert_eq!(
        hechos[1],
        json!({"ok": {"anterior": null, "con_huella": true}})
    );
    assert_eq!(cual(&otra), "nueva");

    let vacio = e.carpeta.path().join("vacio.respaldo");
    let base = e.carpeta.path().join("vacia.db");
    let respaldar = pedido("respaldar", json!({"archivo": vacio}));
    pasos(&base, &[json!("abrir"), respaldar]);
    assert_eq!(
        pasos(&e.base, &[paso("revisar", &vacio)])[0],
        json!({"ok": {"empresas": [], "primer_borrador": false, "ultimo_cambio": null,
            "con_huella": true}})
    );

    // Una base dañada no impide recuperar: se guarda tal como está.
    fs::write(&e.base, "destruida").expect("escribir");
    let hecho = &pasos(&e.base, &[paso("recuperar", &copia)])[0]["ok"];
    let anterior = hecho["anterior"].as_str().expect("anterior");
    assert_eq!(fs::read(anterior).expect("leer"), b"destruida");
    assert_eq!(cual(&e.base), "nueva");
}

#[test]
fn lo_que_no_sirve_se_rechaza_sin_cambiar_nada() {
    let e = escena();
    let malos = e.carpeta.path().join("malos");
    fs::create_dir(&malos).expect("crear");
    let bueno = fs::read(&e.respaldo).expect("leer");
    let largo = bueno.len();
    let archivo = |nombre: &str, bytes: &[u8]| {
        let ruta = malos.join(nombre);
        fs::write(&ruta, bytes).expect("escribir");
        ruta
    };
    let con = |i: usize, valor: u8| {
        let mut bytes = bueno.clone();
        assert_ne!(bytes[i], valor);
        bytes[i] = valor;
        bytes
    };
    let sin_huella = |i: usize, valor: u8| con(i, valor)[..largo - 48].to_vec();
    let mut casos = Vec::new();
    // El comienzo, una página del medio, la última, la marca y la huella misma.
    for i in [0, 20, 5000, largo / 2, largo - 49, largo - 40, largo - 1] {
        let ruta = archivo(&format!("byte-{i}"), &con(i, bueno[i] ^ 0x10));
        casos.push((ruta, "está dañado"));
    }
    casos.extend([
        (archivo("cortado", &bueno[..largo / 2]), "está dañado"),
        (archivo("sin-final", &bueno[..largo - 1]), "está dañado"),
        (
            archivo("sobra", &[&bueno[..], b"x"].concat()),
            "está dañado",
        ),
        (archivo("copia.a-medias", &bueno), "quedó a medias"),
        (archivo("nuevo", &sin_huella(63, 99)), "versión más nueva"),
        (
            archivo("ajeno", &sin_huella(68, 0)),
            "no es un respaldo de getfactura",
        ),
        (
            archivo("notas.txt", b"mis notas"),
            "no es un respaldo de getfactura",
        ),
        (archivo("nada", b""), "no es un respaldo de getfactura"),
        (malos.clone(), "no es un respaldo de getfactura"),
        (malos.join("no-existe"), "ya no está"),
        (PathBuf::from("corta.respaldo"), "ruta completa"),
        (PathBuf::new(), "ruta completa"),
        (e.base.clone(), "la base que ya estás usando"),
    ]);
    // El primer borrador dañado por dentro: SQLite no lo nota, y sin huella nadie más.
    let vieja = temporal();
    let vieja = vieja.path().join("getfactura.db");
    dejar_vieja(&vieja);
    let sano = e.carpeta.path().join("vieja.respaldo");
    pasos(
        &vieja,
        &[
            json!("abrir"),
            pedido("respaldar", json!({"archivo": sano})),
        ],
    );
    let sano = fs::read(sano).expect("leer");
    let sano = &sano[..sano.len() - 48];
    for (n, (bien, mal)) in [
        (&br#""cantidad":"3""#[..], &br#""cantidad":"x""#[..]),
        (br#"{"cliente_id""#, br#"["cliente_id""#),
        (br#""impuesto":"iva""#, br#""impuesto":"ivo""#),
    ]
    .into_iter()
    .enumerate()
    {
        let lugar = sano.windows(bien.len()).position(|parte| parte == bien);
        let lugar = lugar.expect("está en el respaldo");
        let mut bytes = sano.to_vec();
        bytes[lugar..lugar + mal.len()].copy_from_slice(mal);
        casos.push((archivo(&format!("borrador-{n}"), &bytes), "está dañado"));
    }
    let web = malos.join("web.respaldo");
    let base_web = e.carpeta.path().join("web.db");
    let almacen = Almacen::abrir(&base_web).expect("abrir");
    almacen.crear_primer_usuario("ana", "x", 1).expect("ana");
    almacen.respaldar(&web).expect("respaldar");
    casos.push((web, "cuentas con clave"));
    let v1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../storage/tests/respaldos/v1.respaldo");
    casos.push((v1, "cuentas con clave"));
    #[cfg(unix)]
    for (nombre, destino, pista) in [
        ("enlace-a-la-base", &e.base, "la base que ya estás usando"),
        (
            "enlace-malo",
            &malos.join("copia.a-medias"),
            "quedó a medias",
        ),
        ("enlace-roto", &malos.join("no-existe"), "ya no está"),
    ] {
        let enlace = malos.join(nombre);
        std::os::unix::fs::symlink(destino, &enlace).expect("enlazar");
        casos.push((enlace, pista));
    }

    let antes = (foto(&e.datos), foto(&malos));
    for (ruta, pista) in &casos {
        let respuestas = pasos(&e.base, &[paso("revisar", ruta), paso("recuperar", ruta)]);
        assert_eq!(respuestas.len(), 2);
        for respuesta in &respuestas {
            es_error(respuesta, "respaldo_no_disponible");
            let mensaje = respuesta["error"]["message"].as_str().expect("mensaje");
            assert!(mensaje.contains(pista), "{}: {mensaje}", ruta.display());
        }
        let ahora = (foto(&e.datos), foto(&malos));
        assert!(ahora == antes, "{} cambió algo", ruta.display());
    }
    assert_eq!(cual(&e.base), "vieja");
}

#[test]
fn rutas_nulas_o_que_no_son_utf8() {
    let e = escena();
    let antes = foto(&e.datos);
    let (respuestas, error) = correr("respaldo-raro", &e.base, &[]);
    assert_eq!((respuestas.len(), &*error), (8, ""));
    for respuesta in &respuestas {
        es_error(respuesta, "json_invalido");
    }
    assert!(foto(&e.datos) == antes);
}

/// La propia app la tiene abierta, y después otro programa.
#[test]
fn con_la_base_en_uso_se_revisa_y_no_se_recupera() {
    let e = escena();
    let (revisar, recuperar) = (paso("revisar", &e.respaldo), paso("recuperar", &e.respaldo));
    let respuestas = pasos(
        &e.base,
        &[
            json!("abrir"),
            revisar.clone(),
            recuperar.clone(),
            paso("revisar", &e.base),
            guardar("vieja", Some(1)),
            json!("cerrar"),
            recuperar.clone(),
            json!("abrir"),
            pedido("inicio", json!({})),
        ],
    );
    let [visto, en_uso, propia, guardado, hecho, inicio] = &respuestas[..] else {
        panic!("{respuestas:?}");
    };
    assert_eq!(visto["ok"]["con_huella"], true);
    es_error(en_uso, "base_no_disponible");
    es_error(propia, "respaldo_no_disponible");
    assert_eq!(guardado["ok"]["version"], 2);
    assert_eq!(inicio["ok"]["empresas"][0]["nombre"], "Ejemplo SpA");
    // Lo que se guardó mientras tanto está en la anterior.
    let anterior = Path::new(hecho["ok"]["anterior"].as_str().expect("anterior"));
    let otra = e.carpeta.path().join("otra/getfactura.db");
    pasos(&otra, &[paso("recuperar", anterior)]);
    assert_eq!(cual(&otra), "vieja");

    let almacen = Almacen::abrir(&e.base).expect("abrir");
    let antes = foto(&e.datos);
    let respuestas = pasos(&e.base, &[recuperar, revisar]);
    es_error(&respuestas[0], "base_no_disponible");
    assert_eq!(respuestas[1], *visto);
    assert!(foto(&e.datos) == antes);
    soltar(almacen, &e.base);
}

#[cfg(unix)]
#[test]
fn una_carpeta_sin_permiso_o_de_todos() {
    let e = escena();
    // La app ya la usó: sus candados existen.
    pasos(&e.base, &[paso("revisar", &e.respaldo)]);
    let con_candado = e.carpeta.path().join("usada");
    fs::create_dir(&con_candado).expect("crear");
    let usada = con_candado.join("getfactura.db");
    dejar_vieja(&usada);
    for sufijo in [".candado", ".nueva-revision.candado"] {
        fs::write(junto_a(&usada, sufijo), "").expect("escribir");
    }
    let nueva = e.carpeta.path().join("sin-usar");
    fs::create_dir(&nueva).expect("crear");
    for (carpeta, modo, pista) in [
        (&con_candado, 0o500, "No hay permiso"),
        (&nueva, 0o500, "No hay permiso"),
        (&nueva, 0o777, "Otras personas"),
    ] {
        let antes = foto(carpeta);
        permisos(carpeta, modo);
        let base = carpeta.join("getfactura.db");
        let pedidos = [paso("revisar", &e.respaldo), paso("recuperar", &e.respaldo)];
        for respuesta in pasos(&base, &pedidos) {
            es_error(&respuesta, "respaldo_no_disponible");
            let mensaje = respuesta["error"]["message"].as_str().expect("mensaje");
            assert!(mensaje.contains(pista), "{mensaje}");
        }
        permisos(carpeta, 0o700);
        assert!(foto(carpeta) == antes);
    }

    // Un respaldo que no se puede leer: el detalle va aparte.
    permisos(&e.respaldo, 0);
    let antes = fs::read(&e.base).expect("leer");
    let (respuestas, error) = correr("respaldo", &e.base, &[paso("recuperar", &e.respaldo)]);
    es_error(&respuestas[0], "respaldo_no_disponible");
    assert!(error.starts_with("getfactura: "), "{error}");
    assert!(fs::read(&e.base).expect("leer") == antes);
}

/// La base y el respaldo detrás de enlaces: cambia la base de verdad y el enlace queda.
#[cfg(unix)]
#[test]
fn detras_de_un_enlace() {
    let e = escena();
    let enlazar = |destino: &Path, nombre: &str| {
        let enlace = e.carpeta.path().join(nombre);
        std::os::unix::fs::symlink(destino, &enlace).expect("enlazar");
        enlace
    };
    let respaldo = enlazar(&e.respaldo, "enlace.respaldo");
    let base = enlazar(&e.base, "enlace.db");
    let hechos = pasos(
        &base,
        &[paso("revisar", &respaldo), paso("recuperar", &respaldo)],
    );
    assert_eq!(hechos[0]["ok"]["con_huella"], true);
    let anterior = Path::new(hechos[1]["ok"]["anterior"].as_str().expect("anterior"));
    assert_eq!(anterior.parent(), Some(&*e.datos));
    assert!(base.is_symlink() && respaldo.is_symlink());
    assert_eq!(cual(&e.base), "nueva");
}

/// El programa muere en cualquier momento: queda la base vieja o la nueva, entera, y la vieja
/// siempre está en alguna parte.
/// El disco no deja leer la base, se sigue con ella tal cual, y se muere justo al poner la nueva: ni
/// se puede poner ni devolver el `-wal`. El error dice dónde está todo, y eso sirve para volver.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "solo en Linux: usa LD_PRELOAD")]
fn si_el_disco_no_deja_volver_atras_dice_donde_esta_todo() {
    let e = escena();
    let capa = super::disco::compilar_falla(e.carpeta.path());
    let cuenta = e.carpeta.path().join("cuenta");
    let antes = foto(&e.datos);
    // Lo que responde y lo que hizo, si falla la operación `otra` y todas desde `desde`.
    let recuperar = |otra: usize, desde: usize| {
        for ruta in foto(&e.datos).into_keys() {
            fs::remove_file(ruta).expect("vaciar");
        }
        for (ruta, bytes) in &antes {
            fs::write(ruta, bytes).expect("dejar como antes");
        }
        let _ = fs::remove_file(&cuenta);
        let mut orden = Command::new(programa());
        orden
            .env("LD_PRELOAD", &capa)
            .env("FALLA_BASE", &e.datos)
            .env("FALLA_CUENTA", &cuenta)
            .env("FALLA_DESDE", desde.to_string())
            .env("FALLA_OTRA", otra.to_string());
        let respuesta = terminar(orden, "respaldo", &e.base, &[paso_de(&e.respaldo)]).0;
        let hecho = fs::read_to_string(&cuenta).expect("cuenta");
        let hecho: Vec<_> = hecho.lines().map(str::to_string).collect();
        (respuesta[0].clone(), hecho)
    };
    let numero =
        |hecho: &[String], paso: &str| 1 + hecho.iter().position(|p| p == paso).expect("el paso");
    let nunca = i32::MAX as usize;
    // La primera lectura que SQLite cuenta como daño: el `-wal` no se junta y va a la copia.
    let sana = recuperar(0, nunca).1;
    let (lee, hecho) = (numero(&sana, "open /getfactura.db-shm")..=sana.len())
        .map(|lee| (lee, recuperar(lee, nunca).1))
        .find(|(_, hecho)| {
            let mut copias = hecho.iter().filter(|p| p.starts_with("linkat"));
            copias.any(|p| p.ends_with("-wal"))
        })
        .expect("una falla que deje seguir");
    let (respuesta, _) = recuperar(lee, numero(&hecho, "rename /getfactura.db"));

    es_error(&respuesta, "respaldo_no_disponible");
    let mensaje = respuesta["error"]["message"].as_str().expect("mensaje");
    let anterior = mensaje.split('\'').nth(1);
    let anterior = anterior.unwrap_or_else(|| panic!("no dice dónde: {mensaje}"));
    assert!(anterior.contains(".antes-de-restaurar-"), "{mensaje}");
    assert!(!junto_a(&e.base, "-wal").exists(), "no se probó nada");
    let hecho = &pasos(&e.base, &[paso_de(Path::new(anterior))])[0];
    assert!(hecho["error"].is_null(), "{hecho}");
    assert_eq!(cual(&e.base), "vieja");
}

#[test]
fn morir_en_plena_recuperacion() {
    let e = escena();
    let bytes = fs::read(&e.respaldo).expect("leer");
    let lanzar = |que: &str, base: &Path| {
        Command::new(programa())
            .arg("respaldo")
            .arg(base)
            .arg(format!("{que}:{}", e.respaldo.display()))
            .env("HOME", e.carpeta.path())
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_CACHE_HOME")
            .stdout(Stdio::null())
            .spawn()
            .expect("lanzar")
    };
    let nueva_base = |n: usize| {
        let carpeta = e.carpeta.path().join(format!("vuelta-{n}"));
        fs::create_dir(&carpeta).expect("crear");
        solo_mia(&carpeta);
        let base = carpeta.join("getfactura.db");
        dejar_vieja(&base);
        (carpeta, base)
    };
    let reloj = Instant::now();
    assert!(
        lanzar("recuperar", &nueva_base(1000).1)
            .wait()
            .expect("fin")
            .success()
    );
    let entera = reloj.elapsed();

    let vuelta = |n: usize| {
        let (carpeta, base) = nueva_base(n);
        let mut hijo = lanzar("recuperar", &base);
        let espera = match n % 4 {
            // Repartidas por todo lo que dura.
            0 | 1 => {
                thread::sleep(entera.mul_f64(n as f64 / 60.0));
                None
            }
            // Apenas aparece uno de los archivos de paso.
            2 => Some(".nueva"),
            _ => Some(".a-medias"),
        };
        let paso = espera.map(|sufijo| junto_a(&base, sufijo));
        while paso.as_ref().is_some_and(|paso| !paso.exists())
            && hijo.try_wait().expect("hijo").is_none()
        {
            thread::sleep(Duration::from_micros(20));
        }
        hijo.kill().expect("matar"); // SIGKILL
        hijo.wait().expect("fin");

        let restos = [".nueva", ".a-medias"]
            .iter()
            .any(|r| junto_a(&base, r).exists());
        let quedo = cual(&base);
        let anteriores = || {
            let nombres = foto(&carpeta).into_keys().filter(|ruta| {
                let nombre = ruta.file_name().and_then(|nombre| nombre.to_str());
                nombre.is_some_and(|n| n.contains(".antes-de-restaurar-"))
            });
            nombres.collect::<Vec<_>>()
        };
        if quedo == "nueva" {
            let otra = carpeta.join("otra/getfactura.db");
            pasos(&otra, &[paso_de(&anteriores()[0])]);
            assert_eq!(cual(&otra), "vieja");
            fs::remove_dir_all(carpeta.join("otra")).expect("borrar");
        }
        // Se vuelve a intentar: resulta, y no quedan restos del corte.
        let hecho = &pasos(&base, &[paso_de(&e.respaldo)])[0];
        assert!(hecho["error"].is_null(), "{hecho}");
        assert_eq!(cual(&base), "nueva");
        let esperados = anteriores().into_iter().chain([base.clone()]);
        let mut esperados: Vec<_> = esperados.collect();
        esperados.sort();
        assert_eq!(foto(&carpeta).into_keys().collect::<Vec<_>>(), esperados);
        (quedo, restos)
    };
    let vueltas: Vec<_> = thread::scope(|hilos| {
        let vuelta = &vuelta;
        let grupos: Vec<_> = (0..4)
            .map(|hilo| {
                hilos.spawn(move || {
                    (0..20)
                        .map(|n| vuelta(n * 4 + (n + hilo) % 4))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let hechos = grupos
            .into_iter()
            .flat_map(|grupo| grupo.join().expect("hilo"));
        hechos.collect()
    });
    let viejas = vueltas
        .iter()
        .filter(|(quedo, _)| *quedo == "vieja")
        .count();
    let con_restos = vueltas.iter().filter(|(_, restos)| *restos).count();
    println!(
        "{viejas} viejas de {}, {con_restos} con restos",
        vueltas.len()
    );
    assert!(viejas > 0 && con_restos > 0);

    // Morir mientras revisa: la base no cambia y la copia que quede la borra la siguiente.
    let (carpeta, base) = nueva_base(2000);
    let antes = foto(&carpeta);
    let copia = junto_a(&base, ".nueva-revision");
    for _ in 0..10 {
        let mut hijo = lanzar("revisar", &base);
        while !copia.exists() && hijo.try_wait().expect("hijo").is_none() {
            thread::sleep(Duration::from_micros(20));
        }
        hijo.kill().expect("matar");
        hijo.wait().expect("fin");
        let mut ahora = foto(&carpeta);
        ahora.retain(|ruta, _| antes.contains_key(ruta));
        assert!(ahora == antes);
    }
    let visto = &pasos(&base, &[paso("revisar", &e.respaldo)])[0];
    assert_eq!(visto["ok"]["con_huella"], true);
    assert!(foto(&carpeta) == antes, "quedó una copia");
    assert!(fs::read(&e.respaldo).expect("leer") == bytes);
}

fn paso_de(respaldo: &Path) -> Value {
    paso("recuperar", respaldo)
}
