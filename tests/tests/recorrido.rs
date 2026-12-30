//! El recorrido de un comerciante con el binario real, y los casos a mano por la API.
use getfactura_pruebas::*;
use serde_json::{Value, json};

#[test]
fn de_la_instalacion_al_borrador_y_sigue_todo_al_volver() {
    let datos = tempdir().expect("carpeta");
    let programa = Programa::arrancar(datos.path());
    let puerto = programa.puerto;

    // Primer uso
    assert_eq!(
        Persona::nadie(puerto).ver("/inicio"),
        json!({"configurado":false})
    );
    let ana = Persona::primera(puerto, "ana");
    assert_eq!(ana.ver("/inicio"), json!({"configurado":true}));
    ana.pedir(
        "POST",
        "/inicio",
        Some(&json!({"usuario":"eva","clave":CLAVE})),
    )
    .error(409, "ya_configurado");

    // Empresa
    let empresa = ana
        .crear(
            "/empresas",
            "empresa-1",
            &empresa("11.111.111-1", "  Panadería Ejemplo SpA "),
        )
        .json(201);
    assert_eq!(empresa["identificador"], "11111111-1");
    assert_eq!(empresa["nombre"], "Panadería Ejemplo SpA");
    assert_eq!(empresa["rol"], "dueno");
    assert_eq!(empresa["version"], 1);
    assert_eq!(empresa["perfil"]["impuestos"][0]["tasa"], "19");
    assert_eq!(empresa["perfil"]["impuestos"][1]["tasa"], Value::Null);
    let e = format!("/empresas/{}", id(&empresa));

    // Cliente, todavía sin dirección
    let sin_direccion = con(
        &ficha("22222222-2", "Almacén Inventado Ltda."),
        "direccion",
        json!(""),
    );
    let cliente = ana
        .crear(&format!("{e}/clientes"), "cliente-1", &sin_direccion)
        .json(201);
    ana.crear(&format!("{e}/clientes"), "cliente-2", &sin_direccion)
        .error(409, "cliente_repetido");

    // Borrador vacío: se guarda y dice qué falta
    let vacio =
        json!({"cliente_id":null,"fecha":null,"notas":"","descuento_global":null,"items":[]});
    let creado = ana
        .crear(&format!("{e}/borradores"), "borrador-1", &vacio)
        .json(201);
    assert_eq!(creado["estado"], "borrador");
    assert_eq!(creado["totales"]["total"], "0");
    assert_eq!(campos(&creado), ["cliente", "fecha", "items"]);
    let b = format!("{e}/borradores/{}", id(&creado));
    ana.pedir(
        "POST",
        &format!("{b}/estado"),
        Some(&json!({"estado":"completo","version":1})),
    )
    .error(409, "borrador_incompleto");

    // Editar: los totales son los del ejemplo a mano, guardando y sin guardar
    let lleno = borrador(&cliente["id"]);
    let editado = ana
        .pedir("PUT", &b, Some(&con(&lleno, "version", json!(1))))
        .json(200);
    assert_eq!(editado["version"], 2);
    assert_eq!(editado["totales"]["total"], "67807");
    assert_eq!(editado["items"], lleno["items"]);
    assert_eq!(campos(&editado), ["cliente.direccion"]);
    let suelto = ana
        .pedir(
            "POST",
            &format!("{e}/calculo"),
            Some(&json!({"items":lleno["items"],"descuento_global":"5"})),
        )
        .json(200);
    assert_eq!(suelto, editado["totales"]);
    ana.pedir("PUT", &b, Some(&con(&vacio, "version", json!(1))))
        .error(409, "version_desactualizada");

    // Se corrige el cliente y el borrador lo ve al tiro
    let corregido = ficha("22222222-2", "Almacén Inventado Ltda.");
    ana.pedir(
        "PUT",
        &format!("{e}/clientes/{}", id(&cliente)),
        Some(&con(&corregido, "version", json!(1))),
    )
    .json(200);
    assert_eq!(ana.ver(&b)["faltantes"], json!([]));

    // Completo: no se edita hasta volver a borrador
    let estado = |nuevo: &str, version: i64| {
        ana.pedir(
            "POST",
            &format!("{b}/estado"),
            Some(&json!({"estado":nuevo,"version":version})),
        )
    };
    assert_eq!(estado("completo", 2).json(200)["estado"], "completo");
    ana.pedir("PUT", &b, Some(&con(&lleno, "version", json!(3))))
        .error(409, "borrador_no_editable");
    ana.pedir("PUT", &b, Some(&con(&lleno, "version", json!(2))))
        .error(409, "version_desactualizada");
    estado("completo", 3).error(409, "transicion_no_permitida");
    estado("borrador", 3).json(200);
    estado("completo", 4).json(200);

    // Vista previa: la pantalla que sirve el programa lleva la marca
    let pantalla: String = ["/", "/app.js", "/estilos.css"]
        .iter()
        .map(|r| Peticion::nueva("GET", r).enviar(puerto).texto())
        .collect();
    assert!(pantalla.contains("BORRADOR, sin validez tributaria"));

    // Se cierra, vuelve y sigue todo, con la misma sesión
    let rutas = [
        "/sesion",
        &e,
        &format!("{e}/clientes"),
        &b,
        &format!("{e}/borradores"),
    ]
    .map(str::to_owned);
    let antes = rutas.clone().map(|r| ana.ver(&r));
    let (salio, escrito) = programa.cerrar();
    assert_eq!(salio.code(), Some(0), "{escrito}");
    let programa = Programa::arrancar(datos.path());
    let ana = Persona {
        puerto: programa.puerto,
        ..ana
    };
    assert_eq!(rutas.map(|r| ana.ver(&r)), antes);
    assert_eq!(antes[4]["datos"][0]["total"], "67807");

    // Descartado es final y sale de la lista
    let final_ = ana
        .pedir(
            "POST",
            &format!("{b}/estado"),
            Some(&json!({"estado":"descartado","version":5})),
        )
        .json(200);
    assert_eq!(final_["estado"], "descartado");
    ana.pedir(
        "POST",
        &format!("{b}/estado"),
        Some(&json!({"estado":"borrador","version":6})),
    )
    .error(409, "transicion_no_permitida");
    assert_eq!(ana.ver(&format!("{e}/borradores"))["datos"], json!([]));
    let descartados = ana.ver(&format!("{e}/borradores?estado=descartado"));
    assert_eq!(descartados["datos"][0]["id"], creado["id"]);

    // Salir
    assert_eq!(ana.pedir("DELETE", "/sesion", None).estado, 204);
    ana.pedir("GET", "/sesion", None)
        .error(401, "sesion_requerida");
}

fn campos(borrador: &Value) -> Vec<&str> {
    let faltantes = borrador["faltantes"].as_array().expect("faltantes");
    faltantes
        .iter()
        .map(|f| {
            assert!(f["mensaje"].as_str().is_some_and(|m| !m.is_empty()));
            f["campo"].as_str().expect("campo")
        })
        .collect()
}

#[test]
fn casos_a_mano_por_la_api() {
    let datos = tempdir().expect("carpeta");
    let programa = Programa::arrancar(datos.path());
    let ana = Persona::primera(programa.puerto, "ana");
    let creada = ana
        .crear("/empresas", "e", &empresa("11111111-1", "Ejemplo"))
        .json(201);
    let ruta = format!("/empresas/{}/calculo", id(&creada));
    let todo: Value = serde_json::from_str(include_str!("../casos/calculo.json")).expect("JSON");
    for caso in todo["casos"].as_array().expect("casos") {
        let mut entrada = caso["entrada"].clone();
        let mut esperado = caso["totales"].clone();
        if let Some(veces) = caso["repetir"].as_u64() {
            entrada["items"] = json!(vec![entrada["items"][0].clone(); veces as usize]);
            if esperado.is_object() {
                esperado["lineas"] = json!(vec![esperado["lineas"][0].clone(); veces as usize]);
            }
        }
        let respuesta = ana.pedir("POST", &ruta, Some(&entrada));
        match caso["error"].as_str() {
            Some(code) => {
                let mensaje = respuesta.error(422, code);
                let incluye = caso["mensaje_incluye"].as_str().unwrap_or_default();
                assert!(mensaje.contains(incluye), "{}: {mensaje}", caso["nombre"]);
            }
            None => assert_eq!(respuesta.json(200), esperado, "{}", caso["nombre"]),
        }
    }
}
