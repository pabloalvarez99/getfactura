//! Los documentos de prueba por la API. Contrato fiscal, secciones 3, 4, 6 y 9.
use getfactura_motor::Tipo;
use serde_json::json;

use super::*;

/// El contrato fiscal junta varias rutas en una línea, con «·».
#[test]
fn la_tabla_de_prueba_es_la_del_contrato() {
    let contrato = include_str!("../../../../../docs/contrato-fiscal.md");
    let (_, seccion) = contrato.split_once("## 9. Rutas").expect("sección 9");
    let (seccion, _) = seccion.split_once("\n## ").expect("sección 10");
    let mut esperadas = Vec::new();
    for linea in seccion.lines().filter(|linea| linea.starts_with("| `")) {
        let linea = linea.replace("\\|", "/");
        let partes: Vec<_> = linea.split('|').map(str::trim).collect();
        let rutas: Vec<_> = partes[1].split(" · ").collect();
        let quienes: Vec<_> = partes[2].split(" · ").collect();
        for (n, ruta) in rutas.iter().enumerate() {
            let ruta = ruta.split('`').nth(1).expect("ruta");
            let ruta = ruta.split('?').next().expect("ruta").replace("{d}", "{id}");
            let (metodo, camino) = ruta.split_once(' ').expect("método");
            let quien = quienes.get(n).unwrap_or(&quienes[0]);
            esperadas.push((
                metodo.to_string(),
                format!("/empresas/{{e}}{camino}"),
                quien.to_string(),
            ));
        }
    }
    let mut reales = como_en_el_contrato(tabla_de_prueba());
    esperadas.sort();
    reales.sort();
    assert_eq!(reales, esperadas);
}

/// Las dos bases abiertas en el mismo navegador: el puerto no separa las cookies, el nombre sí.
#[tokio::test]
async fn entrar_a_una_base_no_cierra_la_otra() {
    let (normal, prueba) = (&escena().api, &escena_de_prueba().api);
    let mut galletas = Vec::new();
    for (api, nombre) in [
        (normal, "getfactura_sesion="),
        (prueba, "getfactura_prueba_sesion="),
    ] {
        let hash = crate::claves::calcular(b"una clave larga").expect("clave");
        api.base.cambiar_clave("ana", &hash).expect("cambiar");
        let cuenta = json!({"usuario": "ana", "clave": "una clave larga", "tipo": "pantalla"});
        let entrada = enviar(api, Method::POST, "/sesion", &[ORIGEN], Some(cuenta)).await;
        let galleta = entrada.galleta.expect("galleta");
        assert!(galleta.starts_with(nombre), "{nombre}");
        let valor = galleta.split(';').next().expect("valor");
        galletas.push(valor.to_string());
    }
    let ambas = galletas.join("; ");
    for (api, de_la_otra) in [(normal, &galletas[1]), (prueba, &galletas[0])] {
        let ver = async |galleta: &str| {
            enviar(api, Method::GET, "/sesion", &[("cookie", galleta)], None).await
        };
        assert_eq!(ver(&ambas).await.estado, 200);
        ver(de_la_otra).await.es_error(401, "sesion_requerida");
    }
    // Salir de una borra solo la suya.
    let salir = [ORIGEN, ("cookie", ambas.as_str())];
    let salida = enviar(prueba, Method::DELETE, "/sesion", &salir, None).await;
    let borrada = salida.galleta.expect("galleta");
    assert!(borrada.starts_with("getfactura_prueba_sesion=; "));
}

#[tokio::test]
async fn sin_prueba_las_rutas_no_existen() {
    let Escena { api, empresa, .. } = &escena();
    assert!(!tabla_de_prueba().is_empty());
    for ruta in tabla_de_prueba() {
        let camino = ruta.camino.replace("{e}", empresa).replace("{id}", NADIE);
        let respuesta = pedir(api, "dora", ruta.metodo.as_str(), &camino, None).await;
        respuesta.es_error(404, "ruta_no_existe");
    }
}

/// Con la clave «k».
async fn pedir(
    api: &Api,
    quien: &str,
    metodo: &str,
    camino: &str,
    cuerpo: Option<Value>,
) -> Respuesta {
    con_clave(api, quien, metodo, camino, "k", cuerpo).await
}

async fn con_clave(
    api: &Api,
    quien: &str,
    metodo: &str,
    camino: &str,
    clave: &str,
    cuerpo: Option<Value>,
) -> Respuesta {
    let bearer = format!("Bearer {quien}");
    let encabezados = [
        ("authorization", bearer.as_str()),
        ("idempotency-key", clave),
    ];
    let metodo = metodo.parse().expect("método");
    enviar(api, metodo, camino, &encabezados, cuerpo).await
}

#[tokio::test]
async fn los_codigos_de_actividad() {
    let Escena { api, empresa, .. } = &escena_de_prueba();
    let camino = &format!("/empresas/{empresa}/actividades");
    let vacio = json!({"actividades": []});
    let vistos = async || pedir(api, "lara", "GET", camino, None).await.cuerpo;
    assert_eq!(vistos().await, vacio);
    // El cero de adelante cuenta: son 6 cifras.
    let dos = json!({"actividades": ["475201", "011101"]});
    let puestos = pedir(api, "dora", "PUT", camino, Some(dos.clone())).await;
    assert_eq!((puestos.estado.as_u16(), &puestos.cuerpo), (200, &dos));
    for malos in [
        json!([]),
        json!(["475201", "475202", "475203", "475204", "475205"]),
        json!(["47520"]),
        json!(["4752011"]),
        json!(["+75201"]),
        json!(["000000"]),
        json!(["47520a"]),
        json!([""]),
        json!(["٤٧٥٢٠١"]),
    ] {
        let cuerpo = Some(json!({"actividades": malos}));
        let respuesta = pedir(api, "dora", "PUT", camino, cuerpo).await;
        respuesta.es_error(422, "empresa.actividades");
    }
    for malos in [
        json!({"actividades": [475201]}),
        json!({}),
        json!(["475201"]),
    ] {
        let respuesta = pedir(api, "dora", "PUT", camino, Some(malos)).await;
        respuesta.es_error(422, "datos_invalidos");
    }
    assert_eq!(vistos().await, dos);
}

/// La empresa de Ana con todo para hacer documentos, y un cliente.
async fn lista() -> (Escena, String) {
    let escena = escena_de_prueba();
    let (api, empresa) = (&escena.api, &escena.empresa);
    api.base
        .guardar_actividades(empresa, &[475_201])
        .expect("actividades");
    let ahora = OffsetDateTime::now_utc();
    for tipo in Tipo::TODOS {
        api.base
            .pedir_folios(empresa, tipo, 20, ahora - time::Duration::DAY)
            .expect("folios");
    }
    let cliente = json!({"identificador": "77654321-7", "nombre": "Señales Inventadas",
        "actividad": "Letreros", "direccion": "Pasaje Falso 45", "localidad": "Maipú",
        "correo": "", "telefono": ""});
    let camino = format!("/empresas/{empresa}/clientes");
    let creado = pedir(api, "edu", "POST", &camino, Some(cliente)).await;
    let cliente = creado.cuerpo["id"].as_str().expect("cliente").to_string();
    (escena, cliente)
}

/// Ayer: vale con cualquier huso, porque los folios son de ayer.
fn ayer() -> String {
    let ayer = OffsetDateTime::now_utc() - time::Duration::DAY;
    ayer.date().to_string()
}

fn documento(tipo: u32, cliente: Option<&str>) -> Value {
    let exento = [34, 41].contains(&tipo);
    let pago = [33, 34].contains(&tipo).then_some("contado");
    json!({"tipo": tipo, "fecha": ayer(), "cliente_id": cliente, "forma_de_pago": pago,
        "descuento_global": null, "borrador_id": null, "corrige": null,
        "items": [{"descripcion": "Pan", "cantidad": "1", "precio_unitario": "1190",
            "descuento": null, "impuesto": if exento { "exento" } else { "iva" }}]})
}

fn nota(tipo: u32, cliente: Option<&str>, corregido: &Value) -> Value {
    let mut nota = documento(tipo, cliente);
    nota["corrige"] = json!({"documento_id": corregido, "correccion": "anula", "razon": "Error"});
    nota
}

fn con(mut cuerpo: Value, campo: &str, valor: Value) -> Value {
    cuerpo[campo] = valor;
    cuerpo
}

#[tokio::test]
async fn hacer_los_seis_tipos() {
    let (Escena { api, empresa, .. }, cliente) = &lista().await;
    let camino = &format!("/empresas/{empresa}/documentos");
    let hacer = async |clave: &str, cuerpo: Value| {
        let hecho = con_clave(api, "edu", "POST", camino, clave, Some(cuerpo)).await;
        assert_eq!(hecho.estado, 201, "{}", hecho.cuerpo);
        hecho.cuerpo
    };
    let cliente = Some(cliente.as_str());
    let factura = hacer("33", documento(33, cliente)).await;
    let mut esperado = json!({"id": factura["id"], "tipo": 33, "nombre": "factura", "folio": 1,
        "estado": "firmado",
        "aviso": "Documento de prueba, firmado en este equipo. Sin enviar.",
        "fecha": ayer(), "borrador_id": null,
        "cliente": {"identificador": "77654321-7", "nombre": "Señales Inventadas"},
        "moneda": "CLP", "neto": "1190", "exento": "0", "iva": "226", "total": "1416",
        "anulado_por": null, "creado_en": factura["creado_en"]});
    assert_eq!(factura, esperado);

    hacer("34", documento(34, cliente)).await;
    let boleta = hacer("39", documento(39, None)).await;
    let montos = |d: &Value| [d["neto"].clone(), d["iva"].clone(), d["total"].clone()];
    assert_eq!(montos(&boleta), ["1000", "190", "1190"]);
    assert_eq!(boleta["cliente"], Value::Null);
    hacer("41", documento(41, None)).await;
    let credito = hacer("61", nota(61, cliente, &factura["id"])).await;
    let debito = hacer("56", nota(56, cliente, &credito["id"])).await;
    assert_eq!(montos(&debito), montos(&factura));

    esperado["anulado_por"] = json!({"tipo": 61, "nombre": "nota de crédito", "folio": 1,
        "anulada": true, "rebajada": false});
    let id = factura["id"].as_str().expect("id");
    let vista = pedir(api, "lara", "GET", &format!("{camino}/{id}"), None).await;
    assert_eq!((vista.estado.as_u16(), vista.cuerpo), (200, esperado));
}

#[tokio::test]
async fn lo_que_no_va_no_gasta_un_folio() {
    let (Escena { api, empresa, .. }, cliente) = &lista().await;
    let camino = &format!("/empresas/{empresa}/documentos");
    let buena = documento(33, Some(cliente));
    let item = |campo: &str, valor: Value| json!([con(buena["items"][0].clone(), campo, valor)]);
    let manana = OffsetDateTime::now_utc() + time::Duration::days(3);
    let vieja = OffsetDateTime::now_utc() - time::Duration::days(3);
    let casos = [
        ("tipo", json!(52), "tipo"),
        ("tipo", json!(34), "tipo"),
        ("tipo", json!("33"), "datos_invalidos"),
        ("tipo", json!(-1), "datos_invalidos"),
        ("tipo", json!(61), "referencia"),
        ("fecha", json!("2026-02-30"), "fecha_invalida"),
        ("fecha", Value::Null, "datos_invalidos"),
        ("fecha", json!(manana.date().to_string()), "fecha"),
        ("fecha", json!(vieja.date().to_string()), "fecha"),
        ("cliente_id", Value::Null, "cliente"),
        ("cliente_id", json!(NADIE), "cliente_invalido"),
        ("cliente_id", json!("x"), "cliente_invalido"),
        ("forma_de_pago", Value::Null, "forma_de_pago"),
        ("forma_de_pago", json!("fiado"), "forma_de_pago"),
        ("items", json!([]), "items"),
        ("items", item("cantidad", json!("x")), "cantidad_invalida"),
        ("items", item("cantidad", json!("0")), "cantidad_invalida"),
        ("items", item("descripcion", json!("Pan €")), "items"),
        ("descuento_global", json!("x"), "descuento_global_invalido"),
        ("borrador_id", json!(NADIE), "borrador"),
        ("borrador_id", json!("' OR 1=1 --"), "borrador"),
        (
            "corrige",
            json!({"documento_id": NADIE, "correccion": "anula", "razon": ""}),
            "referencia",
        ),
        (
            "corrige",
            json!({"documento_id": NADIE, "correccion": "borra", "razon": ""}),
            "referencia",
        ),
        // Nada de afuera, ni un estado.
        ("caf", json!("<AUTORIZACION/>"), "datos_invalidos"),
        ("certificado", json!("x"), "datos_invalidos"),
        ("xml", json!("<DTE/>"), "datos_invalidos"),
        ("folio", json!(9), "datos_invalidos"),
        ("estado", json!("firmado"), "datos_invalidos"),
    ];
    let mut fallas = Vec::new();
    for (campo, valor, codigo) in casos {
        let cuerpo = Some(con(buena.clone(), campo, valor.clone()));
        let dio = pedir(api, "edu", "POST", camino, cuerpo).await;
        if dio.estado != 422 || dio.cuerpo["error"]["code"] != codigo {
            fallas.push(format!("{campo} = {valor}: {} {}", dio.estado, dio.cuerpo));
        }
    }
    assert!(fallas.is_empty(), "{fallas:#?}");
    let bearer = [("authorization", "Bearer edu")];
    enviar(api, Method::POST, camino, &bearer, Some(buena.clone()))
        .await
        .es_error(400, "falta_clave_repeticion");
    let hecho = pedir(api, "edu", "POST", camino, Some(buena)).await;
    assert_eq!(hecho.cuerpo["folio"], 1, "{}", hecho.cuerpo);
}

#[tokio::test(flavor = "multi_thread")]
async fn la_misma_clave_da_siempre_el_mismo_documento() {
    let (escena, cliente) = lista().await;
    let camino = format!("/empresas/{}/documentos", escena.empresa);
    let factura = documento(33, Some(&cliente));
    // A la vez, y de dos personas.
    let hilos: Vec<_> = (0..8)
        .map(|n| {
            let (api, camino, cuerpo) = (escena.api.clone(), camino.clone(), factura.clone());
            let quien = ["edu", "dora"][n % 2];
            tokio::spawn(async move { pedir(&api, quien, "POST", &camino, Some(cuerpo)).await })
        })
        .collect();
    let mut hechos = Vec::new();
    for hilo in hilos {
        hechos.push(hilo.await.expect("hilo"));
    }
    let repetido = |r: &Respuesta| r.encabezados.contains_key("idempotency-replayed");
    assert_eq!(hechos.iter().filter(|r| !repetido(r)).count(), 1);
    for hecho in &hechos {
        assert_eq!(hecho.estado, 201, "{}", hecho.cuerpo);
        assert_eq!(hecho.cuerpo, hechos[0].cuerpo);
    }
    // Y después de cerrar y abrir.
    let Escena { _carpeta, api, .. } = escena;
    drop(api);
    let api = &api_de_prueba_en(_carpeta.path());
    let otra_vez = pedir(api, "edu", "POST", &camino, Some(factura)).await;
    assert!(repetido(&otra_vez));
    assert_eq!(otra_vez.cuerpo, hechos[0].cuerpo);
    pedir(api, "edu", "POST", &camino, Some(documento(39, None)))
        .await
        .es_error(409, "clave_repetida");
    let lista = pedir(api, "edu", "GET", &camino, None).await.cuerpo;
    assert_eq!(lista["datos"].as_array().map(Vec::len), Some(1));
}

fn detalle(respuesta: &Respuesta) -> String {
    respuesta.cuerpo["error"]["message"].to_string()
}

/// Cada uno con su código, y sin una ruta del equipo ni una llave.
#[tokio::test]
async fn los_errores_propios() {
    let (escena, cliente) = lista().await;
    let Escena { api, empresa, .. } = &escena;
    let camino = &format!("/empresas/{empresa}/documentos");
    let hacer = async |clave: &str, cuerpo| {
        con_clave(api, "edu", "POST", camino, clave, Some(cuerpo)).await
    };
    let factura = hacer("33", documento(33, Some(&cliente))).await.cuerpo;

    let mut nota = nota(61, Some(&cliente), &factura["id"]);
    nota["corrige"]["correccion"] = json!("montos");
    nota["items"][0]["cantidad"] = json!("9");
    hacer("61", nota).await.es_error(422, "monto_no_calza");

    let ruta = &format!("/empresas/{empresa}");
    let mut otra = pedir(api, "dora", "GET", ruta, None).await.cuerpo;
    let vista = otra.as_object_mut().expect("empresa");
    let campos = [
        "identificador",
        "nombre",
        "actividad",
        "direccion",
        "localidad",
        "correo",
        "telefono",
        "version",
    ];
    vista.retain(|campo, _| campos.contains(&campo.as_str()));
    otra["identificador"] = json!("77654321-7");
    pedir(api, "dora", "PUT", ruta, Some(otra))
        .await
        .es_error(409, "identificador_con_folios");

    for n in 0..20 {
        hacer(&format!("b{n}"), documento(39, None)).await;
    }
    let sin = hacer("b20", documento(39, None)).await;
    sin.es_error(409, "sin_folios");
    assert!(detalle(&sin).contains("boleta"), "{}", sin.cuerpo);

    let llave = escena._carpeta.path().join("getfactura-prueba.db.llave");
    std::fs::write(llave, "dañada").expect("dañar");
    let mala = hacer("41", documento(41, None)).await;
    mala.es_error(409, "llave_no_sirve");
    let carpeta = escena._carpeta.path().display().to_string();
    assert!(!detalle(&mala).contains(&carpeta), "{}", mala.cuerpo);
}

/// En su empresa, lo de otra responde igual que lo que no existe.
#[tokio::test]
async fn nadie_usa_lo_de_otra_empresa() {
    let (Escena { api, empresa, .. }, cliente) = &lista().await;
    let camino = format!("/empresas/{empresa}/documentos");
    let hecho = pedir(api, "edu", "POST", &camino, Some(documento(39, None))).await;
    let ajeno = &hecho.cuerpo["id"];
    let suyas = pedir(api, "ajeno", "GET", "/empresas", None).await.cuerpo;
    let suya = suyas["datos"][0]["id"].as_str().expect("empresa");
    let camino = &format!("/empresas/{suya}/documentos");
    for final_ in ["", "/xml", "/pdf"] {
        let ver = async |id: &str| {
            let ruta = format!("{camino}/{id}{final_}");
            pedir(api, "ajeno", "GET", &ruta, None).await
        };
        let respuesta = ver(ajeno.as_str().expect("id")).await;
        respuesta.es_error(404, "no_encontrado");
        assert_eq!(respuesta.cuerpo, ver(NADIE).await.cuerpo);
    }
    let vacia = pedir(api, "ajeno", "GET", camino, None).await.cuerpo;
    assert_eq!(vacia, json!({"datos": [], "pagina": 1, "hay_mas": false}));

    let hacer = async |cuerpo| pedir(api, "ajeno", "POST", camino, Some(cuerpo)).await;
    let nota_a = async |id: &Value| hacer(nota(61, None, id)).await;
    let respuesta = nota_a(ajeno).await;
    respuesta.es_error(422, "referencia");
    assert_eq!(respuesta.cuerpo, nota_a(&json!(NADIE)).await.cuerpo);
    let respuesta = hacer(documento(39, Some(cliente))).await;
    respuesta.es_error(422, "cliente_invalido");
    let inventado = hacer(documento(39, Some(NADIE))).await;
    assert_eq!(respuesta.cuerpo, inventado.cuerpo);
}

#[tokio::test]
async fn la_lista_y_sus_filtros() {
    let (Escena { api, empresa, .. }, cliente) = &lista().await;
    let camino = &format!("/empresas/{empresa}/documentos");
    for (clave, cuerpo) in [
        ("a", documento(33, Some(cliente))),
        ("b", documento(39, None)),
        ("c", documento(39, None)),
    ] {
        let hecho = con_clave(api, "edu", "POST", camino, clave, Some(cuerpo)).await;
        assert_eq!(hecho.estado, 201, "{}", hecho.cuerpo);
    }
    for (consulta, esperados) in [
        ("", &[(39, 2), (39, 1), (33, 1)][..]),
        ("?tipo=33", &[(33, 1)]),
        ("?tipo=61", &[]),
        ("?buscar=senales", &[(33, 1)]),
        ("?buscar=77.654.321", &[(33, 1)]),
        ("?buscar=2", &[(39, 2), (33, 1)]),
        ("?pagina=2", &[]),
    ] {
        let respuesta = pedir(api, "lara", "GET", &format!("{camino}{consulta}"), None).await;
        let vistos: Vec<_> = respuesta.cuerpo["datos"]
            .as_array()
            .expect("datos")
            .iter()
            .map(|d| (d["tipo"].as_u64(), d["folio"].as_u64()))
            .collect();
        let esperados: Vec<_> = esperados
            .iter()
            .map(|(t, f)| (Some(*t), Some(*f)))
            .collect();
        assert_eq!(vistos, esperados, "{consulta}");
    }
    for mala in ["?tipo=52", "?tipo=x", "?pagina=0", "?estado=firmado"] {
        pedir(api, "lara", "GET", &format!("{camino}{mala}"), None)
            .await
            .es_error(400, "consulta_invalida");
    }
}

#[tokio::test]
async fn bajar_el_xml_y_el_pdf() {
    let (Escena { api, empresa, .. }, cliente) = &lista().await;
    let camino = &format!("/empresas/{empresa}/documentos");
    let mut ids = Vec::new();
    for (clave, cuerpo) in [
        ("a", documento(33, Some(cliente))),
        ("b", documento(39, None)),
    ] {
        let hecho = con_clave(api, "edu", "POST", camino, clave, Some(cuerpo)).await;
        ids.push(hecho.cuerpo["id"].as_str().expect("id").to_string());
    }
    let (factura, boleta) = (&ids[0], &ids[1]);
    let bajar = async |ruta: String| {
        let respuesta = pedir(api, "lara", "GET", &format!("{camino}/{ruta}"), None).await;
        let ver = |nombre| {
            let valor = respuesta.encabezados.get(nombre).expect("encabezado");
            valor.to_str().expect("texto").to_string()
        };
        let (tipo, nombre) = (ver("content-type"), ver("content-disposition"));
        (tipo, nombre, respuesta.bytes)
    };
    let (tipo, nombre, xml) = bajar(format!("{factura}/xml")).await;
    assert_eq!(tipo, "application/xml; charset=ISO-8859-1");
    let archivo = "attachment; filename=\"documento-de-prueba-33-1";
    assert_eq!(nombre, format!("{archivo}.xml\""));
    let guardado = api.base.documento_xml(empresa, factura).expect("xml");
    assert!(xml == guardado, "no son los bytes firmados");

    let mut hojas = Vec::new();
    for (consulta, final_) in [
        ("", ""),
        ("?hoja=carta", ""),
        ("?hoja=80mm", "-80mm"),
        ("?copia=cedible", "-cedible"),
        ("?hoja=80mm&copia=cedible", "-cedible-80mm"),
    ] {
        let (tipo, nombre, pdf) = bajar(format!("{factura}/pdf{consulta}")).await;
        assert_eq!(tipo, "application/pdf");
        assert_eq!(nombre, format!("{archivo}{final_}.pdf\""));
        assert!(pdf.starts_with(b"%PDF-"));
        hojas.push(pdf);
    }
    assert!(hojas[0] == hojas[1]);
    hojas.sort();
    hojas.dedup();
    assert_eq!(hojas.len(), 4);
    for mala in ["?hoja=oficio", "?copia=normal", "?hoja=", "?otra=1"] {
        pedir(
            api,
            "lara",
            "GET",
            &format!("{camino}/{factura}/pdf{mala}"),
            None,
        )
        .await
        .es_error(400, "consulta_invalida");
    }
    let ruta = format!("{camino}/{boleta}/pdf?copia=cedible");
    let error = pedir(api, "lara", "GET", &ruta, None).await;
    error.es_error(400, "consulta_invalida");
    assert_eq!(
        error.cuerpo["error"]["message"],
        "Solo las facturas llevan copia cedible."
    );
}

#[tokio::test]
async fn el_certificado_y_los_folios() {
    let Escena { api, empresa, .. } = &escena_de_prueba();
    let en = format!("/empresas/{empresa}");
    let (certificado, folios) = (&format!("{en}/certificado/prueba"), &format!("{en}/folios"));
    let pedidos = &format!("{folios}/prueba");
    let vacio = json!({"rangos": [], "pausa": null});
    assert_eq!(pedir(api, "lara", "GET", folios, None).await.cuerpo, vacio);
    // Repetirlo no crea otro.
    for _ in 0..2 {
        let hecho = pedir(api, "dora", "POST", certificado, None).await;
        assert_eq!((hecho.estado.as_u16(), hecho.bytes.len()), (204, 0));
    }
    assert_eq!(pedir(api, "lara", "GET", folios, None).await.cuerpo, vacio);

    let rango = json!({"tipo": 33, "nombre": "factura", "desde": 1, "hasta": 50,
        "siguiente": 1, "quedan": 50});
    let pedido = json!({"tipo": 33, "cuantos": 50});
    let hecho = pedir(api, "dora", "POST", pedidos, Some(pedido.clone())).await;
    assert_eq!((hecho.estado.as_u16(), &hecho.cuerpo), (201, &rango));
    let vistos = pedir(api, "lara", "GET", folios, None).await.cuerpo;
    assert_eq!(vistos["rangos"], json!([rango]));

    for (campo, valor, codigo) in [
        ("cuantos", json!(0), "folios"),
        ("cuantos", json!(1001), "folios"),
        ("cuantos", json!(-1), "datos_invalidos"),
        ("cuantos", json!("5"), "datos_invalidos"),
        ("tipo", json!(52), "tipo"),
        ("caf", json!("<AUTORIZACION/>"), "datos_invalidos"),
        ("llave", json!("x"), "datos_invalidos"),
    ] {
        let malo = con(pedido.clone(), campo, valor);
        pedir(api, "dora", "POST", pedidos, Some(malo))
            .await
            .es_error(422, codigo);
    }
    // Ajeno tiene una empresa con el mismo RUT: no ve estos folios ni puede pedir.
    let suya = de_ajeno(api).await;
    let ajeno = &format!("/empresas/{suya}/folios");
    assert_eq!(pedir(api, "ajeno", "GET", ajeno, None).await.cuerpo, vacio);
    let negado = pedir(
        api,
        "ajeno",
        "POST",
        &format!("{ajeno}/prueba"),
        Some(pedido),
    )
    .await;
    negado.es_error(409, "folios_de_otra_empresa");
    assert!(!detalle(&negado).contains("Ejemplo"), "{}", negado.cuerpo);
}

async fn de_ajeno(api: &Api) -> String {
    let suyas = pedir(api, "ajeno", "GET", "/empresas", None).await.cuerpo;
    let suya = suyas["datos"][0]["id"].as_str().expect("empresa");
    suya.to_string()
}

/// La cierra, le quita el testigo y la abre: queda en pausa.
fn pausar(api: Api, carpeta: &Path) -> Api {
    drop(api);
    std::fs::remove_dir_all(carpeta.join("getfactura-prueba.db.testigo")).expect("testigo");
    api_de_prueba_en(carpeta)
}

fn usado(tipo: u32, folio: u32) -> Value {
    json!({"rut": "11111111-1", "tipo": tipo, "folio": folio})
}

#[tokio::test]
async fn la_pausa_y_como_se_levanta() {
    let Escena {
        _carpeta,
        api,
        empresa,
        ..
    } = escena_de_prueba();
    let en = &format!("/empresas/{empresa}");
    let (folios, documentos) = (&format!("{en}/folios"), &format!("{en}/documentos"));
    let reanudar = &format!("{en}/emision/reanudar");
    let base = &api.base;
    base.guardar_actividades(&empresa, &[475_201])
        .expect("actividades");
    for tipo in [Tipo::Boleta, Tipo::Factura] {
        let ayer = OffsetDateTime::now_utc() - time::Duration::DAY;
        base.pedir_folios(&empresa, tipo, 20, ayer).expect("folios");
    }
    let cuerpo =
        |usados: Value, confirmar: bool| Some(json!({"folios": usados, "confirmar": confirmar}));
    let todos = json!([usado(33, 0), usado(39, 5)]);
    // Sin pausa no hay nada que levantar.
    pedir(&api, "dora", "POST", reanudar, cuerpo(todos.clone(), true))
        .await
        .es_error(422, "folios");
    for clave in ["1", "2"] {
        let hecho = con_clave(
            &api,
            "edu",
            "POST",
            documentos,
            clave,
            Some(documento(39, None)),
        );
        assert_eq!(hecho.await.estado, 201);
    }

    let api = &pausar(api, _carpeta.path());
    let pausa = pedir(api, "lara", "GET", folios, None).await.cuerpo["pausa"].clone();
    let conocidos = json!([
        {"rut": "11111111-1", "tipo": 33, "nombre": "factura", "folio": 0},
        {"rut": "11111111-1", "tipo": 39, "nombre": "boleta", "folio": 2},
    ]);
    assert_eq!(pausa["conocidos"], conocidos);
    let mensaje = pausa["mensaje"].as_str().expect("mensaje");
    assert!(mensaje.contains("último folio"), "{mensaje}");
    // Otra empresa con el mismo RUT sabe de la pausa, y no de los folios.
    let suya = de_ajeno(api).await;
    let ajena = pedir(
        api,
        "ajeno",
        "GET",
        &format!("/empresas/{suya}/folios"),
        None,
    )
    .await;
    assert_eq!(ajena.cuerpo["pausa"]["conocidos"], json!([]));
    let por_otra = format!("/empresas/{suya}/emision/reanudar");
    let negado = pedir(api, "ajeno", "POST", &por_otra, cuerpo(todos.clone(), true)).await;
    negado.es_error(403, "reanudar_en_el_equipo");
    for dato in ["Ejemplo", "11111111", "boleta"] {
        assert!(!detalle(&negado).contains(dato), "{}", negado.cuerpo);
    }

    // Se ve todo, y no se hace nada nuevo.
    let vistos = pedir(api, "lara", "GET", documentos, None).await.cuerpo;
    assert_eq!(vistos["datos"].as_array().map(Vec::len), Some(2));
    let nuevo = || Some(documento(39, None));
    con_clave(api, "edu", "POST", documentos, "3", nuevo())
        .await
        .es_error(409, "en_pausa");
    let pedido = Some(json!({"tipo": 33, "cuantos": 5}));
    pedir(api, "dora", "POST", &format!("{folios}/prueba"), pedido)
        .await
        .es_error(409, "en_pausa");
    pedir(
        api,
        "dora",
        "POST",
        &format!("{en}/certificado/prueba"),
        None,
    )
    .await
    .es_error(409, "en_pausa");

    for (usados, codigo, dice) in [
        (json!([]), "folios_sin_responder", "factura"),
        (json!([usado(39, 5)]), "folios_sin_responder", "factura"),
        (json!([usado(33, 0), usado(39, 1)]), "folios", "2"),
        (
            json!([usado(33, 0), usado(39, 5), usado(39, 9)]),
            "folios",
            "dos veces",
        ),
        (
            json!([usado(33, 0), usado(39, 1_000_000_000)]),
            "folios",
            "grande",
        ),
        (
            json!([usado(33, 0), usado(39, 5), usado(52, 1)]),
            "tipo",
            "",
        ),
        (
            json!([usado(33, 0), usado(39, 5), {"rut": "77654321-7", "tipo": 33, "folio": 9}]),
            "folios",
            "77654321-7",
        ),
        (
            json!([usado(33, 0), usado(39, 5), {"rut": "11111111-2", "tipo": 33, "folio": 9}]),
            "identificador_invalido",
            "",
        ),
        (
            json!([{"rut": "11111111-1", "tipo": 33, "folio": -1}]),
            "datos_invalidos",
            "",
        ),
    ] {
        for confirmar in [false, true] {
            let dio = pedir(
                api,
                "dora",
                "POST",
                reanudar,
                cuerpo(usados.clone(), confirmar),
            )
            .await;
            dio.es_error(422, codigo);
            assert!(detalle(&dio).contains(dice), "{usados}: {}", dio.cuerpo);
        }
    }

    // Primero dice qué se salta, sin cambiar nada. La nota de crédito no salía: también se puede.
    let mas = json!([usado(33, 0), usado(39, 5), usado(61, 7)]);
    let se_saltan = json!([
        {"rut": "11111111-1", "tipo": 39, "nombre": "boleta", "desde": 3, "hasta": 5},
        {"rut": "11111111-1", "tipo": 61, "nombre": "nota de crédito", "desde": 1, "hasta": 7},
    ]);
    let antes = pedir(api, "dora", "POST", reanudar, cuerpo(mas.clone(), false)).await;
    assert_eq!(antes.estado, 200, "{}", antes.cuerpo);
    assert_eq!(
        antes.cuerpo,
        json!({"reanudado": false, "se_saltan": se_saltan})
    );
    con_clave(api, "edu", "POST", documentos, "3", nuevo())
        .await
        .es_error(409, "en_pausa");
    let hecho = pedir(api, "dora", "POST", reanudar, cuerpo(mas, true)).await;
    assert_eq!(
        hecho.cuerpo,
        json!({"reanudado": true, "se_saltan": se_saltan})
    );
    let sigue = con_clave(api, "edu", "POST", documentos, "3", nuevo()).await;
    assert_eq!(sigue.cuerpo["folio"], 6, "{}", sigue.cuerpo);
    let pedido = Some(json!({"tipo": 61, "cuantos": 5}));
    let notas = pedir(api, "dora", "POST", &format!("{folios}/prueba"), pedido).await;
    assert_eq!(notas.cuerpo["desde"], 8);
}

/// El testigo está y no se puede leer: no se levanta nada hasta que vuelva.
#[tokio::test]
async fn sin_leer_el_testigo_no_se_reanuda() {
    use std::os::unix::fs::PermissionsExt;
    let Escena {
        _carpeta,
        api,
        empresa,
        ..
    } = escena_de_prueba();
    let ahora = OffsetDateTime::now_utc();
    let folios = api.base.pedir_folios(&empresa, Tipo::Boleta, 5, ahora);
    folios.expect("folios");
    drop(api);
    let testigo = _carpeta.path().join("getfactura-prueba.db.testigo");
    let permisos = |modo| {
        let permisos = std::fs::Permissions::from_mode(modo);
        std::fs::set_permissions(&testigo, permisos).expect("permisos");
    };
    permisos(0o000);
    let api = &api_de_prueba_en(_carpeta.path());
    let camino = format!("/empresas/{empresa}/emision/reanudar");
    let cuerpo = Some(json!({"folios": [usado(39, 0)], "confirmar": true}));
    let sin_confirmar = Some(json!({"folios": [usado(39, 0)], "confirmar": false}));
    let mira = pedir(api, "dora", "POST", &camino, sin_confirmar).await;
    let negado = pedir(api, "dora", "POST", &camino, cuerpo.clone()).await;
    permisos(0o700);
    negado.es_error(409, "testigo_no_se_lee");
    let carpeta = _carpeta.path().display().to_string();
    assert!(!detalle(&negado).contains(&carpeta), "{}", negado.cuerpo);
    // Antes de confirmar dice lo mismo: lo que se saltaría no se sabe.
    assert_eq!((mira.estado, &mira.cuerpo), (negado.estado, &negado.cuerpo));
    let hecho = pedir(api, "dora", "POST", &camino, cuerpo).await;
    assert_eq!(hecho.cuerpo["reanudado"], true, "{}", hecho.cuerpo);
}

/// Sin poder anotar el folio no se hace el documento, se dice por qué y el folio sigue libre.
#[tokio::test]
async fn sin_escribir_el_testigo_no_se_emite() {
    use std::os::unix::fs::PermissionsExt;
    let Escena {
        _carpeta,
        api,
        empresa,
        ..
    } = &escena_de_prueba();
    let ahora = OffsetDateTime::now_utc() - time::Duration::days(2);
    api.base
        .guardar_actividades(empresa, &[475_201])
        .expect("actividades");
    api.base
        .pedir_folios(empresa, Tipo::Boleta, 5, ahora)
        .expect("folios");
    pedir(
        api,
        "dora",
        "POST",
        &format!("/empresas/{empresa}/certificado/prueba"),
        None,
    )
    .await;
    let testigo = _carpeta.path().join("getfactura-prueba.db.testigo");
    let permisos = |modo| {
        let permisos = std::fs::Permissions::from_mode(modo);
        std::fs::set_permissions(&testigo, permisos).expect("permisos");
    };
    let camino = &format!("/empresas/{empresa}/documentos");
    permisos(0o500);
    let negado = con_clave(api, "dora", "POST", camino, "k", Some(documento(39, None))).await;
    permisos(0o700);
    negado.es_error(409, "testigo_no_se_escribe");
    let dice = detalle(&negado);
    assert!(
        dice.contains("permisos") && dice.contains("espacio"),
        "{dice}"
    );
    let carpeta = _carpeta.path().display().to_string();
    assert!(!dice.contains(&carpeta), "{dice}");
    let hecho = con_clave(api, "dora", "POST", camino, "k", Some(documento(39, None))).await;
    assert_eq!(hecho.cuerpo["folio"], 1, "{}", hecho.cuerpo);
}

/// Hay folios de dos empresas: cada dueño ve los suyos, y ninguno puede solo.
#[tokio::test]
async fn reanuda_solo_quien_es_dueno_de_todas() {
    let Escena {
        _carpeta,
        api,
        empresa,
        ..
    } = escena_de_prueba();
    let otra = json!({"pais": "CL", "identificador": "77654321-7", "nombre": "Otra Inventada",
        "actividad": "Letreros", "direccion": "Pasaje Falso 45", "localidad": "Maipú",
        "correo": "", "telefono": ""});
    let creada = con_clave(&api, "ajeno", "POST", "/empresas", "otra", Some(otra)).await;
    let otra = creada.cuerpo["id"].as_str().expect("id").to_string();
    for id in [&empresa, &otra] {
        let ahora = OffsetDateTime::now_utc();
        api.base
            .pedir_folios(id, Tipo::Boleta, 5, ahora)
            .expect("folios");
    }
    let api = &pausar(api, _carpeta.path());
    let de_otra = json!({"rut": "77654321-7", "tipo": 39, "folio": 0});
    let ambos = json!({"folios": [usado(39, 0), de_otra], "confirmar": true});
    for (quien, id, rut) in [
        ("dora", &empresa, "11111111-1"),
        ("ajeno", &otra, "77654321-7"),
    ] {
        let folios = pedir(api, quien, "GET", &format!("/empresas/{id}/folios"), None).await;
        let conocidos = &folios.cuerpo["pausa"]["conocidos"];
        assert_eq!(conocidos.as_array().map(Vec::len), Some(1));
        assert_eq!(conocidos[0]["rut"], rut);
        let camino = format!("/empresas/{id}/emision/reanudar");
        pedir(api, quien, "POST", &camino, Some(ambos.clone()))
            .await
            .es_error(403, "reanudar_en_el_equipo");
    }
    // Editor en la otra no basta; dueño sí.
    let base = &api.base;
    let camino = format!("/empresas/{empresa}/emision/reanudar");
    base.agregar_miembro(&otra, "dora", None, Rol::Editor, 1)
        .expect("miembro");
    pedir(api, "dora", "POST", &camino, Some(ambos.clone()))
        .await
        .es_error(403, "reanudar_en_el_equipo");
    base.agregar_miembro(&otra, "edu", None, Rol::Dueno, 1)
        .expect("miembro");
    base.agregar_miembro(&empresa, "ajeno", None, Rol::Dueno, 1)
        .expect("miembro");
    let hecho = pedir(api, "ajeno", "POST", &camino, Some(ambos)).await;
    assert_eq!(hecho.cuerpo["reanudado"], true, "{}", hecho.cuerpo);
}

/// La fecha del documento es la de Chile: con otro huso, el error lo dice.
#[tokio::test]
async fn una_fecha_mala_con_otro_huso_lo_dice() {
    let (
        Escena {
            api, empresa, ana, ..
        },
        _,
    ) = &lista().await;
    let acceso = api.motor.acceso(ana, empresa, Editar).expect("acceso");
    let manana = OffsetDateTime::now_utc() + time::Duration::days(3);
    let malo = con(
        documento(39, None),
        "fecha",
        json!(manana.date().to_string()),
    );
    let malo = malo.to_string();
    for (horas, avisa) in [(-3, false), (-4, false), (0, true), (2, true), (-5, true)] {
        let huso = time::UtcOffset::from_hms(horas, 0, 0).expect("huso");
        let ahora = OffsetDateTime::now_utc().to_offset(huso);
        let clave = getfactura_motor::Clave {
            ruta: "/d",
            clave: Some("k"),
        };
        let error = api
            .motor
            .emitir(&acceso, malo.as_bytes(), clave, || Ok(ahora));
        let error = error.expect_err("fecha");
        assert_eq!(error.codigo, "fecha");
        assert_eq!(
            error.mensaje.contains("Chile"),
            avisa,
            "{horas}: {}",
            error.mensaje
        );
    }
}

/// Un documento hecho se devuelve siempre: para eso no hace falta saber la hora.
#[tokio::test]
async fn repetir_la_clave_no_mira_la_hora() {
    let (
        Escena {
            api, empresa, ana, ..
        },
        _,
    ) = &lista().await;
    let acceso = api.motor.acceso(ana, empresa, Editar).expect("acceso");
    let cuerpo = documento(39, None).to_string();
    let emitir = |clave, hora: Result<OffsetDateTime, ErrorAlmacen>| {
        let ruta = "/d";
        let clave = getfactura_motor::Clave {
            ruta,
            clave: Some(clave),
        };
        let hecho = api.motor.emitir(&acceso, cuerpo.as_bytes(), clave, || hora);
        hecho.map(|hecho| (json!(hecho.valor)["folio"].clone(), hecho.repetido))
    };
    let sin_hora = || Err(ErrorAlmacen::Interno("sin huso".into()));
    let primero = emitir("1", Ok(OffsetDateTime::now_utc())).expect("documento");
    assert_eq!(primero, (json!(1), false));
    assert_eq!(emitir("1", sin_hora()), Ok((json!(1), true)));
    let otro = emitir("2", sin_hora()).expect_err("sin hora");
    assert_eq!(otro.codigo, "error_interno");
}
