//! Las acciones de una empresa ya creada, contra lo que responde el programa por HTTP.
pub mod servidor;

use std::collections::BTreeSet;

use getfactura_motor::a_base64;
use getfactura_storage::TipoSesion;

use super::*;
use servidor::{Servidor, orden};

/// Lo que va en `Authorization`, y su SHA-256: es lo que guarda la base.
const TOKEN: &str = "token de la prueba";
const TOKEN_HASH: [u8; 32] = [
    0x22, 0xda, 0x3d, 0x17, 0x8f, 0x9e, 0x2a, 0x65, 0x06, 0x68, 0x2c, 0x38, 0xa6, 0x10, 0xbd, 0x78,
    0x54, 0x22, 0x9a, 0x4a, 0xbe, 0xce, 0x63, 0xf0, 0x87, 0x16, 0x48, 0x8f, 0x04, 0xe7, 0xe6, 0xa1,
];
pub const NADIE: &str = "00000000-0000-4000-8000-000000000000";

fn ficha(identificador: &str, nombre: &str) -> Value {
    json!({"identificador": identificador, "nombre": nombre, "actividad": "Almacén",
        "direccion": "Pasaje Falso 45", "localidad": "Maipú", "correo": "", "telefono": ""})
}

fn con(mut json: Value, campo: &str, valor: impl Into<Value>) -> Value {
    json[campo] = valor.into();
    json
}

fn id(respuesta: &Value) -> String {
    let id = respuesta["id"].as_str();
    id.unwrap_or_else(|| panic!("{respuesta}")).to_string()
}

/// Un solo pedido, que tiene que salir bien.
fn bien(base: &Path, accion: &str, datos: Value) -> Value {
    let (respuestas, error) = correr("pedidos", base, &[pedido(accion, datos)]);
    assert_eq!(error, "");
    assert!(respuestas[0]["error"].is_null(), "{}", respuestas[0]);
    respuestas[0]["ok"].clone()
}

/// Una app con su empresa, un cliente y dos borradores, y una empresa de otra persona.
struct Escena {
    carpeta: TempDir,
    base: PathBuf,
    empresa: String,
    ajena: String,
    cliente: String,
    borrador: String,
}

fn escena() -> Escena {
    let (carpeta, base) = base_nueva();
    let empezado = bien(
        &base,
        "empezar",
        json!({"empresa": empresa(), "clave": "e"}),
    );
    let empresa_id = id(&empezado["empresa"]);
    let otra = bien(
        &base,
        "empezar",
        json!({"empresa": empresa(), "clave": "otra"}),
    );
    let ajena = id(&otra["empresa"]);
    let cliente = json!({"empresa_id": empresa_id, "clave": "c",
        "cliente": ficha("22222222-2", "Almacén Ñandú")});
    let cliente = id(&bien(&base, "crear_cliente", cliente));
    let nuevo = |cliente: Value, clave: &str| {
        let borrador = con(borrador("nota"), "cliente_id", cliente);
        json!({"empresa_id": empresa_id, "clave": clave, "borrador": borrador})
    };
    bien(&base, "crear_borrador", nuevo(Value::Null, "b1"));
    let borrador = id(&bien(&base, "crear_borrador", nuevo(json!(cliente), "b2")));

    let almacen = Almacen::abrir(&base).expect("abrir");
    let yo = almacen.cuenta_local(1).expect("cuenta").id;
    // Otra cuenta sin clave, como la local: así la base sigue siendo de una app.
    almacen
        .agregar_miembro(
            &ajena,
            "beto",
            Some("sin clave"),
            getfactura_domain::Rol::Dueno,
            1,
        )
        .expect("beto");
    almacen.quitar_miembro(&ajena, &yo).expect("quitar");
    // Para entrar por la API con la misma cuenta. Vence en 2096.
    almacen
        .crear_sesion(&yo, TipoSesion::Api, TOKEN_HASH, 1, 4_000_000_000)
        .expect("sesión");
    soltar(almacen, &base);
    Escena {
        carpeta,
        base,
        empresa: empresa_id,
        ajena,
        cliente,
        borrador,
    }
}

/// Lo mismo, pedido por los dos lados.
#[derive(Clone)]
struct Caso {
    accion: &'static str,
    /// Los `datos`, sin el cuerpo ni la clave.
    datos: Value,
    /// Cómo se llama el cuerpo en el puente, y su texto exacto.
    cuerpo: Option<(&'static str, String)>,
    clave: Option<&'static str>,
    metodo: &'static str,
    /// Después de `/empresas/`.
    ruta: String,
}

impl Caso {
    fn ver(accion: &'static str, datos: Value, ruta: String) -> Caso {
        Caso {
            accion,
            datos,
            cuerpo: None,
            clave: None,
            metodo: "GET",
            ruta,
        }
    }

    fn mandar(self, metodo: &'static str, campo: &'static str, cuerpo: Value) -> Caso {
        self.tal_cual(metodo, campo, cuerpo.to_string())
    }

    fn tal_cual(self, metodo: &'static str, campo: &'static str, cuerpo: String) -> Caso {
        Caso {
            metodo,
            cuerpo: Some((campo, cuerpo)),
            ..self
        }
    }

    fn clave(self, clave: &'static str) -> Caso {
        Caso {
            clave: Some(clave),
            ..self
        }
    }

    /// Los campos de `datos`, cada uno con su texto en JSON.
    fn campos(&self) -> Vec<(String, String)> {
        let datos = self.datos.as_object().expect("objeto").iter();
        let mut campos: Vec<_> = datos.map(|(n, v)| (n.clone(), v.to_string())).collect();
        if let Some((campo, cuerpo)) = &self.cuerpo {
            campos.push((campo.to_string(), cuerpo.clone()));
        }
        if let Some(clave) = self.clave {
            campos.push(("clave".into(), json!(clave).to_string()));
        }
        campos
    }

    fn pedido(&self) -> Value {
        escribir(self.accion, &self.campos())
    }
}

/// Como texto: así puede llevar un campo repetido, y el cuerpo va tal cual.
fn escribir(accion: &str, campos: &[(String, String)]) -> Value {
    let campos: Vec<_> = campos.iter().map(|(n, v)| format!("\"{n}\":{v}")).collect();
    json!(format!(
        r#"{{"accion":"{accion}","datos":{{{}}}}}"#,
        campos.join(",")
    ))
}

/// Un pedido bueno de cada acción de la API, en la empresa `e`. Las que cambian algo, al final.
fn uno_de_cada(escena: &Escena, e: &str) -> Vec<Caso> {
    let Escena {
        cliente, borrador, ..
    } = escena;
    let en = json!({"empresa_id": e});
    let un_cliente = con(en.clone(), "cliente_id", cliente.as_str());
    let un_borrador = con(en.clone(), "borrador_id", borrador.as_str());
    let pagina = con(con(en.clone(), "buscar", ""), "pagina", 1);
    let calculo = json!({"items": items(), "descuento_global": "5"});
    let nuevo = con(super::borrador("ñu"), "cliente_id", cliente.as_str());
    vec![
        Caso::ver("empresa", en.clone(), e.to_string()),
        Caso::ver("clientes", pagina.clone(), format!("{e}/clientes")),
        Caso::ver(
            "cliente",
            un_cliente.clone(),
            format!("{e}/clientes/{cliente}"),
        ),
        Caso::ver(
            "borradores",
            con(pagina, "estado", Value::Null),
            format!("{e}/borradores"),
        ),
        Caso::ver(
            "borrador",
            un_borrador.clone(),
            format!("{e}/borradores/{borrador}"),
        ),
        Caso::ver("calcular_borrador", en.clone(), format!("{e}/calculo"))
            .mandar("POST", "borrador", calculo),
        Caso::ver("editar_empresa", en.clone(), e.to_string()).mandar(
            "PUT",
            "empresa",
            con(ficha("11111111-1", "Otro nombre"), "version", 1),
        ),
        Caso::ver("crear_cliente", en.clone(), format!("{e}/clientes"))
            .mandar("POST", "cliente", ficha("33333333-3", "Nuevo"))
            .clave("n"),
        Caso::ver(
            "editar_cliente",
            un_cliente,
            format!("{e}/clientes/{cliente}"),
        )
        .mandar(
            "PUT",
            "cliente",
            con(ficha("22222222-2", "Editado"), "version", 1),
        ),
        Caso::ver("crear_borrador", en, format!("{e}/borradores"))
            .mandar("POST", "borrador", nuevo.clone())
            .clave("n"),
        Caso::ver(
            "editar_borrador",
            un_borrador.clone(),
            format!("{e}/borradores/{borrador}"),
        )
        .mandar("PUT", "borrador", con(nuevo, "version", 1)),
        Caso::ver(
            "cambiar_estado",
            un_borrador,
            format!("{e}/borradores/{borrador}/estado"),
        )
        .mandar(
            "POST",
            "cambio",
            json!({"estado": "completo", "version": 2}),
        ),
    ]
}

fn de<'a>(casos: &'a [Caso], accion: &str) -> &'a Caso {
    let caso = casos.iter().find(|caso| caso.accion == accion);
    caso.expect("acción")
}

/// Solo pueden cambiar las horas y el id de lo que se crea.
fn sin_lo_que_cambia(caso: &Caso, mut respuesta: Value) -> Value {
    fn sin_horas(json: &mut Value) {
        match json {
            Value::Object(campos) => campos.iter_mut().for_each(|(nombre, valor)| {
                if ["creado_en", "actualizado_en", "creada_en"].contains(&&**nombre) {
                    assert!(valor.is_string());
                    *valor = Value::Null;
                }
                sin_horas(valor);
            }),
            Value::Array(todos) => todos.iter_mut().for_each(sin_horas),
            _ => {}
        }
    }
    sin_horas(&mut respuesta);
    if caso.accion == "crear_de_planilla" && respuesta["ok"].is_object() {
        let hecho = &mut respuesta["ok"];
        assert!(hecho["planilla_id"].take().is_string());
        let borradores = hecho["borradores"].as_array_mut().expect("lista");
        assert!(borradores.iter_mut().all(|id| id.take().is_string()));
    } else if caso.accion.starts_with("crear_") && respuesta["ok"].is_object() {
        id(&respuesta["ok"]);
        respuesta["ok"]["id"] = Value::Null;
    }
    respuesta
}

/// La misma base, copiada, para el puente y para la API: los mismos pedidos, en el mismo orden.
#[test]
fn cada_accion_responde_lo_mismo_que_la_api() {
    let escena = escena();
    let e = &escena.empresa;
    let buenos = uno_de_cada(&escena, e);
    let bueno = |accion: &str| de(&buenos, accion).clone();
    let con_datos = |accion: &str, campo: &str, valor: Value, ruta: String| {
        let mut caso = bueno(accion);
        caso.datos[campo] = valor;
        Caso { ruta, ..caso }
    };
    let cuerpo = |accion: &str, cambiar: &dyn Fn(&str) -> String| {
        let mut caso = bueno(accion);
        let (_, cuerpo) = caso.cuerpo.as_mut().expect("cuerpo");
        let nuevo = cambiar(cuerpo);
        assert_ne!(*cuerpo, nuevo, "{accion}");
        *cuerpo = nuevo;
        caso
    };
    let lista = |accion: &str, campo: &str, valor: Value, consulta: &str| {
        con_datos(accion, campo, valor, format!("{e}/{accion}?{consulta}"))
    };

    let mut casos: Vec<(Caso, &str)> = vec![
        (
            lista("clientes", "buscar", json!("ñandu"), "buscar=%C3%B1andu"),
            "",
        ),
        (lista("clientes", "pagina", json!(2), "pagina=2"), ""),
        (
            lista("clientes", "pagina", json!(0), "pagina=0"),
            "consulta_invalida",
        ),
        (
            lista(
                "borradores",
                "buscar",
                json!("22.222.222-2"),
                "buscar=22.222.222-2",
            ),
            "",
        ),
        (
            lista(
                "borradores",
                "buscar",
                json!("HARÍNA"),
                "buscar=HAR%C3%8DNA",
            ),
            "",
        ),
        (
            lista(
                "borradores",
                "buscar",
                json!("EXÉNTO"),
                "buscar=EX%C3%89NTO",
            ),
            "",
        ),
        (
            lista("borradores", "estado", json!("completo"), "estado=completo"),
            "",
        ),
        (
            lista("borradores", "estado", json!("raro"), "estado=raro"),
            "consulta_invalida",
        ),
        (
            lista("borradores", "pagina", json!(0), "pagina=0"),
            "consulta_invalida",
        ),
        (
            con_datos(
                "cliente",
                "cliente_id",
                json!(NADIE),
                format!("{e}/clientes/{NADIE}"),
            ),
            "no_encontrado",
        ),
        (
            con_datos(
                "borrador",
                "borrador_id",
                json!("x"),
                format!("{e}/borradores/x"),
            ),
            "no_encontrado",
        ),
        (
            bueno("crear_cliente").clave("con espacio"),
            "clave_repeticion_invalida",
        ),
        (
            cuerpo("crear_cliente", &|c| c.replace("33333333-3", "33333333-4")),
            "identificador_invalido",
        ),
        (
            cuerpo("crear_cliente", &|c| c.replace("33333333-3", "22222222-2")),
            "cliente_repetido",
        ),
        (
            cuerpo("crear_borrador", &|c| c.replace(&escena.cliente, NADIE)),
            "cliente_invalido",
        ),
        (
            cuerpo("calcular_borrador", &|c| c.replace(r#""3""#, r#""0""#)),
            "cantidad_invalida",
        ),
        (
            cuerpo("cambiar_estado", &|c| c.replace("completo", "raro")),
            "datos_invalidos",
        ),
    ];
    // Cortado a 32 bits, 4294967297 sería la página 1.
    let malas = [
        json!(-1),
        json!(1u64 << 32),
        json!(4_294_967_297_u64),
        json!(1e30),
        json!(1.5),
    ];
    for accion in ["clientes", "borradores"] {
        for mala in &malas {
            let caso = lista(accion, "pagina", mala.clone(), &format!("pagina={mala}"));
            casos.push((caso, "consulta_invalida"));
        }
    }
    // Primero si la empresa es suya, después la página.
    let mut ajena = de(&uno_de_cada(&escena, &escena.ajena), "clientes").clone();
    ajena.datos["pagina"] = json!(-1);
    ajena.ruta += "?pagina=-1";
    casos.push((ajena, "no_encontrado"));
    // En cada cuerpo, un campo de más, uno repetido y otro tipo.
    for caso in buenos.iter().filter(|caso| caso.cuerpo.is_some()) {
        let torcidos: [&dyn Fn(&str) -> String; 4] = [
            &|c| c.replacen('{', r#"{"x":1,"#, 1),
            &|c| {
                let fin = c.find("\":").expect("campo");
                let campo = &c[1..=fin];
                c.replacen('{', &format!("{{{campo}:null,"), 1)
            },
            &|_| "[]".to_string(),
            &|_| r#""Rosa Secreta""#.to_string(),
        ];
        for torcer in torcidos {
            casos.push((cuerpo(caso.accion, torcer), "datos_invalidos"));
        }
    }
    // Ninguna deja ver que la empresa ajena existe.
    for otra in [escena.ajena.as_str(), NADIE, "x"] {
        let todos = uno_de_cada(&escena, otra).into_iter();
        casos.extend(todos.map(|caso| (caso, "no_encontrado")));
    }
    casos.extend(buenos.iter().cloned().map(|caso| (caso, "")));
    // Ya cambió todo: con la versión vieja no se puede, y completo no se edita.
    for accion in [
        "editar_empresa",
        "editar_cliente",
        "editar_borrador",
        "cambiar_estado",
    ] {
        casos.push((bueno(accion), "version_desactualizada"));
    }
    casos.push((
        cuerpo("editar_borrador", &|c| {
            c.replace(r#""version":1"#, r#""version":3"#)
        }),
        "borrador_no_editable",
    ));
    casos.push((
        cuerpo("cambiar_estado", &|c| {
            c.replace(r#""version":2"#, r#""version":3"#)
        }),
        "transicion_no_permitida",
    ));
    // La misma clave otra vez, y con otro cuerpo.
    for accion in ["crear_cliente", "crear_borrador"] {
        casos.push((bueno(accion), ""));
        let otro = cuerpo(accion, &|c| c.replacen('{', "{ ", 1));
        casos.push((otro, "clave_repetida_con_otro_cuerpo"));
    }

    comparar(&escena, &casos);
}

/// Los mismos pedidos por los dos lados, cada uno con el código que debe dar.
fn comparar(escena: &Escena, casos: &[(Caso, &str)]) {
    let copia = escena.carpeta.path().join("copia");
    std::fs::create_dir(&copia).expect("crear");
    std::fs::copy(&escena.base, copia.join("getfactura.db")).expect("copiar");
    let pedidos: Vec<_> = casos.iter().map(|(caso, _)| caso.pedido()).collect();
    let (respuestas, error) = correr("pedidos", &escena.base, &pedidos);
    assert_eq!(respuestas.len(), casos.len());
    assert_eq!(error, "");
    assert!(!json!(respuestas).to_string().contains("Secreta"));

    let api = Servidor::arrancar(&copia);
    for ((caso, codigo), del_puente) in casos.iter().zip(respuestas) {
        let cuerpo = caso.cuerpo.as_ref().map(|(_, texto)| texto.as_str());
        let respuesta = api.pedir(caso.metodo, &caso.ruta, cuerpo, caso.clave);
        let de_la_api = match respuesta.estado {
            200 | 201 => json!({"ok": respuesta.cuerpo}),
            _ => respuesta.cuerpo,
        };
        let nota = format!("{} {} {cuerpo:?}", caso.accion, caso.ruta);
        let vino = del_puente["error"]["code"].as_str().unwrap_or_default();
        assert_eq!(vino, *codigo, "{nota}: {del_puente}");
        assert_eq!(
            sin_lo_que_cambia(caso, del_puente),
            sin_lo_que_cambia(caso, de_la_api),
            "{nota}"
        );
    }
}

/// En la empresa `e`, y la planilla que se descarta.
fn de_planillas(e: &str, huella: &str, planilla: &str) -> [Caso; 3] {
    let en = json!({"empresa_id": e});
    let archivo =
        a_base64("documento;rut;precio;descripcion\n7;22222222-2;990;Ñoquis\n".as_bytes());
    let revisar = json!({"archivo": archivo, "repetir": false});
    [
        Caso::ver(
            "revisar_planilla",
            en.clone(),
            format!("{e}/planilla/revisar"),
        )
        .mandar("POST", "planilla", revisar.clone()),
        Caso::ver("crear_de_planilla", en.clone(), format!("{e}/planilla"))
            .mandar("POST", "planilla", con(revisar, "huella", huella))
            .clave("p"),
        Caso {
            metodo: "POST",
            ..Caso::ver(
                "descartar_planilla",
                con(en, "planilla_id", planilla),
                format!("{e}/planillas/{planilla}/descartar"),
            )
        },
    ]
}

fn uno(base: &Path, caso: &Caso) -> Value {
    let (respuestas, _) = correr("pedidos", base, &[caso.pedido()]);
    assert!(respuestas[0]["error"].is_null(), "{}", respuestas[0]);
    respuestas[0]["ok"].clone()
}

/// Revisar, y crear con la huella que dio.
fn crear_con_su_huella(escena: &Escena, repetir: bool) -> (Caso, Caso) {
    let con_repetir = |mut caso: Caso| {
        let (_, cuerpo) = caso.cuerpo.as_mut().expect("cuerpo");
        *cuerpo = cuerpo.replace("\"repetir\":false", &format!("\"repetir\":{repetir}"));
        caso
    };
    let [revisar, ..] = de_planillas(&escena.empresa, "", NADIE);
    let revisar = con_repetir(revisar);
    let vista = uno(&escena.base, &revisar);
    let huella = vista["huella"].as_str().expect("huella");
    let [_, crear, _] = de_planillas(&escena.empresa, huella, NADIE);
    (revisar, con_repetir(crear))
}

#[test]
fn una_planilla_responde_lo_mismo_que_la_api() {
    let escena = escena();
    let e = &escena.empresa;
    let cero = "0".repeat(64);
    let (revisar, crear) = crear_con_su_huella(&escena, false);
    let creada = uno(&escena.base, &crear);
    let planilla = creada["planilla_id"].as_str().expect("planilla");
    let (_, repetida) = crear_con_su_huella(&escena, false);
    let [_, _, descartar] = de_planillas(e, &cero, planilla);
    let [_, cambio, no_esta] = de_planillas(e, &cero, NADIE);

    let mut casos = vec![
        (revisar.clone(), ""),
        // La creó el puente: la API la reconoce.
        (crear.clone(), ""),
        (repetida.clone().clave("otra"), "planilla_repetida"),
        (cambio.clone().clave("otra"), "planilla_cambio"),
        (cambio, "clave_repetida_con_otro_cuerpo"),
        (repetida.clave("con espacio"), "clave_repeticion_invalida"),
        (no_esta, "no_encontrado"),
    ];
    for otra in [escena.ajena.as_str(), NADIE, "x"] {
        let todos = de_planillas(otra, &cero, planilla);
        casos.extend(todos.map(|caso| (caso, "no_encontrado")));
    }
    for (caso, _) in casos.clone().iter().take(2) {
        for torcido in ["[]", "{}", r#""Rosa Secreta""#] {
            let (metodo, campo) = (caso.metodo, caso.cuerpo.as_ref().expect("cuerpo").0);
            let torcido = caso.clone().tal_cual(metodo, campo, torcido.into());
            casos.push((torcido, "datos_invalidos"));
        }
    }
    casos.extend([(descartar.clone(), ""), (descartar, ""), (revisar, "")]);
    comparar(&escena, &casos);

    let en = json!({"empresa_id": e});
    let ejemplo = bien(&escena.base, "planilla_de_ejemplo", en);
    assert_eq!(ejemplo["nombre"], "planilla-de-ejemplo.csv");
    assert_eq!(ejemplo["rut_inventados"], false);
    let marca = a_base64("\u{feff}documento;".as_bytes());
    let contenido = ejemplo["contenido"].as_str().expect("base64");
    assert!(contenido.starts_with(marca.trim_end_matches('=').get(..16).expect("marca")));
}

/// La cuenta, la ruta, la clave y el cuerpo son los mismos: la API no crea otro, lo repite.
#[test]
fn la_api_reconoce_lo_que_creo_el_puente() {
    let escena = escena();
    let casos = uno_de_cada(&escena, &escena.empresa);
    let casos = ["crear_cliente", "crear_borrador"].map(|accion| de(&casos, accion).clone());
    let creados = casos.clone().map(|caso| {
        let (respuestas, _) = correr("pedidos", &escena.base, &[caso.pedido(), caso.pedido()]);
        assert_eq!(respuestas[0], respuestas[1]);
        respuestas[0]["ok"].clone()
    });
    let api = Servidor::arrancar(escena.carpeta.path());
    for (caso, creado) in casos.iter().zip(creados) {
        let cuerpo = caso.cuerpo.as_ref().map(|(_, texto)| texto.as_str());
        let respuesta = api.pedir(caso.metodo, &caso.ruta, cuerpo, caso.clave);
        assert_eq!(respuesta.estado, 201);
        assert!(respuesta.repetida, "{}", caso.accion);
        assert_eq!(respuesta.cuerpo, creado);
    }
}

#[test]
fn los_datos_torcidos_se_rechazan_en_cada_accion() {
    let escena = escena();
    let mut buenos: Vec<_> = uno_de_cada(&escena, &escena.empresa)
        .iter()
        .map(|caso| (caso.accion, caso.campos()))
        .collect();
    let archivo = escena.carpeta.path().join("no-se-crea.respaldo");
    let archivo = ("archivo".to_string(), json!(archivo).to_string());
    buenos.push(("respaldar", vec![archivo]));
    buenos.push(("resumen", vec![]));
    let planillas = de_planillas(&escena.empresa, &"0".repeat(64), NADIE);
    buenos.extend(planillas.iter().map(|caso| (caso.accion, caso.campos())));
    assert_eq!(buenos.len(), 17);
    let mut pedidos = Vec::new();
    for (accion, campos) in &buenos {
        let mut sobra = campos.clone();
        sobra.push(("usuario_id".into(), r#""Rosa Secreta""#.into()));
        pedidos.push(escribir(accion, &sobra));
        for i in 0..campos.len() {
            let mut falta = campos.clone();
            falta.remove(i);
            pedidos.push(escribir(accion, &falta));
            let mut repetido = campos.clone();
            repetido.push(campos[i].clone());
            pedidos.push(escribir(accion, &repetido));
            let mut otro_tipo = campos.clone();
            otro_tipo[i].1 = "[]".into();
            pedidos.push(escribir(accion, &otro_tipo));
        }
    }
    let (respuestas, error) = correr("pedidos", &escena.base, &pedidos);
    assert_eq!(respuestas.len(), pedidos.len());
    for (respuesta, pedido) in respuestas.iter().zip(&pedidos) {
        println!("{:.200}", pedido.to_string());
        es_error(respuesta, "datos_invalidos");
    }
    assert!(!json!(respuestas).to_string().contains("Secreta"));
    assert_eq!(error, "");
    assert!(!escena.carpeta.path().join("no-se-crea.respaldo").exists());
}

/// Guardar, leer y respaldar desde varios hilos. Un respaldo se recupera con la orden.
#[test]
fn respaldar_mientras_otros_guardan() {
    let escena = escena();
    let e = &escena.empresa;
    let guardar = |clave: &str| {
        pedido(
            "crear_borrador",
            json!({"empresa_id": e, "borrador": borrador("a la vez"), "clave": clave}),
        )
    };
    let lista = |pagina: u32| {
        pedido(
            "borradores",
            json!({"empresa_id": e, "estado": null, "buscar": "", "pagina": pagina}),
        )
    };
    let archivo = |n: &str| escena.carpeta.path().join(format!("{n}.respaldo"));
    let pedidos = [
        pedido("respaldar", json!({"archivo": archivo("#")})),
        guardar("a-#"),
        guardar("a-#"),
        guardar("b-#"),
        guardar("c-#"),
        lista(1),
        pedido(
            "clientes",
            json!({"empresa_id": e, "buscar": "", "pagina": 1}),
        ),
        pedido(
            "borrador",
            json!({"empresa_id": e, "borrador_id": escena.borrador}),
        ),
    ];
    let (respuestas, error) = correr("hilos", &escena.base, &pedidos);
    assert_eq!(respuestas.len(), 8 * 25, "{}", respuestas[0]);
    assert_eq!(error, "");
    for respuesta in &respuestas {
        assert!(respuesta["error"].is_null(), "{respuesta}");
    }
    assert_eq!(
        respuestas
            .iter()
            .filter(|r| **r == json!({"ok": {}}))
            .count(),
        25
    );

    // Los dos de antes y 25 por cada clave: la misma clave en dos hilos crea uno solo.
    let cuantos = |base: &Path| {
        let (respuestas, _) = correr("pedidos", base, &[lista(1), lista(2)]);
        let paginas = respuestas.iter().map(|r| r["ok"]["datos"].as_array());
        paginas
            .map(|datos| datos.expect("datos").len())
            .sum::<usize>()
    };
    assert_eq!(cuantos(&escena.base), 2 + 3 * 25);
    let mut antes = 2;
    for n in ["0", "12", "24"] {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let respaldo = archivo(n);
        let salida = orden(
            carpeta.path(),
            &["restaurar", respaldo.to_str().expect("ruta")],
        );
        assert!(salida.status.success(), "{salida:?}");
        assert!(!String::from_utf8_lossy(&salida.stdout).contains("no trae huella"));
        let hay = cuantos(&carpeta.path().join("getfactura.db"));
        assert!((antes..=77).contains(&hay), "{n}: {hay}");
        antes = hay;
    }
}

/// Los textos son los de la orden de la terminal.
#[test]
fn si_no_se_puede_respaldar_dice_lo_mismo_que_la_orden() {
    let (carpeta, base) = base_nueva();
    let ocupado = carpeta.path().join("ocupado.txt");
    std::fs::write(&ocupado, "mis notas").expect("escribir");
    let sin_carpeta = carpeta.path().join("no-existe/copia.respaldo");
    let a_medias = carpeta.path().join("copia.a-medias");
    let respaldar = |archivo: &Path| {
        let (respuestas, error) = correr(
            "pedidos",
            &base,
            &[pedido("respaldar", json!({"archivo": archivo}))],
        );
        es_error(&respuestas[0], "respaldo_no_disponible");
        let mensaje = respuestas[0]["error"]["message"].as_str().expect("mensaje");
        (mensaje.to_string(), error)
    };
    let en_terminal = |archivo: &Path| {
        let archivo = archivo.to_str().expect("ruta");
        let salida = orden(carpeta.path(), &["respaldar", archivo]);
        assert_eq!(salida.status.code(), Some(1));
        String::from_utf8(salida.stderr).expect("texto")
    };
    for archivo in [&ocupado, &a_medias] {
        let (mensaje, error) = respaldar(archivo);
        assert_eq!(error, "");
        assert_eq!(en_terminal(archivo), format!("getfactura: {mensaje}\n"));
        assert!(mensaje.starts_with(char::is_uppercase), "{mensaje}");
    }
    assert_eq!(std::fs::read(&ocupado).expect("leer"), b"mis notas");

    // El detalle técnico va a la salida de errores: la terminal lo muestra y la app no.
    let (mensaje, error) = respaldar(&sin_carpeta);
    assert!(
        mensaje.contains("Revisa que esa carpeta exista"),
        "{mensaje}"
    );
    let detalle = error.strip_prefix("getfactura: ").expect("detalle");
    assert!(!mensaje.contains(detalle.trim()) && !mensaje.contains("Detalle"));
    assert_eq!(
        en_terminal(&sin_carpeta),
        format!("getfactura: {mensaje} Detalle: {detalle}")
    );

    for corta in ["copia.respaldo", "./copia.respaldo", "", "~/copia.respaldo"] {
        let (mensaje, error) = respaldar(Path::new(corta));
        assert!(mensaje.contains("ruta completa"), "{mensaje}");
        assert_eq!(error, "");
        assert!(corta.is_empty() || !Path::new(corta).exists());
    }
}

/// De `empezar` a `respaldar`, en un solo programa, y con la memoria vigilada.
#[test]
fn recorrido_entero_de_una_persona() {
    let vigilar = ["-fsanitize=address", "-fno-omit-frame-pointer", "-g"];
    let vigilado = compilar("prueba-vigilada", &vigilar);
    for programa in [programa(), &vigilado] {
        let (carpeta, base) = base_nueva();
        let respaldo = carpeta.path().join("copia.respaldo");
        let (respuestas, error) = correr_en(programa, "recorrido", &base, &[json!(respaldo)]);
        assert_eq!(error, "");
        for respuesta in &respuestas {
            assert!(respuesta["error"].is_null(), "{respuesta}");
        }
        let respuestas: Vec<_> = respuestas.iter().map(|r| &r["ok"]).collect();
        let [
            _,
            totales,
            _,
            empezado,
            empresa,
            empresa_editada,
            cliente,
            clientes,
            el_cliente,
            cliente_editado,
            calculado,
            borrador,
            borradores,
            el_borrador,
            borrador_editado,
            completo,
            respaldado,
        ] = respuestas[..]
        else {
            panic!("{respuestas:?}");
        };
        assert_eq!(totales["total"], "67807");
        assert_eq!(empresa, &empezado["empresa"]);
        assert_eq!(empresa_editada["nombre"], "Ñandú SpA");
        assert_eq!(
            clientes,
            &json!({"datos": [cliente], "pagina": 1, "hay_mas": false})
        );
        assert_eq!(el_cliente, cliente);
        assert_eq!(cliente_editado["nombre"], "Almacén Beto");
        assert_eq!(calculado, totales);
        assert_eq!(el_borrador, borrador);
        assert_eq!(borradores["datos"][0]["id"], borrador["id"]);
        assert_eq!(borradores["datos"][0]["total"], "67807");
        assert_eq!(borradores["datos"][0]["vendido"], "Harina 25 kg");
        assert_eq!(borradores["datos"][0]["items"], 2);
        assert_eq!(borradores["datos"].as_array().map(Vec::len), Some(1));
        assert_eq!(borrador_editado["notas"], "Listo");
        assert_eq!(borrador_editado["faltantes"], json!([]));
        assert_eq!(completo["estado"], "completo");
        assert_eq!(completo["version"], 3);
        assert_eq!(respaldado, &json!({}));

        // Lo respaldado se recupera en otro equipo, y está todo.
        let otro = tempfile::tempdir().expect("carpeta");
        let salida = orden(
            otro.path(),
            &["restaurar", respaldo.to_str().expect("ruta")],
        );
        assert!(salida.status.success(), "{salida:?}");
        let datos = json!({"empresa_id": empresa["id"], "borrador_id": borrador["id"]});
        let base = otro.path().join("getfactura.db");
        assert_eq!(bien(&base, "borrador", datos), *completo);
    }
}

/// Las acciones que hay en el puente, leídas de su código: una nueva no se queda sin probar.
fn acciones_del_puente() -> Vec<&'static str> {
    let codigo = include_str!("../../src/puente.rs").lines();
    codigo
        .filter_map(|linea| linea.trim().strip_prefix('"')?.split_once("\" =>"))
        .map(|(accion, _)| accion)
        .filter(|accion| *accion != "panico")
        .collect()
}

/// Los pedidos que muestran todo lo que ve la persona en esas empresas.
fn mirar_todo(empresas: &[&str]) -> Vec<Value> {
    let mut pedidos = vec![pedido("inicio", json!({}))];
    for e in empresas {
        let todos = json!({"empresa_id": e, "buscar": "", "pagina": 1});
        pedidos.push(pedido("clientes", todos.clone()));
        for estado in [Value::Null, json!("descartado")] {
            pedidos.push(pedido("borradores", con(todos.clone(), "estado", estado)));
        }
    }
    pedidos
}

/// Los ids de empresas, clientes y borradores que hay en esas respuestas.
fn ids(respuestas: &[Value]) -> BTreeSet<String> {
    let listas = respuestas.iter().flat_map(|respuesta| {
        assert!(respuesta["error"].is_null(), "{respuesta}");
        let ok = &respuesta["ok"];
        assert_ne!(ok["hay_mas"], true, "no se vio todo");
        let lista = ok["empresas"].as_array().or(ok["datos"].as_array());
        lista.expect("lista")
    });
    listas.map(id).collect()
}

/// Se corre cada acción, y se mira todo antes y después: puede haber más, nunca menos.
#[test]
fn ninguna_accion_hace_desaparecer_algo_guardado() {
    let escena = escena();
    let e = escena.empresa.as_str();
    let segunda = json!({"empresa": con(empresa(), "nombre", "Segunda"), "clave": "segunda"});
    let otra = id(&bien(&escena.base, "empezar", segunda)["empresa"]);
    let en_otra = json!({"empresa_id": otra, "clave": "x",
        "cliente": ficha("22222222-2", "De la segunda")});
    bien(&escena.base, "crear_cliente", en_otra);
    let en_otra = json!({"empresa_id": otra, "clave": "x", "borrador": borrador("de la segunda")});
    bien(&escena.base, "crear_borrador", en_otra);

    let casos = uno_de_cada(&escena, e);
    let mut acciones: Vec<(&str, Value)> = casos.iter().map(|c| (c.accion, c.pedido())).collect();
    let un_borrador = json!({"empresa_id": e, "borrador_id": escena.borrador});
    for (estado, version) in [("borrador", 3), ("descartado", 4)] {
        let cambio = json!({"estado": estado, "version": version});
        let datos = con(un_borrador.clone(), "cambio", cambio);
        acciones.push(("cambiar_estado", pedido("cambiar_estado", datos)));
    }
    let archivo = escena.carpeta.path().join("copia.respaldo");
    let calculo = json!({"items": items(), "descuento_global": null});
    let sueltas = [
        ("inicio", json!({})),
        ("calcular", json!({"pais": "CL", "borrador": calculo})),
        ("quitar_iva", json!({"pais": "CL", "con_iva": "1190"})),
        (
            "guardar",
            json!({"pais": "CL", "borrador": borrador("inicial"), "version": null}),
        ),
        ("empezar", json!({"empresa": empresa(), "clave": "tercera"})),
        ("respaldar", json!({"archivo": archivo})),
        ("resumen", json!({})),
    ];
    acciones.extend(sueltas.map(|(accion, datos)| (accion, pedido(accion, datos))));
    // Van primero: después cambia el cliente. Se descarta una ya cargada y se crea otra igual.
    let cargada = uno(&escena.base, &crear_con_su_huella(&escena, false).1);
    let planilla = cargada["planilla_id"].as_str().expect("planilla");
    let (vista, crear) = crear_con_su_huella(&escena, true);
    let [_, _, descartar] = de_planillas(e, "", planilla);
    let ejemplo = pedido("planilla_de_ejemplo", json!({"empresa_id": e}));
    let nuevas = [
        ("planilla_de_ejemplo", ejemplo),
        ("revisar_planilla", vista.pedido()),
        ("crear_de_planilla", crear.clave("q").pedido()),
        ("descartar_planilla", descartar.pedido()),
    ];
    acciones.splice(0..0, nuevas);

    let mut probadas: BTreeSet<_> = acciones.iter().map(|(accion, _)| *accion).collect();
    // Las que en esta base no existen se prueban igual en `documentos`.
    let de_prueba = documentos::una_de_cada(&Value::Null, &Value::Null);
    probadas.extend(de_prueba.map(|(accion, _)| accion));
    let hay: BTreeSet<_> = acciones_del_puente().into_iter().collect();
    assert_eq!(
        probadas, hay,
        "a esta prueba le falta una acción del puente"
    );

    let todo = mirar_todo(&[e, &otra]);
    let mut pedidos = todo.clone();
    for (_, accion) in &acciones {
        pedidos.push(accion.clone());
        pedidos.extend(todo.clone());
    }
    let (respuestas, error) = correr("pedidos", &escena.base, &pedidos);
    assert_eq!(error, "");
    let mut antes = ids(&respuestas[..todo.len()]);
    assert_eq!(antes.len(), 8, "2 empresas, 2 clientes y 4 borradores");
    let vueltas = respuestas[todo.len()..].chunks(todo.len() + 1);
    for ((accion, _), vuelta) in acciones.iter().zip(vueltas) {
        assert!(vuelta[0]["error"].is_null(), "{accion}: {}", vuelta[0]);
        let despues = ids(&vuelta[1..]);
        let perdidos: Vec<_> = antes.difference(&despues).collect();
        assert!(
            perdidos.is_empty(),
            "{accion} hizo desaparecer {perdidos:?}"
        );
        antes = despues;
        if *accion == "empezar" {
            // Lo que se había guardado sin empresa pasa a ser su primer borrador.
            assert_eq!(vuelta[0]["ok"]["borrador"]["notas"], "inicial");
        }
    }
    // Lo creado: un cliente, dos borradores y una empresa.
    assert_eq!(antes.len(), 12);
}

/// Las dos son de la misma persona, así que su permiso no las separa: tiene que hacerlo cada
/// consulta. Tienen un cliente con el mismo RUT y nombre, y borradores que dicen lo mismo.
#[test]
fn dos_empresas_de_la_misma_persona_no_se_mezclan() {
    let escena = escena();
    let base = &escena.base;
    let una = escena.empresa.as_str();
    let segunda = json!({"empresa": con(empresa(), "nombre", "Segunda"), "clave": "segunda"});
    let otra = &id(&bien(base, "empezar", segunda)["empresa"]);
    // Las mismas claves de repetición que en la primera: ahí ya crearon otra cosa.
    let cliente = json!({"empresa_id": otra, "clave": "c",
        "cliente": ficha("22222222-2", "Almacén Ñandú")});
    let cliente = &id(&bien(base, "crear_cliente", cliente));
    let nuevo = con(borrador("nota"), "cliente_id", cliente.as_str());
    let nuevo = json!({"empresa_id": otra, "clave": "b2", "borrador": nuevo});
    let suyo = &id(&bien(base, "crear_borrador", nuevo));
    // Y uno sin cliente: que el cliente sea ajeno no puede ser lo único que lo cuide.
    let nuevo = json!({"empresa_id": otra, "clave": "b1", "borrador": borrador("nota")});
    let sin_cliente = &id(&bien(base, "crear_borrador", nuevo));
    assert!(*cliente != escena.cliente && *suyo != escena.borrador);

    let ids_de = |accion: &str, e: &str, buscar: &str| {
        let mut datos = json!({"empresa_id": e, "buscar": buscar, "pagina": 1});
        if accion == "borradores" {
            datos["estado"] = Value::Null;
        }
        ids(&[json!({"ok": bien(base, accion, datos)})])
    };
    let solo = |id: &str| BTreeSet::from([id.to_string()]);
    for buscar in ["", "ñandu", "22.222.222-2"] {
        assert_eq!(ids_de("clientes", una, buscar), solo(&escena.cliente));
        assert_eq!(ids_de("clientes", otra, buscar), solo(cliente));
    }
    let los_de_otra = BTreeSet::from([suyo.clone(), sin_cliente.clone()]);
    for buscar in ["", "ñandu", "22.222.222-2", "harina"] {
        let de_otra = ids_de("borradores", otra, buscar);
        assert!(de_otra.contains(suyo) && de_otra.is_subset(&los_de_otra));
        let de_una = ids_de("borradores", una, buscar);
        assert!(de_una.contains(&escena.borrador) && de_una.is_disjoint(&los_de_otra));
    }

    // Desde una, lo de la otra no existe: ni se ve, ni se cambia, ni se usa.
    let mirar = || {
        let todo = mirar_todo(&[una, otra]);
        correr("pedidos", base, &todo).0
    };
    let antes = mirar();
    let cambio = json!({"estado": "descartado", "version": 1});
    let edicion = con(borrador("ajena"), "version", 1);
    let su_cliente = json!({"empresa_id": una, "cliente_id": cliente});
    let otra_ficha = con(ficha("33333333-3", "Ajeno"), "version", 1);
    let usa_ajeno = con(borrador("x"), "cliente_id", cliente.as_str());
    let usa_ajeno = json!({"empresa_id": una, "clave": "nueva", "borrador": usa_ajeno});
    let mut casos = vec![
        ("crear_borrador", usa_ajeno, "cliente_invalido"),
        ("cliente", su_cliente.clone(), "no_encontrado"),
        (
            "editar_cliente",
            con(su_cliente, "cliente", otra_ficha),
            "no_encontrado",
        ),
    ];
    for ajeno in [suyo, sin_cliente] {
        let ajeno = json!({"empresa_id": una, "borrador_id": ajeno});
        let editar = con(ajeno.clone(), "borrador", edicion.clone());
        let cambiar = con(ajeno.clone(), "cambio", cambio.clone());
        casos.push(("borrador", ajeno, "no_encontrado"));
        casos.push(("editar_borrador", editar, "no_encontrado"));
        casos.push(("cambiar_estado", cambiar, "no_encontrado"));
    }
    let pedidos: Vec<_> = casos.iter().map(|(a, d, _)| pedido(a, d.clone())).collect();
    let (respuestas, _) = correr("pedidos", base, &pedidos);
    for ((accion, _, codigo), respuesta) in casos.iter().zip(&respuestas) {
        assert_eq!(respuesta["error"]["code"], *codigo, "{accion}: {respuesta}");
    }
    assert_eq!(mirar(), antes);
}

#[test]
fn un_descartado_no_se_edita() {
    let escena = escena();
    let suyo = json!({"empresa_id": escena.empresa, "borrador_id": escena.borrador});
    let cambio = json!({"estado": "descartado", "version": 1});
    let descartar = con(suyo.clone(), "cambio", cambio);
    let descartado = bien(&escena.base, "cambiar_estado", descartar);
    assert_eq!(descartado["estado"], "descartado");
    let edicion = con(
        borrador("cambiada"),
        "version",
        descartado["version"].clone(),
    );
    let editar = pedido("editar_borrador", con(suyo.clone(), "borrador", edicion));
    let (respuestas, _) = correr("pedidos", &escena.base, &[editar, pedido("borrador", suyo)]);
    es_error(&respuestas[0], "borrador_no_editable");
    assert_eq!(respuestas[1]["ok"], descartado);
}
