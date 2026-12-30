//! Accesos, separación entre empresas y repetición: lo que `ataques.rs` no alcanza a cruzar.
use getfactura_pruebas::*;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::sync::Barrier;
use std::thread;
use tempfile::TempDir;

/// Ana y Beto, cada quien con su empresa. Nadie comparte nada.
struct Escena {
    datos: TempDir,
    programa: Programa,
    ana: Persona,
    beto: Persona,
    una: String,
    otra: String,
}

fn escena() -> Escena {
    let datos = tempdir().expect("carpeta");
    let programa = Programa::arrancar(datos.path());
    let ana = Persona::primera(programa.puerto, "ana");
    let una = crear_empresa(&ana, "una", "Empresa de Ana");
    sumar(&ana, &una, "beto", json!(CLAVE), "lector").json(201);
    let beto = Persona::entrar(programa.puerto, "beto");
    let otra = crear_empresa(&beto, "otra", "Empresa de Beto");
    assert_eq!(quitar(&ana, &una, &cuenta(&beto)).estado, 204);
    Escena {
        datos,
        programa,
        ana,
        beto,
        una,
        otra,
    }
}

/// La ruta de una empresa nueva.
fn crear_empresa(quien: &Persona, clave: &str, nombre: &str) -> String {
    let creada = quien.crear("/empresas", clave, &empresa("11111111-1", nombre));
    format!("/empresas/{}", id(&creada.json(201)))
}

fn sumar(quien: &Persona, empresa: &str, usuario: &str, clave: Value, rol: &str) -> Respuesta {
    let cuerpo = json!({"usuario":usuario,"clave":clave,"rol":rol});
    quien.pedir("POST", &format!("{empresa}/miembros"), Some(&cuerpo))
}

fn quitar(quien: &Persona, empresa: &str, usuario: &str) -> Respuesta {
    quien.pedir("DELETE", &format!("{empresa}/miembros/{usuario}"), None)
}

fn cuenta(quien: &Persona) -> String {
    id(&quien.ver("/sesion")["usuario"])
}

fn vacio() -> Value {
    json!({"cliente_id":null,"fecha":null,"notas":"secreto","descuento_global":null,"items":[]})
}

fn estado(quien: &Persona, borrador: &str, nuevo: &str, version: i64) -> Respuesta {
    let cuerpo = json!({"estado":nuevo,"version":version});
    quien.pedir("POST", &format!("{borrador}/estado"), Some(&cuerpo))
}

/// Corre lo mismo a la vez en varios hilos.
fn a_la_vez<T: Send>(hilos: usize, tarea: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let partida = Barrier::new(hilos);
    thread::scope(|s| {
        let lista: Vec<_> = (0..hilos)
            .map(|i| {
                let (partida, tarea) = (&partida, &tarea);
                s.spawn(move || {
                    partida.wait();
                    tarea(i)
                })
            })
            .collect();
        lista.into_iter().map(|h| h.join().expect("hilo")).collect()
    })
}

/// Sin cliente, lo único que protege al borrador es que su consulta mire la empresa.
#[test]
fn un_borrador_sin_cliente_tampoco_se_ve_desde_otra_empresa() {
    let e = escena();
    let creado = e.ana.crear(&format!("{}/borradores", e.una), "b", &vacio());
    let suelto = id(&creado.json(201));
    let propia = format!("{}/borradores/{suelto}", e.una);
    let antes = e.ana.ver(&propia);

    let desde_la_otra = format!("{}/borradores/{suelto}", e.otra);
    let edicion = con(&vacio(), "version", json!(1));
    for (quien, ruta) in [(&e.beto, &desde_la_otra), (&e.beto, &propia)] {
        quien.pedir("GET", ruta, None).error(404, "no_encontrado");
        quien
            .pedir("PUT", ruta, Some(&edicion))
            .error(404, "no_encontrado");
        estado(quien, ruta, "descartado", 1).error(404, "no_encontrado");
    }
    let lista = e.beto.ver(&format!("{}/borradores", e.otra));
    assert_eq!(lista["datos"], json!([]));
    assert_eq!(e.ana.ver(&propia), antes);
}

#[test]
fn quitar_de_una_empresa_no_quita_de_la_otra() {
    let e = escena();
    sumar(&e.ana, &e.una, "beto", json!(null), "editor").json(201);
    // Nadie quita desde su empresa a quien está en otra.
    quitar(&e.beto, &e.otra, &cuenta(&e.ana)).error(404, "no_encontrado");
    assert_eq!(quitar(&e.ana, &e.una, &cuenta(&e.beto)).estado, 204);
    e.beto
        .pedir("GET", &e.una, None)
        .error(404, "no_encontrado");
    assert_eq!(e.beto.ver(&e.otra)["rol"], "dueno");
}

#[test]
fn nadie_se_sube_de_rol() {
    let e = escena();
    let puerto = e.programa.puerto;
    for rol in ["editor", "lector"] {
        sumar(&e.ana, &e.una, rol, json!(CLAVE), rol).json(201);
        let persona = Persona::entrar(puerto, rol);
        let suya = cuenta(&persona);
        sumar(&persona, &e.una, rol, json!(null), "dueno").error(403, "rol_insuficiente");
        sumar(&persona, &e.una, "complice", json!(CLAVE), "dueno").error(403, "rol_insuficiente");
        // Ni siquiera para salirse y volver.
        quitar(&persona, &e.una, &suya).error(403, "rol_insuficiente");
        quitar(&persona, &e.una, &cuenta(&e.ana)).error(403, "rol_insuficiente");
        assert_eq!(persona.ver(&e.una)["rol"], rol);
    }
    for rol in ["Dueno", "dueño", "admin", "", " dueno"] {
        sumar(&e.ana, &e.una, "nueva", json!(CLAVE), rol).error(422, "rol_invalido");
    }
    // Lo rechazado no deja la cuenta creada.
    sumar(&e.ana, &e.una, "nueva", json!(null), "lector").error(422, "usuario_invalido");
    sumar(&e.ana, &e.una, "complice", json!(null), "lector").error(422, "usuario_invalido");
}

#[test]
fn dos_duenos_que_se_quitan_a_la_vez_dejan_uno() {
    let e = escena();
    let ids = [cuenta(&e.ana), cuenta(&e.beto)];
    for vuelta in 0..15 {
        let sociedad = crear_empresa(&e.ana, &format!("s{vuelta}"), "Sociedad");
        sumar(&e.ana, &sociedad, "beto", json!(null), "dueno").json(201);
        let quienes = [&e.ana, &e.beto];
        let respuestas = a_la_vez(2, |i| quitar(quienes[i], &sociedad, &ids[1 - i]));
        let quitados = respuestas.iter().filter(|r| r.estado == 204).count();
        assert_eq!(quitados, 1, "{respuestas:?}");
        let quedan = quienes
            .iter()
            .filter(|q| q.pedir("GET", &sociedad, None).estado == 200)
            .count();
        assert_eq!(quedan, 1);
    }
}

#[test]
fn la_clave_de_repeticion_es_de_una_persona_y_una_empresa() {
    let e = escena();
    let cuerpo = ficha("33333333-3", "De Ana");
    let (en_una, en_otra) = (
        format!("{}/clientes", e.una),
        format!("{}/clientes", e.otra),
    );
    let de_ana = e.ana.crear(&en_una, "k", &cuerpo).json(201);

    // Misma clave y mismo cuerpo, otra persona en su empresa: crea lo suyo.
    let de_beto = e.beto.crear(&en_otra, "k", &cuerpo);
    assert_eq!(de_beto.encabezado("idempotency-replayed"), None);
    assert_ne!(de_beto.json(201)["id"], de_ana["id"]);
    // Contra la empresa de Ana no ve nada, tampoco con otro cuerpo.
    let otro = con(&cuerpo, "nombre", json!("Otro"));
    for cuerpo in [&cuerpo, &otro] {
        e.beto
            .crear(&en_una, "k", cuerpo)
            .error(404, "no_encontrado");
    }
    // En la misma empresa, la clave de Beto no es la de Ana.
    sumar(&e.ana, &e.una, "beto", json!(null), "editor").json(201);
    e.beto
        .crear(&en_una, "k", &cuerpo)
        .error(409, "cliente_repetido");
    let nuevo = ficha("44444444-4", "De Beto en la de Ana");
    let creado = e.beto.crear(&en_una, "k", &nuevo).json(201);
    assert_ne!(creado["id"], de_ana["id"]);

    // Repetir después de bajar a lector: ya no puede crear, tampoco repetir.
    quitar(&e.ana, &e.una, &cuenta(&e.beto));
    sumar(&e.ana, &e.una, "beto", json!(null), "lector").json(201);
    e.beto
        .crear(&en_una, "k", &nuevo)
        .error(403, "rol_insuficiente");

    // El mismo dato escrito de otra forma es otro cuerpo.
    let mut con_espacio = cuerpo.to_string();
    con_espacio.push(' ');
    e.ana
        .peticion("POST", &en_una, None)
        .encabezado("Idempotency-Key", "k")
        .cuerpo("application/json", con_espacio)
        .enviar(e.programa.puerto)
        .error(409, "clave_repetida_con_otro_cuerpo");
    // Dos claves en la misma petición no se adivinan.
    e.ana
        .peticion("POST", &en_una, Some(&cuerpo))
        .encabezado("Idempotency-Key", "k")
        .encabezado("Idempotency-Key", "k2")
        .enviar(e.programa.puerto)
        .error(400, "clave_repeticion_invalida");
}

#[test]
fn repetir_devuelve_lo_de_hoy_y_a_la_vez_gana_un_solo_cuerpo() {
    let e = escena();
    let ruta = format!("{}/borradores", e.una);
    let creado = e.ana.crear(&ruta, "b", &vacio()).json(201);
    let suyo = format!("{ruta}/{}", id(&creado));
    let hoy = estado(&e.ana, &suyo, "descartado", 1).json(200);
    let repetido = e.ana.crear(&ruta, "b", &vacio());
    assert_eq!(repetido.encabezado("idempotency-replayed"), Some("true"));
    assert_eq!(repetido.json(201), hoy);

    // Repetir la creación de una empresa muestra el rol de hoy.
    let cuerpo = empresa("11111111-1", "Vendida");
    let vendida = e.ana.crear("/empresas", "v", &cuerpo).json(201);
    let ruta = format!("/empresas/{}", id(&vendida));
    sumar(&e.ana, &ruta, "beto", json!(null), "dueno").json(201);
    let ana = cuenta(&e.ana);
    assert_eq!(quitar(&e.beto, &ruta, &ana).estado, 204);
    sumar(&e.beto, &ruta, "ana", json!(null), "lector").json(201);
    let otra_vez = e.ana.crear("/empresas", "v", &cuerpo).json(201);
    assert_eq!(otra_vez["rol"], "lector");

    // Ocho a la vez con dos cuerpos y la misma clave.
    let ruta = format!("{}/clientes", e.una);
    for vuelta in 0..10 {
        let cuerpos = ["A", "B"].map(|n| ficha(&rut(5_000_000 + vuelta), n));
        let clave = format!("carrera-{vuelta}");
        let respuestas = a_la_vez(8, |i| e.ana.crear(&ruta, &clave, &cuerpos[i % 2]));
        let ganador = respuestas
            .iter()
            .find(|r| r.estado == 201)
            .expect("alguien crea")
            .json(201);
        let nuevas = respuestas
            .iter()
            .filter(|r| r.estado == 201 && r.encabezado("idempotency-replayed").is_none());
        assert_eq!(nuevas.count(), 1);
        for (i, respuesta) in respuestas.iter().enumerate() {
            if cuerpos[i % 2]["nombre"] == ganador["nombre"] {
                assert_eq!(respuesta.json(201), ganador);
            } else {
                respuesta.error(409, "clave_repetida_con_otro_cuerpo");
            }
        }
    }
}

#[test]
fn los_totales_los_pone_el_servidor() {
    let e = escena();
    let ruta = format!("{}/borradores", e.una);
    let cliente = e
        .ana
        .crear(
            &format!("{}/clientes", e.una),
            "c",
            &ficha("22222222-2", "X"),
        )
        .json(201);
    let bueno = borrador(&cliente["id"]);
    let creado = e.ana.crear(&ruta, "b", &bueno).json(201);
    let suyo = format!("{ruta}/{}", id(&creado));
    assert_eq!(creado["totales"]["total"], "67807");

    // Nada calculado ni interno se puede mandar.
    for campo in [
        "totales",
        "total",
        "faltantes",
        "estado",
        "id",
        "empresa_id",
        "cliente",
        "creado_en",
        "version",
    ] {
        let cuerpo = con(&bueno, campo, creado[campo].clone());
        e.ana
            .crear(&ruta, "trampa", &cuerpo)
            .error(422, "datos_invalidos");
        if campo != "version" {
            let cuerpo = con(&cuerpo, "version", json!(1));
            e.ana
                .pedir("PUT", &suyo, Some(&cuerpo))
                .error(422, "datos_invalidos");
        }
    }
    let item = con(&bueno["items"][0], "importe", json!("1"));
    e.ana
        .crear(&ruta, "trampa", &con(&bueno, "items", json!([item])))
        .error(422, "datos_invalidos");
    assert_eq!(e.ana.ver(&suyo), creado);

    // El borrador, la lista y el cálculo suelto dicen lo mismo, también en los extremos.
    let grande = json!({"descripcion":"Mucho","cantidad":"999999.9999",
        "precio_unitario":"9999999999.9999","descuento":null,"impuesto":"iva"});
    let chico = json!({"descripcion":"Nada","cantidad":"0.0001","precio_unitario":"0",
        "descuento":{"tipo":"porcentaje","valor":"100"},"impuesto":"exento"});
    for (version, items) in (1..).zip([
        json!([]),
        json!(vec![grande; 100]),
        json!([chico.clone(), chico]),
        bueno["items"].clone(),
    ]) {
        let cuerpo = con(
            &con(&bueno, "items", items.clone()),
            "version",
            json!(version),
        );
        let editado = e.ana.pedir("PUT", &suyo, Some(&cuerpo)).json(200);
        let suelto = json!({"items":items,"descuento_global":"5"});
        let calculado = e
            .ana
            .pedir("POST", &format!("{}/calculo", e.una), Some(&suelto))
            .json(200);
        assert_eq!(editado["totales"], calculado);
        let lista = e.ana.ver(&ruta);
        assert_eq!(lista["datos"][0]["total"], calculado["total"]);
    }
}

#[test]
fn estados_solo_por_su_camino() {
    let e = escena();
    let cliente = e
        .ana
        .crear(
            &format!("{}/clientes", e.una),
            "c",
            &ficha("22222222-2", "X"),
        )
        .json(201);
    let ruta = format!("{}/borradores", e.una);
    let todos = ["borrador", "completo", "descartado"];
    for (i, camino) in [&[][..], &["completo"], &["descartado"]].iter().enumerate() {
        for pedido in todos {
            let creado = e
                .ana
                .crear(&ruta, &format!("{i}{pedido}"), &borrador(&cliente["id"]))
                .json(201);
            let suyo = format!("{ruta}/{}", id(&creado));
            for (version, paso) in (1..).zip(*camino) {
                estado(&e.ana, &suyo, paso, version).json(200);
            }
            let version = 1 + camino.len() as i64;
            let respuesta = estado(&e.ana, &suyo, pedido, version);
            let desde = camino.last().copied().unwrap_or("borrador");
            if matches!(
                (desde, pedido),
                ("borrador", "completo" | "descartado") | ("completo", "borrador" | "descartado")
            ) {
                assert_eq!(respuesta.json(200)["version"], version + 1);
            } else {
                respuesta.error(409, "transicion_no_permitida");
            }
            // Con las dos fallas manda la versión.
            estado(&e.ana, &suyo, pedido, 99).error(409, "version_desactualizada");
        }
    }
    // «emitida» no existe, ni con otro nombre.
    let creado = e.ana.crear(&ruta, "x", &vacio()).json(201);
    let suyo = format!("{ruta}/{}", id(&creado));
    for raro in ["emitida", "enviada", "aceptada", "Completo", ""] {
        estado(&e.ana, &suyo, raro, 1).error(422, "datos_invalidos");
    }
    // Completar contra editar, con la misma versión: gana uno.
    for vuelta in 0..10 {
        let creado = e
            .ana
            .crear(&ruta, &format!("r{vuelta}"), &borrador(&cliente["id"]))
            .json(201);
        let suyo = format!("{ruta}/{}", id(&creado));
        let edicion = con(&vacio(), "version", json!(1));
        let respuestas = a_la_vez(2, |i| match i {
            0 => estado(&e.ana, &suyo, "completo", 1),
            _ => e.ana.pedir("PUT", &suyo, Some(&edicion)),
        });
        assert_eq!(respuestas.iter().filter(|r| r.estado == 200).count(), 1);
        let hoy = e.ana.ver(&suyo);
        assert_eq!(hoy["estado"] == "completo", hoy["items"] != json!([]));
    }
}

#[test]
fn metodos_rutas_y_credenciales_torcidas() {
    let e = escena();
    let puerto = e.programa.puerto;
    let (Credencial::Cookie(galleta), Credencial::Token(token)) =
        (&e.ana.credencial, &e.beto.credencial)
    else {
        panic!("credenciales")
    };
    let galleta = format!("getfactura_sesion={galleta}");
    let propia = format!("/api/v1{}", e.una);
    for metodo in ["PATCH", "OPTIONS", "DELETE", "TRACE", "INVENTADO"] {
        let respuesta = Peticion::nueva(metodo, &propia)
            .origen_propio()
            .encabezado("Cookie", &galleta)
            .enviar(puerto);
        respuesta.error(405, "metodo_no_permitido");
        let acepta = respuesta.encabezado("allow").expect("Allow");
        assert!(acepta.contains("GET") && acepta.contains("PUT"), "{acepta}");
    }
    // La misma empresa escrita de otra manera no abre una puerta nueva.
    let uuid = &e.una["/empresas/".len()..];
    for torcida in [
        format!("/api/v1//empresas/{uuid}"),
        format!("/api/v1/empresas/{uuid}/"),
        format!("/api/v1/empresas/../empresas/{uuid}"),
        format!("/API/V1/empresas/{uuid}"),
    ] {
        Peticion::nueva("GET", &torcida)
            .encabezado("Cookie", &galleta)
            .enviar(puerto)
            .error(404, "ruta_no_existe");
    }
    for mala in ["%ff%fe", "%00", "%2e%2e", &uuid.to_uppercase(), "a%2Fb"] {
        Peticion::nueva("GET", &format!("/api/v1/empresas/{mala}"))
            .encabezado("Cookie", &galleta)
            .enviar(puerto)
            .error(404, "no_encontrado");
    }
    // Sin sesión no se sabe si una empresa existe.
    for ruta in [&propia, "/api/v1/empresas/no-existe"] {
        Peticion::nueva("GET", ruta)
            .enviar(puerto)
            .error(401, "sesion_requerida");
    }

    let ver = |encabezados: &[(&str, &str)]| {
        encabezados
            .iter()
            .fold(Peticion::nueva("GET", "/api/v1/sesion"), |p, (n, v)| {
                p.encabezado(n, v)
            })
            .enviar(puerto)
    };
    let bearer = format!("Bearer {token}");
    for malos in [
        &[
            ("Authorization", bearer.as_str()),
            ("Authorization", &bearer),
        ][..],
        &[("Authorization", ""), ("Cookie", &galleta)],
        &[("Authorization", "Bearer "), ("Cookie", &galleta)],
        &[("Authorization", token)],
        &[],
        &[("Cookie", &format!("Getfactura_sesion={token}"))],
        &[("Cookie", &galleta.to_uppercase())],
    ] {
        ver(malos).error(401, "sesion_requerida");
    }
    assert_eq!(ver(&[("Authorization", &bearer)]).estado, 200);
    // Un token de otro sistema sin Origin no presta su permiso a la cookie.
    Peticion::nueva("POST", "/api/v1/empresas")
        .encabezado("Cookie", &galleta)
        .encabezado("Authorization", "Bearer x")
        .encabezado("Idempotency-Key", "z")
        .json(&empresa("11111111-1", "Colada"))
        .enviar(puerto)
        .error(401, "sesion_requerida");
}

/// La base falla con el programa andando: nada interno sale en la respuesta, y en el registro
/// no quedan datos de personas, claves ni tokens.
#[test]
fn una_falla_de_verdad_no_cuenta_nada() {
    let e = escena();
    let ruta = format!("{}/clientes", e.una);
    e.ana
        .crear(&ruta, "c", &ficha("22222222-2", "Persona Reservada"))
        .json(201);
    let base = Connection::open(e.datos.path().join("getfactura.db")).expect("abrir");
    base.execute_batch(
        "ALTER TABLE clientes RENAME TO clientes_viejos; ALTER TABLE usuarios RENAME COLUMN clave_hash TO otra",
    )
    .expect("romper");
    let mut mensajes = vec![];
    let nuevo = ficha("33333333-3", "Otra Reservada");
    for respuesta in [
        e.ana
            .pedir("GET", &format!("{ruta}?buscar=Reservada"), None),
        e.ana.crear(&ruta, "clave-de-repeticion", &nuevo),
        Persona::nadie(e.programa.puerto).pedir(
            "POST",
            "/sesion",
            Some(&json!({"usuario":"ana","clave":CLAVE})),
        ),
    ] {
        mensajes.push(respuesta.error(500, "error_interno"));
    }
    drop(base);
    for mensaje in &mensajes {
        for secreto in ["SELECT", "clientes", "tmp", ".db", "table"] {
            assert!(!mensaje.contains(secreto), "{mensaje}");
        }
    }
    let carpeta = e.datos.path().display().to_string();
    let (Credencial::Cookie(galleta), Credencial::Token(token)) =
        (&e.ana.credencial, &e.beto.credencial)
    else {
        panic!("credenciales")
    };
    let (_, escrito) = e.programa.cerrar();
    assert_eq!(escrito.matches("Falla interna").count(), 3, "{escrito}");
    for secreto in [
        "Reservada",
        "22222222",
        "33333333",
        CLAVE,
        galleta,
        token,
        &carpeta,
        "clave-de-repeticion",
    ] {
        assert!(!escrito.contains(secreto), "quedó «{secreto}»: {escrito}");
    }
}

/// Las respuestas traen exactamente los campos de los ejemplos del contrato.
#[test]
fn las_formas_son_las_del_contrato() {
    let contrato = include_str!("../../docs/contrato.md");
    let ejemplo = |inicio: &str| -> Value {
        let desde = contrato.find(inicio).expect("ejemplo en el contrato");
        let mut leidos = serde_json::Deserializer::from_str(&contrato[desde..]).into_iter();
        leidos.next().expect("JSON").expect("JSON válido")
    };
    /// Deja solo los nombres de los campos y el tipo de cada valor.
    fn forma(valor: &Value) -> Value {
        match valor {
            Value::Object(campos) => campos
                .iter()
                .map(|(nombre, valor)| (nombre.clone(), forma(valor)))
                .collect(),
            Value::Array(datos) => datos.iter().map(forma).collect(),
            Value::String(_) => json!("texto"),
            Value::Number(_) => json!("número"),
            otro => otro.clone(),
        }
    }
    let igual = |real: &Value, inicio: &str| {
        assert_eq!(forma(real), forma(&ejemplo(inicio)), "{inicio}\n{real}");
    };

    let datos = tempdir().expect("carpeta");
    let programa = Programa::arrancar(datos.path());
    let ana = Persona::primera(programa.puerto, "ana");
    let creada = ana.crear("/empresas", "e", &empresa("11.111.111-1", "Una"));
    let creada = creada.json(201);
    igual(
        &creada,
        r#"{"id":"0d9f7a52-0d0e-4b0e-9d5b-6a1f0f7f1b02","pais""#,
    );
    let e = format!("/empresas/{}", id(&creada));
    igual(
        &ana.ver("/sesion"),
        "{\"usuario\":{\"id\":\"5b0c6c0e-6a55-4a53-8f3c-2f1d3c1d0a01\",\"nombre\":\"ana\"},\"vence_en\":\"2026-12-24T03:00:00Z\"",
    );
    let entrada = Persona::nadie(programa.puerto).pedir(
        "POST",
        "/sesion",
        Some(&json!({"usuario":"ANA","clave":CLAVE,"tipo":"api"})),
    );
    let entrada = entrada.json(200);
    igual(
        &entrada,
        "{\"usuario\":{\"id\":\"5b0c6c0e-6a55-4a53-8f3c-2f1d3c1d0a01\",\"nombre\":\"ana\"},\"vence_en\":\"2027-01-22T15:00:00Z\"",
    );
    assert_eq!(entrada["usuario"]["nombre"], "ana");
    let miembro = sumar(&ana, &e, "beto", json!(CLAVE), "editor").json(201);
    igual(
        &miembro,
        r#"{"usuario":{"id":"c3a2b7d4-1b1e-4c57-9a52-7f0f2f6a4d04""#,
    );
    let mut cuerpo = ficha("22.222.222-2", "Almacén");
    cuerpo["correo"] = json!("compras@ejemplo.invalid");
    let cliente = ana.crear(&format!("{e}/clientes"), "c", &cuerpo).json(201);
    igual(
        &cliente,
        r#"{"id":"a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03","identificador""#,
    );
    let creado = ana.crear(&format!("{e}/borradores"), "b", &borrador(&cliente["id"]));
    let creado = creado.json(201);
    let inicio = r#"{"id":"e1f0a9b8-7c6d-4e5f-8a9b-0c1d2e3f4a05","estado":"borrador","version":1"#;
    igual(&creado, inicio);
    // Los números del ejemplo, no solo la forma.
    assert_eq!(creado["totales"], ejemplo(inicio)["totales"]);
    let lista = ana.ver(&format!("{e}/borradores"));
    igual(&lista, r#"{"datos":[{"id":"e1f0a9b8"#);
}
