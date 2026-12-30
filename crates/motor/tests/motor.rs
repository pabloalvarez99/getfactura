//! Lo que hará una app: usar el motor directo, sin servidor.
use std::path::Path;
use std::sync::Arc;

use getfactura_domain::{Accion, Rol};
use getfactura_motor::{Acceso, Clave, ErrorMotor, Motor};
use getfactura_storage::Almacen;
use serde::Serialize;
use serde_json::{Value, json};
use tempfile::TempDir;

const AHORA: i64 = 1_800_000_000;
const VACIO: &str =
    r#"{"cliente_id":null,"fecha":null,"notas":"","descuento_global":null,"items":[]}"#;

fn abrir(carpeta: &Path) -> (Arc<Almacen>, Motor) {
    let base = Arc::new(Almacen::abrir(&carpeta.join("getfactura.db")).expect("base"));
    (base.clone(), Motor::nuevo(base))
}

fn clave<'a>(ruta: &'a str, clave: &'a str) -> Clave<'a> {
    Clave {
        ruta,
        clave: Some(clave),
    }
}

fn ficha(identificador: &str, nombre: &str) -> Value {
    json!({"identificador": identificador, "nombre": nombre, "actividad": "Panadería",
        "direccion": "Calle Inventada 123", "localidad": "Ñuñoa", "correo": "", "telefono": ""})
}

fn con(mut base: Value, campo: &str, valor: impl Into<Value>) -> Value {
    base[campo] = valor.into();
    base
}

fn bytes(json: &Value) -> Vec<u8> {
    json.to_string().into_bytes()
}

/// El borrador de ejemplo del contrato: total 67807.
fn ejemplo(cliente: &Value) -> Value {
    json!({"cliente_id": cliente, "fecha": "2026-12-23", "notas": "", "descuento_global": "5",
        "items": [
            {"descripcion": "Harina 25 kg", "cantidad": "3", "precio_unitario": "15990",
             "descuento": {"tipo": "porcentaje", "valor": "10"}, "impuesto": "iva"},
            {"descripcion": "Servicio exento", "cantidad": "1", "precio_unitario": "20000",
             "descuento": null, "impuesto": "exento"}]})
}

/// Lo que verá quien use el motor: el JSON del contrato.
#[track_caller]
fn visto<T: Serialize>(resultado: Result<T, ErrorMotor>) -> Value {
    serde_json::to_value(resultado.expect("debía resultar")).expect("JSON")
}

#[track_caller]
fn falla<T: std::fmt::Debug>(resultado: Result<T, ErrorMotor>, codigo: &str) -> String {
    let error = resultado.expect_err("debía rechazarse");
    assert_eq!(error.codigo, codigo, "{}", error.mensaje);
    error.mensaje
}

fn texto(valor: &Value) -> &str {
    valor.as_str().expect("texto")
}

#[test]
fn recorrido_entero_sin_servidor() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let (base, motor) = abrir(carpeta.path());
    let ana = base.crear_primer_usuario("ana", "x", AHORA);
    let ana = ana.expect("cuenta").id;

    let cuerpo = bytes(&con(
        ficha("11.111.111-1", "Panadería Ejemplo"),
        "pais",
        "CL",
    ));
    let creada = motor.crear_empresa(&ana, &cuerpo, clave("/empresas", "1"), AHORA);
    let empresa = visto(creada.map(|creada| creada.valor));
    assert_eq!(empresa["rol"], "dueno");
    let acceso = motor.acceso(&ana, texto(&empresa["id"]), Accion::Administrar);
    let acceso = acceso.expect("acceso");

    let cuerpo = bytes(&ficha("22222222-2", "Almacén Inventado"));
    let creado = motor.crear_cliente(&acceso, &cuerpo, clave("/clientes", "1"), AHORA);
    let cliente = visto(creado.map(|creado| creado.valor));

    let pedido = ejemplo(&cliente["id"]);
    let creado = motor.crear_borrador(&acceso, &bytes(&pedido), clave("/borradores", "1"), AHORA);
    let borrador = visto(creado.map(|creado| creado.valor));
    assert_eq!(borrador["totales"]["total"], "67807");
    assert_eq!(borrador["faltantes"], json!([]));
    let suelto = json!({"items": pedido["items"], "descuento_global": "5"});
    let suelto = visto(motor.calcular(&acceso, &bytes(&suelto)));
    assert_eq!(suelto, borrador["totales"]);

    let id = texto(&borrador["id"]);
    let completar = br#"{"estado":"completo","version":1}"#;
    let completo = visto(motor.cambiar_estado(&acceso, id, completar, AHORA + 1));
    assert_eq!(completo["estado"], "completo");

    // Se cierra la app: al soltar todo se suelta también el candado de la base.
    drop((base, motor));
    let (_base, motor) = abrir(carpeta.path());
    assert_eq!(visto(motor.empresas(&ana))["datos"][0]["id"], empresa["id"]);
    let acceso = motor.acceso(&ana, texto(&empresa["id"]), Accion::Editar);
    let acceso = acceso.expect("acceso");
    assert_eq!(visto(motor.borrador(&acceso, id)), completo);

    let otro = con(con(pedido, "notas", "Entregar temprano"), "version", 2);
    let editar = |cuerpo: &Value| motor.editar_borrador(&acceso, id, &bytes(cuerpo), AHORA + 2);
    falla(editar(&otro), "borrador_no_editable");
    let volver = br#"{"estado":"borrador","version":2}"#;
    visto(motor.cambiar_estado(&acceso, id, volver, AHORA + 2));
    let editado = visto(editar(&con(otro, "version", 3)));
    assert_eq!(editado["notas"], "Entregar temprano");
    assert_eq!(editado["version"], 4);
    let lista = visto(motor.borradores(&acceso, Some("borrador"), "almacen", 1));
    let esperado = json!({"id": id, "estado": "borrador", "fecha": "2026-12-23",
        "cliente": {"id": cliente["id"], "nombre": "Almacén Inventado", "identificador": "22222222-2"},
        "vendido": "Harina 25 kg", "items": 2, "total": "67807", "moneda": "CLP",
        "actualizado_en": editado["actualizado_en"]});
    assert_eq!(lista["datos"], json!([esperado]));
    // Al buscar, el primer ítem que calza; si calza solo el cliente, el primero.
    for (buscar, vendido) in [
        ("SERVICIÓ", "Servicio exento"),
        (" exento ", "Servicio exento"),
        ("harina", "Harina 25 kg"),
        ("i", "Harina 25 kg"),
        ("almacen", "Harina 25 kg"),
        ("22.222", "Harina 25 kg"),
        ("  ", "Harina 25 kg"),
    ] {
        let lista = visto(motor.borradores(&acceso, None, buscar, 1));
        let esperado = con(esperado.clone(), "vendido", vendido);
        assert_eq!(lista["datos"], json!([esperado]), "{buscar}");
    }

    let vacio = bytes(&con(ejemplo(&Value::Null), "items", json!([])));
    visto(
        motor
            .crear_borrador(&acceso, &vacio, clave("/borradores", "2"), AHORA + 3)
            .map(|c| c.valor),
    );
    let lista = visto(motor.borradores(&acceso, None, "", 1));
    assert_eq!(lista["datos"][0]["vendido"], Value::Null);
    assert_eq!(lista["datos"][0]["items"], 0);
}

/// Los dos toques de la app: primero el borrador, después la empresa.
#[test]
fn del_primer_borrador_a_la_empresa_sin_servidor() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let (base, motor) = abrir(carpeta.path());
    let yo = motor.cuenta_local(AHORA).expect("cuenta").id;
    assert_eq!(motor.borrador_inicial(&yo), Ok(None));
    let pedido = ejemplo(&Value::Null);
    let suelto = json!({"items": pedido["items"], "descuento_global": "5"});
    let suelto = visto(motor.calcular_sin_empresa("CL", &bytes(&suelto)));
    assert_eq!(suelto["total"], "67807");
    let guardado = visto(motor.guardar_inicial(&yo, "CL", &bytes(&pedido), None, AHORA));
    assert_eq!(guardado["contenido"], pedido);
    assert_eq!(guardado["totales"], suelto);
    assert_eq!(guardado["version"], 1);

    drop((base, motor));
    let (_base, motor) = abrir(carpeta.path());
    assert_eq!(motor.cuenta_local(AHORA + 1).expect("la misma").id, yo);
    assert_eq!(visto(motor.borrador_inicial(&yo)), guardado);

    let cuerpo = bytes(&con(ficha("11111111-1", "Ejemplo"), "pais", "CL"));
    let empezar = || motor.empezar(&yo, &cuerpo, Some("1"), AHORA + 2);
    let empezado = empezar().expect("empezar");
    assert!(!empezado.repetido);
    let empezado = visto(Ok(empezado.valor));
    assert_eq!(empezado["empresa"]["rol"], "dueno");
    let borrador = &empezado["borrador"];
    assert_eq!(borrador["totales"], suelto);
    for campo in ["fecha", "notas", "descuento_global", "items"] {
        assert_eq!(borrador[campo], pedido[campo], "{campo}");
    }
    let acceso = motor.acceso(&yo, texto(&empezado["empresa"]["id"]), Accion::Ver);
    let acceso = acceso.expect("acceso");
    assert_eq!(
        &visto(motor.borrador(&acceso, texto(&borrador["id"]))),
        borrador
    );
    assert_eq!(motor.borrador_inicial(&yo), Ok(None));

    let repetido = empezar().expect("repetir");
    assert!(repetido.repetido);
    assert_eq!(visto(Ok(repetido.valor)), empezado);
    let otro_cuerpo = [&cuerpo[..], b" "].concat();
    let otro = motor.empezar(&yo, &otro_cuerpo, Some("1"), AHORA);
    falla(otro, "clave_repetida_con_otro_cuerpo");
}

#[test]
fn el_inicial_sigue_las_reglas_de_un_borrador_y_va_sin_cliente() {
    let e = escena();
    falla(e.motor.cuenta_local(AHORA), "ya_configurado");
    let guardar = |pais: &str, cuerpo: &str, version| {
        e.motor
            .guardar_inicial(&e.ana, pais, cuerpo.as_bytes(), version, AHORA)
    };
    falla(guardar("XX", "{", None), "json_invalido");
    falla(guardar("XX", "{}", None), "datos_invalidos");
    falla(guardar("XX", VACIO, None), "pais_no_soportado");
    let con_fecha = VACIO.replace(r#""fecha":null"#, r#""fecha":"ayer""#);
    falla(guardar("CL", &con_fecha, None), "fecha_invalida");
    let id = "a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03";
    let con_cliente = VACIO.replace("null,\"fecha", &format!("\"{id}\",\"fecha"));
    falla(guardar("CL", &con_cliente, None), "cliente_invalido");
    let malo = con(
        ejemplo(&Value::Null),
        "items",
        json!([{"descripcion": "a", "cantidad": "0",
        "precio_unitario": "1", "descuento": null, "impuesto": "iva"}]),
    );
    let mensaje = falla(guardar("CL", &malo.to_string(), None), "cantidad_invalida");
    assert!(mensaje.starts_with("Ítem 1: "), "{mensaje}");
    assert_eq!(e.motor.borrador_inicial(&e.ana), Ok(None));

    guardar("CL", VACIO, None).expect("guardar");
    falla(guardar("CL", VACIO, None), "version_desactualizada");
    falla(guardar("CL", VACIO, Some(7)), "version_desactualizada");
    assert_eq!(visto(guardar("CL", VACIO, Some(1)))["version"], 2);

    // Lo que rechaza `empezar` deja el inicial donde estaba.
    let sin_nombre = bytes(&con(ficha("11111111-1", ""), "pais", "CL"));
    let motor = &e.motor;
    let empezar = |cuerpo: &[u8], clave| motor.empezar(&e.ana, cuerpo, clave, AHORA);
    falla(empezar(b"{", None), "json_invalido");
    falla(empezar(&sin_nombre, None), "falta_clave_repeticion");
    falla(empezar(&sin_nombre, Some("k")), "nombre_invalido");
    assert_eq!(visto(motor.borrador_inicial(&e.ana))["version"], 2);
    assert_eq!(
        visto(motor.empresas(&e.ana))["datos"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

/// Lo guardado no se entiende: es una falla del programa, no de lo que escribió la persona.
#[test]
fn un_inicial_que_no_se_entiende_no_es_culpa_de_la_persona() {
    let e = escena();
    let guardado = e.base.guardar_inicial(&e.ana, "CL", "{}", None, AHORA);
    let guardado = guardado.expect("guardar");
    let leido = e.motor.borrador_inicial(&e.ana).map(|_| ());
    let empezado = e.motor.empezar(&e.ana, &e.cuerpo, Some("k"), AHORA);
    for error in [
        leido.expect_err("no se entiende"),
        empezado.map(|_| ()).expect_err("no se entiende"),
    ] {
        assert_eq!(error.codigo, "error_interno");
        let detalle = error.detalle.expect("detalle");
        assert!(detalle.contains("borrador inicial guardado"), "{detalle}");
    }
    assert_eq!(e.base.inicial(&e.ana), Ok(Some(guardado)));
    assert_eq!(e.base.empresas_de(&e.ana).expect("empresas").len(), 1);
}

/// La forma del borrador puede cambiar, pero lo ya guardado se tiene que seguir leyendo.
#[test]
fn el_inicial_del_respaldo_de_la_version_2_se_lee_y_pasa_a_la_empresa() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let respaldo =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../storage/tests/respaldos/v2.respaldo");
    let base = carpeta.path().join("getfactura.db");
    Almacen::restaurar(&respaldo, &base, AHORA).expect("restaurar");
    let (_base, motor) = abrir(carpeta.path());
    let yo = motor.cuenta_local(AHORA).expect("cuenta").id;
    let inicial = visto(motor.borrador_inicial(&yo));
    assert_eq!(inicial["version"], 3);
    assert_eq!(inicial["contenido"]["notas"], "segundo");
    assert_eq!(inicial["totales"]["total"], "5087");

    // La misma clave ya usada para crear una empresa no se confunde con la de empezar.
    let cuerpo = bytes(&con(ficha("11111111-1", "Ejemplo"), "pais", "CL"));
    let creada = motor.crear_empresa(&yo, &cuerpo, clave("/empresas", "1"), AHORA);
    let creada = visto(creada.map(|creada| creada.valor));
    let empezado = motor.empezar(&yo, &cuerpo, Some("1"), AHORA);
    let empezado = visto(empezado.map(|empezado| empezado.valor));
    assert_ne!(empezado["empresa"]["id"], creada["id"]);
    assert_eq!(empezado["borrador"]["notas"], "segundo");
    assert_eq!(empezado["borrador"]["totales"], inicial["totales"]);
}

struct Escena {
    _carpeta: TempDir,
    base: Arc<Almacen>,
    motor: Motor,
    ana: String,
    /// El cuerpo con que Ana creó la empresa, con la clave «1».
    cuerpo: Vec<u8>,
    empresa: String,
    acceso: Acceso,
}

fn escena() -> Escena {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let (base, motor) = abrir(carpeta.path());
    let ana = base.crear_primer_usuario("ana", "x", AHORA);
    let ana = ana.expect("cuenta").id;
    let cuerpo = bytes(&con(ficha("11111111-1", "Ejemplo"), "pais", "CL"));
    let creada = motor.crear_empresa(&ana, &cuerpo, clave("/empresas", "1"), AHORA);
    let empresa = texto(&visto(creada.map(|creada| creada.valor))["id"]).to_string();
    let acceso = motor.acceso(&ana, &empresa, Accion::Administrar);
    Escena {
        _carpeta: carpeta,
        base,
        motor,
        ana,
        cuerpo,
        empresa,
        acceso: acceso.expect("acceso"),
    }
}

impl Escena {
    fn borrador(&self, cuerpo: &str) -> Value {
        let clave = clave("/borradores", "b");
        let creado = self
            .motor
            .crear_borrador(&self.acceso, cuerpo.as_bytes(), clave, AHORA);
        visto(creado.map(|creado| creado.valor))
    }

    fn miembro(&self, nombre: &str, rol: Rol) -> String {
        let cuenta = self
            .base
            .agregar_miembro(&self.empresa, nombre, Some("x"), rol, AHORA);
        cuenta.expect("miembro").id
    }
}

#[test]
fn la_repeticion_usa_la_ruta_y_el_cuerpo() {
    let e = escena();
    let crear = |cuerpo: &str, ruta: &str| {
        e.motor
            .crear_borrador(&e.acceso, cuerpo.as_bytes(), clave(ruta, "k"), AHORA)
    };
    let primero = crear(VACIO, "/a").expect("crear");
    let repetido = crear(VACIO, "/a").expect("repetir");
    assert!(!primero.repetido && repetido.repetido);
    assert_eq!(repetido.valor, primero.valor);
    // Cuenta byte a byte: hasta un espacio lo hace otro cuerpo.
    falla(
        crear(&format!("{VACIO} "), "/a"),
        "clave_repetida_con_otro_cuerpo",
    );
    let en_otra = crear(VACIO, "/b").expect("otra ruta");
    assert!(!en_otra.repetido);
    assert_ne!(
        visto(Ok(en_otra.valor))["id"],
        visto(Ok(primero.valor))["id"]
    );
}

#[test]
fn la_clave_de_repeticion_se_revisa_despues_del_json() {
    let e = escena();
    let crear = |cuerpo: &str, clave: Option<&str>| {
        let clave = Clave {
            ruta: "/borradores",
            clave,
        };
        e.motor
            .crear_borrador(&e.acceso, cuerpo.as_bytes(), clave, AHORA)
    };
    falla(crear("{", None), "json_invalido");
    falla(crear("{}", None), "datos_invalidos");
    let con_error = VACIO.replace(r#""fecha":null"#, r#""fecha":"ayer""#);
    falla(crear(&con_error, None), "falta_clave_repeticion");
    let larga = "a".repeat(65);
    for mala in ["", "con espacio", "ñ", &larga] {
        falla(crear(&con_error, Some(mala)), "clave_repeticion_invalida");
    }
    falla(crear(&con_error, Some("k")), "fecha_invalida");
}

#[test]
fn repetir_una_empresa_muestra_el_rol_de_hoy() {
    let e = escena();
    let repetir = || {
        e.motor
            .crear_empresa(&e.ana, &e.cuerpo, clave("/empresas", "1"), AHORA)
    };
    e.miembro("dora", Rol::Dueno);
    e.base.quitar_miembro(&e.empresa, &e.ana).expect("quitar");
    falla(repetir(), "no_encontrado");
    e.base
        .agregar_miembro(&e.empresa, "ana", None, Rol::Lector, AHORA)
        .expect("volver");
    let repetida = repetir().expect("repetir");
    assert!(repetida.repetido);
    assert_eq!(visto(Ok(repetida.valor))["rol"], "lector");
}

#[test]
fn completar_dice_lo_que_falta_y_no_cambia_nada() {
    let e = escena();
    let borrador = e.borrador(VACIO);
    let id = texto(&borrador["id"]);
    let completar = br#"{"estado":"completo","version":1}"#;
    let intento = e.motor.cambiar_estado(&e.acceso, id, completar, AHORA + 1);
    let mensaje = falla(intento, "borrador_incompleto");
    let faltantes = borrador["faltantes"].as_array().expect("faltantes");
    assert_eq!(faltantes.len(), 3);
    for faltante in faltantes {
        assert!(mensaje.contains(texto(&faltante["mensaje"])), "{mensaje}");
    }
    assert_eq!(visto(e.motor.borrador(&e.acceso, id)), borrador);
}

#[test]
fn primero_la_version_despues_la_transicion_y_al_final_lo_que_falta() {
    let e = escena();
    let borrador = e.borrador(VACIO);
    let id = texto(&borrador["id"]);
    let pedir = |estado: &str, version: i64| {
        let cuerpo = bytes(&json!({"estado": estado, "version": version}));
        e.motor.cambiar_estado(&e.acceso, id, &cuerpo, AHORA)
    };
    // «borrador» a «borrador» no se puede, pero la versión vieja se dice antes.
    falla(pedir("borrador", 9), "version_desactualizada");
    falla(pedir("borrador", 1), "transicion_no_permitida");
    falla(pedir("completo", 9), "version_desactualizada");
    falla(pedir("completo", 1), "borrador_incompleto");
    visto(pedir("descartado", 1));
    falla(pedir("completo", 2), "transicion_no_permitida");
}

#[test]
fn el_descuento_global_vuelve_al_leer() {
    let e = escena();
    let borrador = e.borrador(&ejemplo(&Value::Null).to_string());
    let leido = visto(e.motor.borrador(&e.acceso, texto(&borrador["id"])));
    assert_eq!(leido["descuento_global"], "5");
    assert_eq!(leido["totales"]["descuento_global"], "3159");
}

#[test]
fn sin_acceso_o_sin_rol_no_se_cambia_nada() {
    let e = escena();
    let borrador = e.borrador(VACIO);
    let id = texto(&borrador["id"]);
    let lara = e.miembro("lara", Rol::Lector);
    let acceso = |usuario: &str, accion| e.motor.acceso(usuario, &e.empresa, accion);
    falla(acceso("nadie", Accion::Ver), "no_encontrado");
    falla(e.motor.acceso(&lara, "otra", Accion::Ver), "no_encontrado");
    falla(acceso(&lara, Accion::Editar), "rol_insuficiente");

    // Con un acceso para ver, ninguna función que cambia algo la deja pasar.
    let ver = &acceso(&lara, Accion::Ver).expect("ver");
    let (m, nada) = (&e.motor, &b"{}"[..]);
    let k = || clave("/x", "k");
    falla(m.editar_empresa(ver, nada, AHORA), "rol_insuficiente");
    falla(m.crear_cliente(ver, nada, k(), AHORA), "rol_insuficiente");
    falla(m.editar_cliente(ver, id, nada, AHORA), "rol_insuficiente");
    falla(m.crear_borrador(ver, nada, k(), AHORA), "rol_insuficiente");
    falla(m.editar_borrador(ver, id, nada, AHORA), "rol_insuficiente");
    falla(m.cambiar_estado(ver, id, nada, AHORA), "rol_insuficiente");
    assert_eq!(visto(m.borrador(ver, id)), borrador);
}

#[test]
fn la_misma_clave_de_otra_persona_es_otra_peticion() {
    let e = escena();
    let edu = e.miembro("edu", Rol::Editor);
    let de_edu = e.motor.acceso(&edu, &e.empresa, Accion::Editar);
    let de_edu = de_edu.expect("acceso");
    let crear = |acceso: &Acceso| {
        let creado = e
            .motor
            .crear_borrador(acceso, VACIO.as_bytes(), clave("/a", "k"), AHORA);
        creado.expect("crear")
    };
    let de_ana = crear(&e.acceso);
    let otro = crear(&de_edu);
    assert!(!otro.repetido);
    assert_ne!(otro.valor, de_ana.valor);
    assert!(crear(&de_edu).repetido);
}
