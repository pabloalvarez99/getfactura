//! Cargar una planilla con el motor directo. Contrato de la tanda B, sección 2.
use std::sync::Arc;

use getfactura_domain::{Accion, Rol};
use getfactura_motor::{Acceso, Clave, ErrorMotor, Motor, OffsetDateTime, a_base64};
use getfactura_storage::{Almacen, Creado};
use serde::Serialize;
use serde_json::{Value, json};
use tempfile::TempDir;

const TITULOS: &str = "documento;rut;descripcion;precio\n";

fn hora(segundos: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000 + segundos).expect("hora")
}

fn clave(clave: &str) -> Clave<'_> {
    Clave {
        ruta: "/planilla",
        clave: Some(clave),
    }
}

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

struct Escena {
    _carpeta: TempDir,
    base: Arc<Almacen>,
    motor: Motor,
    ana: String,
    empresa: String,
    acceso: Acceso,
}

fn escena() -> Escena {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let base = Almacen::abrir(&carpeta.path().join("getfactura.db")).expect("base");
    let base = Arc::new(base);
    let motor = Motor::nuevo(base.clone());
    let ana = base.crear_primer_usuario("ana", "x", 1).expect("cuenta").id;
    let (empresa, acceso) = empresa(&motor, &ana, "1");
    Escena {
        _carpeta: carpeta,
        base,
        motor,
        ana,
        empresa,
        acceso,
    }
}

/// Con los dos clientes de la planilla de ejemplo.
fn empresa(motor: &Motor, ana: &str, vez: &str) -> (String, Acceso) {
    let ficha = |rut: &str, nombre: &str| {
        json!({"identificador": rut, "nombre": nombre, "actividad": "Panadería",
            "direccion": "Calle Inventada 123", "localidad": "Ñuñoa", "correo": "", "telefono": ""})
    };
    let mut cuerpo = ficha("76123456-0", "Ejemplo");
    cuerpo["pais"] = json!("CL");
    let creada = motor.crear_empresa(
        ana,
        cuerpo.to_string().as_bytes(),
        Clave {
            ruta: "/empresas",
            clave: Some(vez),
        },
        1,
    );
    let empresa = visto(creada.map(|creada| creada.valor));
    let empresa = empresa["id"].as_str().expect("id").to_string();
    let acceso = motor.acceso(ana, &empresa, Accion::Editar).expect("acceso");
    for (rut, nombre) in [("11111111-1", "Almacén Uno"), ("22222222-2", "Club Dos")] {
        let cuerpo = ficha(rut, nombre).to_string();
        let clave = format!("{vez}-{rut}");
        let clave = Clave {
            ruta: "/clientes",
            clave: Some(&clave),
        };
        motor
            .crear_cliente(&acceso, cuerpo.as_bytes(), clave, 1)
            .expect("cliente");
    }
    (empresa, acceso)
}

fn por_revisar(archivo: &[u8], repetir: bool) -> String {
    json!({"archivo": a_base64(archivo), "repetir": repetir}).to_string()
}

fn por_crear(archivo: &[u8], huella: &Value, repetir: bool) -> String {
    json!({"archivo": a_base64(archivo), "huella": huella, "repetir": repetir}).to_string()
}

impl Escena {
    fn revisar(&self, archivo: &[u8], repetir: bool) -> Value {
        let cuerpo = por_revisar(archivo, repetir);
        visto(
            self.motor
                .revisar_planilla(&self.acceso, cuerpo.as_bytes(), hora(0)),
        )
    }

    fn crear(&self, cuerpo: &str, vez: &str, hora: OffsetDateTime) -> Result<Value, ErrorMotor> {
        let motor = &self.motor;
        let creada = motor.crear_de_planilla(&self.acceso, cuerpo.as_bytes(), clave(vez), hora);
        creada.map(|Creado { valor, repetido }| json!([visto(Ok(valor)), repetido]))
    }
}

/// La de ejemplo sirve tal cual, y se ve entero lo que va a salir.
#[test]
fn de_la_planilla_de_ejemplo_a_los_borradores() {
    let e = escena();
    let (motor, acceso) = (&e.motor, &e.acceso);
    let ejemplo = motor.planilla_de_ejemplo(acceso).expect("ejemplo").archivo;
    assert_eq!(ejemplo.nombre, "planilla-de-ejemplo.csv");
    let ejemplo = ejemplo.contenido;
    let titulos = String::from_utf8(ejemplo.clone()).expect("UTF-8");
    assert!(
        titulos
            .lines()
            .next()
            .expect("títulos")
            .ends_with(";precio")
    );

    let vista = e.revisar(&ejemplo, false);
    let huella = &vista["huella"];
    assert_eq!(huella.as_str().expect("huella").len(), 64);
    let cliente = |i: usize| vista["documentos"][i]["cliente"]["id"].clone();
    let item = |descripcion: &str, cantidad: &str, precio: &str, impuesto: &str| {
        json!({"descripcion": descripcion, "cantidad": cantidad, "precio_unitario": precio,
            "descuento": null, "impuesto": impuesto})
    };
    let esperado = json!({
        "filas": 3, "borradores": 2, "total": "191245", "moneda": "CLP",
        "documentos": [
            {"documento": "1", "desde": 2, "hasta": 3, "fecha": "2027-01-15",
             "cliente": {"id": cliente(0), "nombre": "Almacén Uno", "identificador": "11111111-1"},
             "notas": "Entregar en la mañana", "total": "71245",
             "items": [item("Harina 25 kg", "3", "15990", "iva"),
                 item("Azúcar 1 kg", "10", "1190", "iva")],
             "situacion": {"tipo": "nuevo"}, "se_crea": true},
            {"documento": "2", "desde": 4, "hasta": 4, "fecha": "2027-01-15",
             "cliente": {"id": cliente(1), "nombre": "Club Dos", "identificador": "22222222-2"},
             "notas": "", "total": "120000",
             "items": [item("Arriendo de salón", "1", "120000", "exento")],
             "situacion": {"tipo": "nuevo"}, "se_crea": true}],
        "cargas": [], "avisos": [], "errores": [], "mas_errores": 0, "huella": huella});
    assert_eq!(vista, esperado);
    let hay = || visto(motor.borradores(acceso, None, "", 1))["datos"].clone();
    assert_eq!(hay(), json!([]), "revisar no guarda");

    let cuerpo = por_crear(&ejemplo, huella, false);
    let creada = e.crear(&cuerpo, "1", hora(1)).expect("crear");
    assert_eq!(creada[1], false);
    let planilla = creada[0]["planilla_id"].as_str().expect("planilla");
    let ids = creada[0]["borradores"].as_array().expect("borradores");
    assert_eq!(ids.len(), 2);
    for (id, documento) in ids
        .iter()
        .zip(vista["documentos"].as_array().expect("lista"))
    {
        let borrador = visto(motor.borrador(acceso, id.as_str().expect("id")));
        assert_eq!(borrador["totales"]["total"], documento["total"]);
        for campo in ["items", "notas", "fecha"] {
            assert_eq!(borrador[campo], documento[campo]);
        }
    }

    // La misma clave da lo mismo, también otro día. Con otro `repetir` u otra huella, no.
    let otra_vez = e.crear(&cuerpo, "1", hora(200_000)).expect("repetir");
    assert_eq!(otra_vez, json!([creada[0], true]));
    let con_otra = cuerpo.replace(huella.as_str().expect("huella"), &"0".repeat(64));
    for otro in [por_crear(&ejemplo, huella, true), con_otra] {
        falla(
            e.crear(&otro, "1", hora(1)),
            "clave_repetida_con_otro_cuerpo",
        );
    }

    // Ya cargada: se dice, y para repetir hay que elegirlo.
    let vista = e.revisar(&ejemplo, false);
    let cuando = "2027-01-15T08:00:01Z";
    assert_eq!(
        (&vista["borradores"], &vista["total"], &vista["cargas"]),
        (
            &json!(0),
            &json!("0"),
            &json!([{"planilla_id": planilla, "creada_en": cuando, "borradores": 2}])
        )
    );
    assert_eq!(
        vista["documentos"][0]["situacion"],
        json!({"tipo": "ya_cargado", "planilla_id": planilla, "creada_en": cuando,
            "descartado": false})
    );
    let cuerpo = por_crear(&ejemplo, &vista["huella"], false);
    falla(e.crear(&cuerpo, "2", hora(1)), "planilla_repetida");
    let cuerpo = por_crear(&ejemplo, &vista["huella"], true);
    falla(e.crear(&cuerpo, "3", hora(1)), "planilla_cambio");
    assert_eq!(e.revisar(&ejemplo, true)["borradores"], 2);
    let cambiada = titulos.replace("1.190", "1.290");
    let vista = e.revisar(cambiada.as_bytes(), false);
    assert_eq!(
        vista["documentos"][0]["situacion"],
        json!({"tipo": "parecido", "planilla_id": planilla, "creada_en": cuando})
    );

    let descartar = || visto(motor.descartar_planilla(acceso, planilla, 1));
    assert_eq!(descartar(), json!({"descartados": 2, "dejados": 0}));
    assert_eq!(descartar(), json!({"descartados": 0, "dejados": 0}));
    let vista = e.revisar(&ejemplo, false);
    assert_eq!(vista["documentos"][1]["situacion"]["descartado"], true);
}

/// Recién bajada se revisa sin errores ni avisos, con los clientes que haya.
#[test]
fn el_ejemplo_usa_los_clientes_de_la_empresa() {
    let e = escena();
    let ficha = |rut: &str, nombre: &str| {
        json!({"identificador": rut, "nombre": nombre, "actividad": "", "direccion": "",
            "localidad": "", "correo": "", "telefono": ""})
    };
    let mut cuerpo = ficha("77654321-7", "Nueva");
    cuerpo["pais"] = json!("CL");
    let de_empresas = Clave {
        ruta: "/empresas",
        clave: Some("nueva"),
    };
    let creada = e
        .motor
        .crear_empresa(&e.ana, cuerpo.to_string().as_bytes(), de_empresas, 1);
    let empresa = visto(creada.map(|creada| creada.valor));
    let empresa = empresa["id"].as_str().expect("id");
    let acceso = e.motor.acceso(&e.ana, empresa, Accion::Editar);
    let acceso = &acceso.expect("acceso");
    let revisar = || {
        let ejemplo = e.motor.planilla_de_ejemplo(acceso).expect("ejemplo");
        let cuerpo = por_revisar(&ejemplo.archivo.contenido, false);
        let vista = e.motor.revisar_planilla(acceso, cuerpo.as_bytes(), hora(0));
        (ejemplo.rut_inventados, visto(vista))
    };

    // Sin clientes lo dice: los de la otra empresa no cuentan.
    let (inventados, vista) = revisar();
    assert!(inventados);
    let errores = vista["errores"].as_array().expect("errores");
    assert!(!errores.is_empty() && errores.iter().all(|error| error["columna"] == "rut"));

    let hay = [
        ("76000001-9", "Zeta"),
        ("15111222-6", "Beta"),
        ("9876543-3", "Alfa"),
    ];
    for (cuantos, (rut, nombre)) in (1..).zip(hay) {
        let cuerpo = ficha(rut, nombre).to_string();
        let clave = Clave {
            ruta: "/clientes",
            clave: Some(nombre),
        };
        e.motor
            .crear_cliente(acceso, cuerpo.as_bytes(), clave, 1)
            .expect("cliente");
        let (inventados, vista) = revisar();
        assert!(!inventados);
        assert_eq!(
            (&vista["errores"], &vista["avisos"]),
            (&json!([]), &json!([]))
        );
        assert_eq!(vista["borradores"], 2);
        let documentos = vista["documentos"].as_array().expect("lista");
        let mut usados: Vec<_> = documentos
            .iter()
            .map(|d| d["cliente"]["identificador"].to_string())
            .collect();
        usados.dedup();
        assert_eq!(usados.len(), cuantos.min(2));
    }
}

/// La fecha vacía es hoy: al otro día ya no es lo que se vio.
#[test]
fn al_otro_dia_se_revisa_de_nuevo() {
    let e = escena();
    let archivo = format!("{TITULOS}1;11111111-1;Pan;5\n");
    let vista = e.revisar(archivo.as_bytes(), false);
    let cuerpo = por_crear(archivo.as_bytes(), &vista["huella"], false);
    falla(e.crear(&cuerpo, "1", hora(86_400)), "planilla_cambio");
    assert!(e.crear(&cuerpo, "1", hora(60)).is_ok());
}

/// Dos ventas iguales se crean las dos, con un aviso.
#[test]
fn los_avisos_dicen_su_fila() {
    let e = escena();
    let archivo = format!("{TITULOS}1;11111111-1;Pan;5\n2;11111111-1;Pan;5\n");
    let vista = e.revisar(archivo.as_bytes(), false);
    assert_eq!(vista["borradores"], 2);
    let aviso = &vista["avisos"][0];
    assert_eq!(
        (&aviso["fila"], &aviso["columna"]),
        (&json!(3), &json!("documento"))
    );
    let mensaje = aviso["mensaje"].as_str().expect("mensaje");
    assert!(mensaje.starts_with("Fila 3, documento: "), "{mensaje}");
}

#[test]
fn se_muestran_cien_errores_y_cuantos_quedan() {
    let e = escena();
    for (malas, se_ven, quedan) in [(1, 1, 0), (100, 100, 0), (101, 100, 1), (130, 100, 30)] {
        let filas: String = (0..malas)
            .map(|n| format!("{n};11111111-1;Pan;1.5\n"))
            .collect();
        let archivo = format!("{TITULOS}{filas}");
        let vista = e.revisar(archivo.as_bytes(), false);
        let errores = vista["errores"].as_array().expect("errores");
        assert_eq!(
            (errores.len(), &vista["mas_errores"]),
            (se_ven, &json!(quedan))
        );
        assert_eq!(
            (&errores[0]["fila"], &errores[0]["columna"]),
            (&json!(2), &json!("precio"))
        );
        assert_eq!(
            (&vista["huella"], &vista["documentos"], &vista["borradores"]),
            (&Value::Null, &json!([]), &json!(0))
        );
        let cuerpo = por_crear(archivo.as_bytes(), &json!("0".repeat(64)), false);
        let mensaje = falla(e.crear(&cuerpo, "1", hora(0)), "planilla_invalida");
        assert_eq!(errores[0]["mensaje"], mensaje);
    }
    // De todo el archivo: sin fila ni columna.
    let vista = e.revisar(b"\xff\xfe\x00", false);
    let error = &vista["errores"][0];
    assert_eq!(
        (&error["fila"], &error["columna"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn lo_que_no_se_entiende_no_llega_a_la_planilla() {
    let e = escena();
    let revisar = |cuerpo: &str| {
        e.motor
            .revisar_planilla(&e.acceso, cuerpo.as_bytes(), hora(0))
    };
    falla(revisar("{"), "json_invalido");
    for archivo in ["*", "YQ", "YQ=", "Y Q==", "YQ==\n", "ñ"] {
        let cuerpo = json!({"archivo": archivo, "repetir": false}).to_string();
        falla(revisar(&cuerpo), "datos_invalidos");
    }
    for huella in ["", "0", &"g".repeat(64), &"0".repeat(65), &"ñ".repeat(32)] {
        let cuerpo = por_crear(b"", &json!(huella), false);
        falla(e.crear(&cuerpo, "1", hora(0)), "datos_invalidos");
    }
}

/// Prueba 11.
#[test]
fn ni_lector_ni_empresa_ajena() {
    let e = escena();
    let (m, nada) = (&e.motor, &b"{}"[..]);
    let archivo = format!("{TITULOS}1;11111111-1;Pan;5\n");
    let vista = e.revisar(archivo.as_bytes(), false);
    let cuerpo = por_crear(archivo.as_bytes(), &vista["huella"], false);
    let creada = e.crear(&cuerpo, "1", hora(0)).expect("crear");
    let planilla = creada[0]["planilla_id"].as_str().expect("planilla");

    let lara = e
        .base
        .agregar_miembro(&e.empresa, "lara", Some("x"), Rol::Lector, 1);
    let lara = lara.expect("miembro").id;
    let ver = &m.acceso(&lara, &e.empresa, Accion::Ver).expect("ver");
    falla(m.planilla_de_ejemplo(ver), "rol_insuficiente");
    falla(m.revisar_planilla(ver, nada, hora(0)), "rol_insuficiente");
    falla(
        m.crear_de_planilla(ver, nada, clave("k"), hora(0)),
        "rol_insuficiente",
    );
    falla(m.descartar_planilla(ver, planilla, 1), "rol_insuficiente");

    let (_, otra) = empresa(m, &e.ana, "2");
    falla(m.descartar_planilla(&otra, planilla, 1), "no_encontrado");
    falla(m.descartar_planilla(&e.acceso, "x", 1), "no_encontrado");
    let en_otra = m.crear_de_planilla(&otra, cuerpo.as_bytes(), clave("9"), hora(0));
    falla(en_otra, "planilla_cambio");
    assert_eq!(visto(m.borradores(&otra, None, "", 1))["datos"], json!([]));
}
