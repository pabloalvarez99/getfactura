//! Ataques a la API con dos empresas, tres roles y sesiones de verdad.
use getfactura_pruebas::*;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const NADIE: &str = "00000000-0000-4000-8000-000000000000";

struct Escena {
    datos: TempDir,
    programa: Programa,
    ana: Persona,
    /// Empresa, cliente y borrador de Ana.
    e: String,
    c: String,
    b: String,
}

impl Escena {
    fn nueva() -> Escena {
        let datos = tempdir().expect("carpeta");
        let programa = Programa::arrancar(datos.path());
        let ana = Persona::primera(programa.puerto, "ana");
        let (e, c, b) = negocio(&ana, "11111111-1", "Panadería de Ana");
        Escena {
            datos,
            programa,
            ana,
            e,
            c,
            b,
        }
    }

    fn miembro(&self, usuario: &str, rol: &str) -> Persona {
        self.sumar(usuario, json!(CLAVE), rol).json(201);
        Persona::entrar(self.programa.puerto, usuario)
    }

    fn sumar(&self, usuario: &str, clave: Value, rol: &str) -> Respuesta {
        self.ana.pedir(
            "POST",
            &format!("/empresas/{}/miembros", self.e),
            Some(&json!({"usuario":usuario,"clave":clave,"rol":rol})),
        )
    }

    fn quitar(&self, usuario: &str) {
        let ruta = format!("/empresas/{}/miembros", self.e);
        let lista = self.ana.ver(&ruta);
        let datos = lista["datos"].as_array().expect("miembros");
        let miembro = datos
            .iter()
            .find(|m| m["usuario"]["nombre"] == usuario)
            .expect("miembro");
        let salida = self.ana.pedir(
            "DELETE",
            &format!("{ruta}/{}", id(&miembro["usuario"])),
            None,
        );
        assert_eq!(salida.estado, 204);
    }

    /// Todo lo que Ana ve de su empresa, para comparar antes y después.
    fn foto(&self) -> Vec<Value> {
        let e = &self.e;
        [
            format!("/empresas/{e}"),
            format!("/empresas/{e}/miembros"),
            format!("/empresas/{e}/clientes"),
            format!("/empresas/{e}/borradores"),
            format!("/empresas/{e}/clientes/{}", self.c),
            format!("/empresas/{e}/borradores/{}", self.b),
        ]
        .iter()
        .map(|r| self.ana.ver(r))
        .collect()
    }
}

/// Crea empresa, cliente y borrador. Devuelve los tres id.
fn negocio(quien: &Persona, rut: &str, nombre: &str) -> (String, String, String) {
    let e = id(&quien
        .crear("/empresas", "e", &empresa(rut, nombre))
        .json(201));
    let cliente = quien
        .crear(
            &format!("/empresas/{e}/clientes"),
            "c",
            &ficha("22222222-2", "Cliente de prueba"),
        )
        .json(201);
    let b = quien
        .crear(
            &format!("/empresas/{e}/borradores"),
            "b",
            &borrador(&cliente["id"]),
        )
        .json(201);
    (e, id(&cliente), id(&b))
}

/// Todas las rutas de una empresa: método, ruta y cuerpo válido.
fn rutas(e: &str, c: &str, b: &str) -> Vec<(&'static str, String, Option<Value>)> {
    let v = |cuerpo: Value| Some(con(&cuerpo, "version", json!(1)));
    let datos = ficha("33333333-3", "Cambiado");
    let lleno = borrador(&json!(null));
    let e = format!("/empresas/{e}");
    vec![
        ("GET", e.clone(), None),
        ("GET", format!("{e}/clientes"), None),
        ("GET", format!("{e}/clientes/{c}"), None),
        ("GET", format!("{e}/borradores"), None),
        ("GET", format!("{e}/borradores/{b}"), None),
        (
            "POST",
            format!("{e}/calculo"),
            Some(json!({"items":[],"descuento_global":null})),
        ),
        ("POST", format!("{e}/clientes"), Some(datos.clone())),
        ("PUT", format!("{e}/clientes/{c}"), v(datos.clone())),
        ("POST", format!("{e}/borradores"), Some(lleno.clone())),
        ("PUT", format!("{e}/borradores/{b}"), v(lleno)),
        (
            "POST",
            format!("{e}/borradores/{b}/estado"),
            v(json!({"estado":"descartado"})),
        ),
        ("PUT", e.clone(), v(datos)),
        ("GET", format!("{e}/miembros"), None),
        (
            "POST",
            format!("{e}/miembros"),
            Some(json!({"usuario":"intruso","clave":CLAVE,"rol":"dueno"})),
        ),
        ("DELETE", format!("{e}/miembros/{NADIE}"), None),
    ]
}

fn probar(quien: &Persona, metodo: &str, ruta: &str, cuerpo: Option<&Value>) -> Respuesta {
    quien
        .peticion(metodo, ruta, cuerpo)
        .encabezado("Idempotency-Key", "ataque")
        .enviar(quien.puerto)
}

#[test]
fn una_empresa_ajena_es_igual_a_una_que_no_existe() {
    let escena = Escena::nueva();
    // Beto tiene cuenta y empresa propias, y ya no es miembro de la de Ana.
    let beto = escena.miembro("beto", "editor");
    escena.quitar("beto");
    let (suya, su_cliente, su_borrador) = negocio(&beto, "44444444-4", "Kiosko de Beto");
    let antes = escena.foto();

    let ajenas = rutas(&escena.e, &escena.c, &escena.b);
    let inventadas = rutas(NADIE, NADIE, NADIE);
    for ((metodo, ajena, cuerpo), (_, inventada, _)) in ajenas.iter().zip(&inventadas) {
        let una = probar(&beto, metodo, ajena, cuerpo.as_ref());
        let otra = probar(&beto, metodo, inventada, cuerpo.as_ref());
        let mensaje = una.error(404, "no_encontrado");
        assert_eq!(
            mensaje,
            otra.error(404, "no_encontrado"),
            "{metodo} {ajena}"
        );
    }
    // Su propia empresa en la ruta, con recursos de Ana.
    for (metodo, ruta, cuerpo) in rutas(&suya, &escena.c, &escena.b) {
        if ruta.contains(&escena.c) || ruta.contains(&escena.b) {
            probar(&beto, metodo, &ruta, cuerpo.as_ref()).error(404, "no_encontrado");
        }
    }
    // Un borrador propio con un cliente ajeno.
    let ruta = format!("/empresas/{suya}/borradores");
    let ajeno = beto.crear(&ruta, "x", &borrador(&json!(escena.c)));
    let inventado = beto.crear(&ruta, "y", &borrador(&json!(NADIE)));
    assert_eq!(
        ajeno.error(422, "cliente_invalido"),
        inventado.error(422, "cliente_invalido")
    );
    let edicion = con(&borrador(&json!(escena.c)), "version", json!(1));
    beto.pedir("PUT", &format!("{ruta}/{su_borrador}"), Some(&edicion))
        .error(422, "cliente_invalido");
    assert_eq!(
        beto.ver(&format!("{ruta}/{su_borrador}"))["cliente_id"],
        json!(su_cliente)
    );

    let sesion = beto.ver("/sesion");
    assert_eq!(sesion["empresas"].as_array().map(Vec::len), Some(1));
    assert_eq!(escena.foto(), antes, "Beto cambió datos de Ana");
}

#[test]
fn nadie_hace_mas_que_su_rol() {
    let escena = Escena::nueva();
    let lector = escena.miembro("lara", "lector");
    let editor = escena.miembro("edu", "editor");
    let antes = escena.foto();
    let todas = rutas(&escena.e, &escena.c, &escena.b);
    for (i, (metodo, ruta, cuerpo)) in todas.iter().enumerate() {
        // Orden de `rutas`: 0 a 5 ver, 6 a 10 editar, 11 a 14 administrar.
        let respuesta = probar(&lector, metodo, ruta, cuerpo.as_ref());
        if i < 6 {
            respuesta.json(200);
        } else {
            respuesta.error(403, "rol_insuficiente");
        }
        if i >= 11 {
            probar(&editor, metodo, ruta, cuerpo.as_ref()).error(403, "rol_insuficiente");
        }
    }
    assert_eq!(escena.foto(), antes);
    let nuevo = ficha("33333333-3", "Creado por el editor");
    editor
        .crear(&format!("/empresas/{}/clientes", escena.e), "n", &nuevo)
        .json(201);
}

#[test]
fn quitar_a_alguien_corta_el_acceso_al_tiro() {
    let escena = Escena::nueva();
    let ruta = format!("/empresas/{}", escena.e);
    let beto = escena.miembro("beto", "dueno");
    beto.ver(&ruta);

    // Beto crea una empresa, suma a Ana y Ana lo quita: repetir no se la muestra.
    let cuerpo = empresa("44444444-4", "Sociedad de los dos");
    let sociedad = format!(
        "/empresas/{}",
        id(&beto.crear("/empresas", "s", &cuerpo).json(201))
    );
    let miembros = format!("{sociedad}/miembros");
    beto.pedir(
        "POST",
        &miembros,
        Some(&json!({"usuario":"ana","clave":null,"rol":"dueno"})),
    )
    .json(201);
    let id_beto = id(&beto.ver("/sesion")["usuario"]);
    assert_eq!(
        escena
            .ana
            .pedir("DELETE", &format!("{miembros}/{id_beto}"), None)
            .estado,
        204
    );
    beto.crear("/empresas", "s", &cuerpo)
        .error(404, "no_encontrado");

    escena.quitar("beto");
    beto.pedir("GET", &ruta, None).error(404, "no_encontrado");
    // Vuelve con otro rol y la misma cuenta.
    escena.sumar("beto", json!(null), "lector").json(201);
    escena
        .sumar("beto", json!(null), "dueno")
        .error(409, "usuario_ocupado");
    escena
        .sumar("beto", json!(CLAVE), "dueno")
        .error(409, "usuario_ocupado");
    escena
        .sumar("fantasma", json!(null), "lector")
        .error(422, "usuario_invalido");
    assert_eq!(beto.ver(&ruta)["rol"], "lector");

    let id_ana = id(&escena.ana.ver("/sesion")["usuario"]);
    escena
        .ana
        .pedir("DELETE", &format!("{ruta}/miembros/{id_ana}"), None)
        .error(409, "ultimo_dueno");
}

#[test]
fn repetir_no_duplica() {
    let escena = Escena::nueva();
    let ana = &escena.ana;
    let ruta = format!("/empresas/{}/clientes", escena.e);
    let cuerpo = ficha("33333333-3", "Repetido");

    let sin_clave = ana.pedir("POST", &ruta, Some(&cuerpo));
    sin_clave.error(400, "falta_clave_repeticion");
    for mala in ["", "con espacio", "ñandú", &"x".repeat(65)] {
        ana.crear(&ruta, mala, &cuerpo)
            .error(400, "clave_repeticion_invalida");
    }
    // Una rechazada no gasta la clave.
    ana.crear(&ruta, "k", &con(&cuerpo, "nombre", json!("")))
        .error(422, "nombre_invalido");
    let primera = ana.crear(&ruta, "k", &cuerpo);
    assert_eq!(primera.encabezado("idempotency-replayed"), None);
    let segunda = ana.crear(&ruta, "k", &cuerpo);
    assert_eq!(segunda.encabezado("idempotency-replayed"), Some("true"));
    assert_eq!(primera.json(201), segunda.json(201));
    ana.crear(&ruta, "k", &con(&cuerpo, "nombre", json!("Otro")))
        .error(409, "clave_repetida_con_otro_cuerpo");
    // La misma clave en otra ruta es otra cosa.
    ana.crear("/empresas", "k", &empresa("55555555-5", "Otra ruta"))
        .json(201);

    // Doce a la vez, con la misma clave: un solo registro.
    let ruta = format!("/empresas/{}/borradores", escena.e);
    let cuerpo = borrador(&json!(escena.c));
    let salida = Arc::new(Barrier::new(12));
    let hilos: Vec<_> = (0..12)
        .map(|_| {
            let (ana, ruta, cuerpo, salida) =
                (ana.clone(), ruta.clone(), cuerpo.clone(), salida.clone());
            thread::spawn(move || {
                salida.wait();
                id(&ana.crear(&ruta, "a-la-vez", &cuerpo).json(201))
            })
        })
        .collect();
    let ids: Vec<_> = hilos.into_iter().map(|h| h.join().expect("hilo")).collect();
    assert!(ids.iter().all(|i| *i == ids[0]), "{ids:?}");
    let lista = ana.ver(&ruta);
    assert_eq!(lista["datos"].as_array().map(Vec::len), Some(2));
}

#[test]
fn dos_ediciones_a_la_vez_no_se_pisan() {
    let escena = Escena::nueva();
    let ruta = format!("/empresas/{}/clientes/{}", escena.e, escena.c);
    let salida = Arc::new(Barrier::new(8));
    let hilos: Vec<_> = (0..8)
        .map(|n| {
            let (ana, ruta, salida) = (escena.ana.clone(), ruta.clone(), salida.clone());
            let cuerpo = con(
                &ficha("22222222-2", &format!("Hilo {n}")),
                "version",
                json!(1),
            );
            thread::spawn(move || {
                salida.wait();
                ana.pedir("PUT", &ruta, Some(&cuerpo))
            })
        })
        .collect();
    let mut buenas = vec![];
    for hilo in hilos {
        let respuesta = hilo.join().expect("hilo");
        if respuesta.estado == 200 {
            buenas.push(respuesta.json(200));
        } else {
            respuesta.error(409, "version_desactualizada");
        }
    }
    assert_eq!(buenas.len(), 1);
    assert_eq!(escena.ana.ver(&ruta), buenas[0]);
}

#[test]
fn solo_una_primera_cuenta() {
    let datos = tempdir().expect("carpeta");
    let programa = Programa::arrancar(datos.path());
    let puerto = programa.puerto;
    let salida = Arc::new(Barrier::new(6));
    let hilos: Vec<_> = (0..6)
        .map(|n| {
            let salida = salida.clone();
            thread::spawn(move || {
                let cuerpo = json!({"usuario":format!("ana{n}"),"clave":CLAVE});
                salida.wait();
                Persona::nadie(puerto).pedir("POST", "/inicio", Some(&cuerpo))
            })
        })
        .collect();
    let respuestas: Vec<_> = hilos.into_iter().map(|h| h.join().expect("hilo")).collect();
    let creadas = respuestas.iter().filter(|r| r.estado == 201).count();
    assert_eq!(creadas, 1);
    for otra in respuestas.iter().filter(|r| r.estado != 201) {
        otra.error(409, "ya_configurado");
    }
}

#[test]
fn una_pagina_ajena_no_puede_usar_la_sesion() {
    let datos = tempdir().expect("carpeta");
    let programa = Programa::arrancar(datos.path());
    let puerto = programa.puerto;
    let cuenta = json!({"usuario":"ana","clave":CLAVE});
    Peticion::nueva("POST", "/api/v1/inicio")
        .json(&cuenta)
        .enviar(puerto)
        .error(403, "origen_no_permitido");
    let ana = Persona::primera(puerto, "ana");
    let Credencial::Cookie(galleta) = &ana.credencial else {
        panic!("sin cookie")
    };
    let cookie = format!("getfactura_sesion={galleta}");
    let (e, c, b) = negocio(&ana, "11111111-1", "Panadería");
    let antes = ana.ver(&format!("/empresas/{e}/borradores/{b}"));

    for (metodo, ruta, cuerpo) in rutas(&e, &c, &b) {
        // El puerto 3000 es otro programa del mismo equipo: el navegador sí le manda la cookie.
        for origen in [
            Some("http://ejemplo.invalid"),
            Some("http://127.0.0.1:3000"),
            Some("null"),
            None,
        ] {
            if metodo == "GET" && origen.is_none() {
                continue;
            }
            let mut peticion = Peticion::nueva(metodo, &format!("/api/v1{ruta}"))
                .encabezado("Cookie", &cookie)
                .encabezado("Idempotency-Key", "ajena");
            if let Some(origen) = origen {
                peticion = peticion.encabezado("Origin", origen);
            }
            if let Some(cuerpo) = &cuerpo {
                peticion = peticion.json(cuerpo);
            }
            peticion.enviar(puerto).error(403, "origen_no_permitido");
        }
    }
    // Un formulario solo puede mandar estos tipos de contenido.
    for tipo in [
        "text/plain",
        "application/x-www-form-urlencoded",
        "multipart/form-data",
    ] {
        Peticion::nueva("POST", "/api/v1/empresas")
            .origen_propio()
            .encabezado("Cookie", &cookie)
            .encabezado("Idempotency-Key", "formulario")
            .cuerpo(tipo, empresa("44444444-4", "Formulario").to_string())
            .enviar(puerto)
            .error(415, "tipo_no_soportado");
    }
    // Entrar: ajeno nunca; sin Origin, solo con "tipo":"api".
    let api = con(&cuenta, "tipo", json!("api"));
    for (origen, cuerpo) in [
        (Some("http://ejemplo.invalid"), &api),
        (Some("http://ejemplo.invalid"), &cuenta),
        (None, &cuenta),
    ] {
        let mut peticion = Peticion::nueva("POST", "/api/v1/sesion").json(cuerpo);
        if let Some(origen) = origen {
            peticion = peticion.encabezado("Origin", origen);
        }
        peticion.enviar(puerto).error(403, "origen_no_permitido");
    }
    assert_eq!(ana.ver(&format!("/empresas/{e}/borradores/{b}")), antes);
}

#[test]
fn sesiones_robadas_cruzadas_y_vencidas() {
    let escena = Escena::nueva();
    let puerto = escena.programa.puerto;
    let por_api = Persona::entrar(puerto, "ana");
    let (Credencial::Cookie(galleta), Credencial::Token(token)) =
        (&escena.ana.credencial, &por_api.credencial)
    else {
        panic!("credenciales")
    };
    let falla = |credencial: Credencial| {
        Persona { puerto, credencial }
            .pedir("GET", "/sesion", None)
            .error(401, "sesion_requerida");
    };
    falla(Credencial::Ninguna);
    falla(Credencial::Token("inventado".into()));
    falla(Credencial::Token("A".repeat(5000)));
    falla(Credencial::Cookie(token.clone()));
    falla(Credencial::Token(galleta.clone()));
    // Un token malo no se salva con una cookie buena.
    escena
        .ana
        .peticion("GET", "/sesion", None)
        .encabezado("Authorization", "Bearer malo")
        .enviar(puerto)
        .error(401, "sesion_requerida");

    // Cerrar una sesión no cierra la otra, y la cerrada muere en el servidor.
    let otra = Persona::entrar(puerto, "ana");
    assert_eq!(otra.pedir("DELETE", "/sesion", None).estado, 204);
    falla(otra.credencial);
    escena.ana.ver("/sesion");
    por_api.ver("/sesion");

    // Vencida: se adelanta el reloj en la base, con el programa cerrado.
    let (estado, _) = escena.programa.cerrar();
    assert_eq!(estado.code(), Some(0));
    let base = Connection::open(escena.datos.path().join("getfactura.db")).expect("abrir");
    let cambiadas = base
        .execute("UPDATE sesiones SET vence_en = 1", [])
        .expect("vencer");
    assert_eq!(cambiadas, 2);
    base.close().expect("cerrar");
    let programa = Programa::arrancar(escena.datos.path());
    for persona in [escena.ana, por_api] {
        Persona {
            puerto: programa.puerto,
            ..persona
        }
        .pedir("GET", "/sesion", None)
        .error(401, "sesion_requerida");
    }
}

fn contiene(carpeta: &Path, secreto: &str) -> bool {
    fs::read_dir(carpeta).expect("carpeta").any(|archivo| {
        let bytes = fs::read(archivo.expect("archivo").path()).expect("leer");
        bytes
            .windows(secreto.len())
            .any(|v| v == secreto.as_bytes())
    })
}

#[test]
fn claves_y_tokens_no_quedan_a_la_vista() {
    let escena = Escena::nueva();
    let por_api = Persona::entrar(escena.programa.puerto, "ana");
    let Credencial::Cookie(galleta) = &escena.ana.credencial else {
        panic!("sin cookie")
    };
    let Credencial::Token(token) = &por_api.credencial else {
        panic!("sin token")
    };
    // La búsqueda funciona: esto sí tiene que estar.
    assert!(contiene(escena.datos.path(), "Panadería de Ana"));
    for secreto in [CLAVE, galleta, token] {
        assert!(!contiene(escena.datos.path(), secreto), "quedó en la base");
    }
    let (_, escrito) = escena.programa.cerrar();
    for secreto in [CLAVE, galleta, token, "Cliente de prueba"] {
        assert!(!escrito.contains(secreto), "quedó en los mensajes");
    }
}

#[test]
fn adivinar_la_clave_cuesta_y_no_delata_usuarios() {
    let escena = Escena::nueva();
    let puerto = escena.programa.puerto;
    let entrar = |usuario: &str, clave: &str| {
        let antes = Instant::now();
        let respuesta = Persona::nadie(puerto).pedir(
            "POST",
            "/sesion",
            Some(&json!({"usuario":usuario,"clave":clave})),
        );
        (respuesta, antes.elapsed())
    };
    // Por turnos y cambiando quién parte: si el equipo se pone lento, les toca a los dos.
    let usuarios = ["ana", "fantasma"];
    let mut minimos = [Duration::MAX; 2];
    let mut mensajes = vec![];
    for vuelta in 0..5 {
        for cual in [vuelta % 2, 1 - vuelta % 2] {
            let (respuesta, demora) = entrar(usuarios[cual], "clave equivocada");
            mensajes.push(respuesta.error(401, "credenciales_invalidas"));
            minimos[cual] = minimos[cual].min(demora);
        }
    }
    assert!(mensajes.iter().all(|m| *m == mensajes[0]), "{mensajes:?}");
    for usuario in usuarios {
        // Ni la clave buena entra durante la espera.
        let (respuesta, _) = entrar(usuario, CLAVE);
        respuesta.error(429, "demasiados_intentos");
        let espera: u32 = respuesta
            .encabezado("retry-after")
            .and_then(|v| v.parse().ok())
            .expect("Retry-After");
        assert!((1..=30).contains(&espera));
    }
    let [existe, no_existe] = minimos;
    assert!(
        no_existe * 2 > existe && existe * 2 > no_existe,
        "el tiempo delata: {existe:?} contra {no_existe:?}"
    );
    // Quien ya está adentro sigue adentro.
    escena.ana.ver("/sesion");
}

#[test]
fn datos_raros_se_rechazan_con_su_codigo() {
    let escena = Escena::nueva();
    let ana = &escena.ana;
    let borradores = format!("/empresas/{}/borradores", escena.e);
    let clientes = format!("/empresas/{}/clientes", escena.e);
    let base = borrador(&json!(escena.c));
    let con_item = |campo: &str, valor: Value| {
        let item = con(&base["items"][0], campo, valor);
        con(&base, "items", json!([item]))
    };
    let mut casos = vec![
        (con_item("cantidad", json!(3)), "datos_invalidos"),
        (con_item("cantidad", json!(null)), "datos_invalidos"),
        (con_item("regalo", json!("x")), "datos_invalidos"),
        (
            con_item("precio_unitario", json!("15.990,5")),
            "precio_invalido",
        ),
        (
            con_item("precio_unitario", json!("9".repeat(5000))),
            "precio_invalido",
        ),
        (
            con_item("descuento", json!({"tipo":"regalo","valor":"1"})),
            "descuento_invalido",
        ),
        (
            con_item("descripcion", json!("a\u{0}b")),
            "descripcion_invalida",
        ),
        (
            con_item("descripcion", json!("a\nb")),
            "descripcion_invalida",
        ),
        (con(&base, "extra", json!(1)), "datos_invalidos"),
        (con(&base, "items", json!({})), "datos_invalidos"),
        (
            con(&base, "cliente_id", json!("1 OR 1=1")),
            "cliente_invalido",
        ),
        (con(&base, "notas", json!("a\u{1b}[2Jb")), "notas_invalidas"),
        (
            con(&base, "notas", json!("ñ".repeat(1001))),
            "notas_invalidas",
        ),
        // Primero la forma de todo, después los límites.
        (
            con(
                &con_item("cantidad", json!("abc")),
                "notas",
                json!("ñ".repeat(1001)),
            ),
            "cantidad_invalida",
        ),
    ];
    for mala in [
        "abc", "", " 1", "1 ", "+1", "1e5", ".5", "5.", "1_000", "007", "-0", "NaN", "１", "٣",
    ] {
        casos.push((con_item("cantidad", json!(mala)), "cantidad_invalida"));
    }
    for mala in [
        "hoy",
        "",
        "2026-02-30",
        "2026-2-3",
        "2026-12-23T00:00:00Z",
        "23-12-2026",
    ] {
        casos.push((con(&base, "fecha", json!(mala)), "fecha_invalida"));
    }
    for (cuerpo, code) in &casos {
        ana.crear(&borradores, "raro", cuerpo).error(422, code);
    }

    for (cuerpo, code) in [
        (ficha("22222222-3", "Dígito malo"), "identificador_invalido"),
        (ficha("33333333-3", &"ñ".repeat(101)), "nombre_invalido"),
        (
            con(&ficha("33333333-3", "X"), "correo", json!("sin arroba")),
            "correo_invalido",
        ),
        (
            con(&ficha("33333333-3", "X"), "telefono", json!("<b>1</b>")),
            "telefono_invalido",
        ),
        (
            con(&ficha("33333333-3", "X"), "empresa_id", json!(NADIE)),
            "datos_invalidos",
        ),
    ] {
        ana.crear(&clientes, "raro", &cuerpo).error(422, code);
    }

    let crudo = |cuerpo: Vec<u8>| {
        ana.peticion("POST", &clientes, None)
            .encabezado("Idempotency-Key", "crudo")
            .cuerpo("application/json", cuerpo)
            .enviar(ana.puerto)
    };
    for malo in [&b""[..], b"{", b"{'a':1}", b"{\"nombre\":\"\xff\xfe\"}"] {
        crudo(malo.to_vec()).error(400, "json_invalido");
    }
    let hondo = [vec![b'['; 100_000], vec![b']'; 100_000]].concat();
    let respuesta = crudo(hondo);
    assert!((400..500).contains(&respuesta.estado), "{respuesta:?}");
    crudo(vec![b' '; 256 * 1024 + 1]).error(413, "cuerpo_muy_grande");
    crudo(vec![b' '; 256 * 1024]).error(400, "json_invalido");

    for ruta in [
        "?pagina=0",
        "?pagina=-1",
        "?pagina=x",
        "?pagina=99999999999",
    ] {
        ana.pedir("GET", &format!("{clientes}{ruta}"), None)
            .error(400, "consulta_invalida");
    }
    ana.pedir("GET", &format!("{borradores}?estado=emitida"), None)
        .error(400, "consulta_invalida");
    ana.pedir("GET", &format!("{clientes}/1%27%20OR%201=1"), None)
        .error(404, "no_encontrado");
    Peticion::nueva("GET", "/health")
        .enviar(ana.puerto)
        .json(200);
}

#[test]
fn los_textos_vuelven_iguales_y_se_buscan() {
    let escena = Escena::nueva();
    let ana = &escena.ana;
    let clientes = format!("/empresas/{}/clientes", escena.e);
    let nombres = [
        "<img src=x onerror=alert(1)>",
        "'; DROP TABLE clientes;--",
        "100% Ñuñoa_Álvarez",
        "👩‍🍳 מאפייה abc",
        &"ñ".repeat(100),
    ];
    for (n, nombre) in (1..).zip(nombres) {
        let creado = ana
            .crear(&clientes, &format!("t{n}"), &ficha(&rut(n), nombre))
            .json(201);
        assert_eq!(creado["nombre"], nombre);
        let visto = ana.ver(&format!("{clientes}/{}", id(&creado)));
        assert_eq!(visto["nombre"], nombre);
    }
    let buscar = |texto: &str| -> Vec<Value> {
        let lista = ana.ver(&format!("{clientes}?buscar={}", en_url(texto)));
        let datos = lista["datos"].as_array().expect("datos");
        datos.iter().map(|c| c["nombre"].clone()).collect()
    };
    for texto in ["ÑUÑOA", "nunoa", "alvarez", "%", "_", "0% ñ"] {
        assert_eq!(buscar(texto), [nombres[2]], "{texto}");
    }
    for texto in ["22222222-2", "22.222.222-2"] {
        assert_eq!(buscar(texto), ["Cliente de prueba"], "{texto}");
    }
    assert_eq!(buscar("no está").len(), 0);

    // Lo invisible se quita: se guarda lo que se ve. La unión de emojis se queda.
    let invisibles = ["\u{202e}", "\u{200b}", "\u{feff}", "\u{ad}"];
    let con_trampa = |visible: &str| invisibles.map(|i| format!("{i}{visible}{i}")).concat();
    let limpio = "👩‍🍳 al reves".repeat(4);
    let creado = ana
        .crear(&clientes, "t9", &ficha(&rut(9), &con_trampa("👩‍🍳 al reves")))
        .json(201);
    assert_eq!(creado["nombre"], limpio);
    assert_eq!(buscar(&limpio), [json!(limpio)]);
    let mut cuerpo = borrador(&creado["id"]);
    cuerpo["notas"] = json!(con_trampa("nota"));
    cuerpo["items"][0]["descripcion"] = json!(con_trampa("pan"));
    let guardado = ana
        .crear(&format!("/empresas/{}/borradores", escena.e), "t9", &cuerpo)
        .json(201);
    assert_eq!(guardado["notas"], "nota".repeat(4));
    assert_eq!(guardado["items"][0]["descripcion"], "pan".repeat(4));
    ana.crear(&clientes, "t10", &ficha(&rut(10), &invisibles.concat()))
        .error(422, "nombre_invalido");
    assert!(contiene(escena.datos.path(), &limpio));
    // Sin el guion suave: son dos bytes y podrían salir por azar en un hash.
    for invisible in &invisibles[..3] {
        assert!(!contiene(escena.datos.path(), invisible), "{invisible:?}");
    }
}

#[test]
fn un_corte_no_pierde_lo_confirmado() {
    let escena = Escena::nueva();
    let ruta = format!("/empresas/{}/clientes", escena.e);
    let (avisa, confirmados) = mpsc::channel();
    let (ana, lista) = (escena.ana.clone(), ruta.clone());
    let hilo = thread::spawn(move || {
        for n in 1000.. {
            let intento = ana
                .peticion(
                    "POST",
                    &lista,
                    Some(&ficha(&rut(n), &format!("Cliente {n}"))),
                )
                .encabezado("Idempotency-Key", &n.to_string())
                .intentar(ana.puerto);
            match intento {
                Ok(respuesta) => avisa.send(respuesta.json(201)).expect("avisar"),
                Err(_) => return n,
            }
        }
        unreachable!()
    });
    let mut vistos: Vec<Value> = (0..20)
        .map(|_| {
            confirmados
                .recv_timeout(Duration::from_secs(30))
                .expect("sin avance")
        })
        .collect();
    escena.programa.matar();
    let cortado: u32 = hilo.join().expect("hilo");
    vistos.extend(confirmados.try_iter());

    let programa = Programa::arrancar(escena.datos.path());
    let ana = Persona {
        puerto: programa.puerto,
        ..escena.ana
    };
    for cliente in &vistos {
        assert_eq!(ana.ver(&format!("{ruta}/{}", id(cliente))), *cliente);
    }
    // El que quedó a medias se repite sin miedo: queda uno solo.
    let cuerpo = ficha(&rut(cortado), &format!("Cliente {cortado}"));
    ana.crear(&ruta, &cortado.to_string(), &cuerpo).json(201);
    let (estado, _) = programa.cerrar();
    assert_eq!(estado.code(), Some(0));
    let base = Connection::open(escena.datos.path().join("getfactura.db")).expect("abrir");
    let sana: String = base
        .query_row("PRAGMA integrity_check", [], |f| f.get(0))
        .expect("revisar");
    assert_eq!(sana, "ok");
    let cuantos: i64 = base
        .query_row("SELECT count(*) FROM clientes", [], |f| f.get(0))
        .expect("contar");
    let esperados = i64::try_from(vistos.len()).expect("cuenta") + 2;
    assert_eq!(
        cuantos, esperados,
        "faltó contar el del escenario y el cortado"
    );
}
