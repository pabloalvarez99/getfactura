//! Empresas, miembros, clientes, borradores y repeticiones.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Barrier;

use getfactura_domain::{Contenido, Descuento, Estado, Ficha, Item, Rol, leer_decimal};
use getfactura_storage::{Almacen, Creado, Empresa, ErrorAlmacen, Repeticion, Usuario};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const AHORA: i64 = 1_798_038_000;

/// Un almacén con la cuenta «ana» y dos empresas suyas.
struct Escena {
    _dir: TempDir,
    ruta: PathBuf,
    almacen: Almacen,
    ana: Usuario,
    una: String,
    otra: String,
}

fn escena() -> Escena {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let almacen = Almacen::abrir(&ruta).unwrap();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let crear = |nombre: &str| {
        let r = repeticion(&ana.id, "/empresas", nombre, 0);
        let ficha = ficha("11111111-1", nombre);
        almacen.crear_empresa("CL", &ficha, &r, AHORA).unwrap()
    };
    let (una, otra) = (crear("Una").valor.id, crear("Otra").valor.id);
    Escena {
        _dir: dir,
        ruta,
        almacen,
        ana,
        una,
        otra,
    }
}

impl Escena {
    fn repeticion(&self, empresa: &str, clave: &str) -> Repeticion {
        repeticion(&self.ana.id, &format!("/empresas/{empresa}"), clave, 0)
    }

    fn cliente(&self, empresa: &str, identificador: &str, nombre: &str) -> String {
        let r = self.repeticion(empresa, &format!("c-{identificador}"));
        let ficha = ficha(identificador, nombre);
        let creado = self.almacen.crear_cliente(empresa, &ficha, &r, AHORA);
        creado.unwrap().valor.id
    }

    fn borrador(&self, empresa: &str, cliente: Option<&str>, clave: &str, ahora: i64) -> String {
        let r = self.repeticion(empresa, clave);
        let contenido = contenido(cliente);
        let creado = self.almacen.crear_borrador(empresa, &contenido, &r, ahora);
        creado.unwrap().valor.id
    }

    fn contar(&self, tabla: &str) -> i64 {
        let con = Connection::open(&self.ruta).unwrap();
        con.query_row(&format!("SELECT count(*) FROM {tabla}"), [], |f| f.get(0))
            .unwrap()
    }

    fn nombres(&self, buscar: &str) -> Vec<String> {
        let pagina = self.almacen.clientes(&self.una, buscar, 1).unwrap();
        pagina.datos.into_iter().map(|c| c.ficha.nombre).collect()
    }

    fn ids(&self, estado: Option<Estado>, buscar: &str) -> Vec<String> {
        let pagina = self.almacen.borradores(&self.una, estado, buscar, 1);
        pagina.unwrap().datos.into_iter().map(|b| b.id).collect()
    }
}

fn repeticion(usuario_id: &str, ruta: &str, clave: &str, cuerpo: u8) -> Repeticion {
    Repeticion {
        usuario_id: usuario_id.into(),
        ruta: ruta.into(),
        clave: clave.into(),
        cuerpo_hash: [cuerpo; 32],
    }
}

fn ficha(identificador: &str, nombre: &str) -> Ficha {
    Ficha {
        identificador: identificador.into(),
        nombre: nombre.into(),
        actividad: "Panadería".into(),
        direccion: "Calle Inventada 123".into(),
        localidad: "Ñuñoa".into(),
        correo: "a@ejemplo.invalid".into(),
        telefono: "+56 2".into(),
    }
}

fn contenido(cliente: Option<&str>) -> Contenido {
    let decimal = |t: &str| leer_decimal(t).unwrap();
    let item = |cantidad: &str, precio: &str, descuento| Item {
        descripcion: format!("Cosa de {precio}"),
        cantidad: decimal(cantidad),
        precio_unitario: decimal(precio),
        descuento,
        impuesto: "iva".into(),
    };
    Contenido {
        cliente_id: cliente.map(Into::into),
        fecha: Some(date!(2026 - 12 - 23)),
        notas: "dos\nlíneas".into(),
        descuento_global: Some(decimal("5.50")),
        items: vec![
            item("999999.9999", "9999999999.9999", None),
            item("0.0001", "0", Some(Descuento::Porcentaje(decimal("33.33")))),
            item("3", "1500.50", Some(Descuento::Monto(decimal("100")))),
        ],
    }
}

/// Corre lo mismo a la vez en varios hilos.
fn a_la_vez<T: Send>(hilos: usize, tarea: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let partida = Barrier::new(hilos);
    std::thread::scope(|s| {
        let lista: Vec<_> = (0..hilos)
            .map(|i| {
                let (partida, tarea) = (&partida, &tarea);
                s.spawn(move || {
                    partida.wait();
                    tarea(i)
                })
            })
            .collect();
        lista.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[test]
fn empresa_se_crea_se_edita_y_queda_con_dueno() {
    let e = escena();
    let empresa = e.almacen.empresa(&e.una).unwrap();
    assert_eq!(empresa.ficha, ficha("11111111-1", "Una"));
    assert_eq!((empresa.pais.as_str(), empresa.version), ("CL", 1));
    assert_eq!(e.almacen.rol(&e.ana.id, &e.una).unwrap(), Some(Rol::Dueno));

    let nueva = ficha("22222222-2", "Álamo");
    let editada = e.almacen.editar_empresa(&e.una, &nueva, 1, AHORA + 5);
    let editada = editada.unwrap();
    assert_eq!(
        editada,
        Empresa {
            ficha: nueva.clone(),
            version: 2,
            actualizado_en: AHORA + 5,
            ..empresa
        }
    );
    assert_eq!(
        e.almacen.editar_empresa(&e.una, &nueva, 1, AHORA),
        Err(ErrorAlmacen::VersionDesactualizada)
    );
    assert_eq!(e.almacen.empresa(&e.una).unwrap(), editada);

    let nombres: Vec<_> = e.almacen.empresas_de(&e.ana.id).unwrap();
    let nombres: Vec<_> = nombres
        .iter()
        .map(|(m, r)| (&*m.ficha.nombre, *r))
        .collect();
    assert_eq!(nombres, [("Álamo", Rol::Dueno), ("Otra", Rol::Dueno)]);
    assert_eq!(
        e.almacen.empresa("no-existe"),
        Err(ErrorAlmacen::NoEncontrado)
    );
}

#[test]
fn miembros_con_cuenta_nueva_y_existente() {
    let e = escena();
    let a = &e.almacen;
    let beto = a
        .agregar_miembro(&e.una, "beto", Some("h"), Rol::Editor, AHORA)
        .unwrap();
    assert_eq!(a.rol(&beto.id, &e.una).unwrap(), Some(Rol::Editor));
    assert_eq!(a.rol(&beto.id, &e.otra).unwrap(), None);
    assert_eq!(
        a.miembros(&e.una).unwrap(),
        [(e.ana.clone(), Rol::Dueno), (beto.clone(), Rol::Editor)]
    );

    // Nombre tomado, aunque sea de otra empresa y con otras mayúsculas.
    assert_eq!(
        a.agregar_miembro(&e.otra, "BETO", Some("x"), Rol::Dueno, AHORA),
        Err(ErrorAlmacen::UsuarioOcupado)
    );
    assert_eq!(a.usuario_y_clave("beto").unwrap().unwrap().1, "h");

    // Una cuenta que ya existe: mismo usuario, sin tocar su clave.
    let mismo = a.agregar_miembro(&e.otra, "BETO", None, Rol::Lector, AHORA);
    assert_eq!(mismo.unwrap(), beto);
    assert_eq!(a.usuario_y_clave("beto").unwrap().unwrap().1, "h");
    assert_eq!(a.empresas_de(&beto.id).unwrap().len(), 2);
    assert_eq!(
        a.agregar_miembro(&e.otra, "beto", None, Rol::Dueno, AHORA),
        Err(ErrorAlmacen::UsuarioOcupado)
    );
    assert_eq!(a.rol(&beto.id, &e.otra).unwrap(), Some(Rol::Lector));
    assert_eq!(
        a.agregar_miembro(&e.una, "nadie", None, Rol::Lector, AHORA),
        Err(ErrorAlmacen::UsuarioNoExiste)
    );

    // Se va, vuelve con otro rol.
    a.quitar_miembro(&e.una, &beto.id).unwrap();
    assert_eq!(a.rol(&beto.id, &e.una).unwrap(), None);
    assert_eq!(
        a.quitar_miembro(&e.una, &beto.id),
        Err(ErrorAlmacen::NoEncontrado)
    );
    a.agregar_miembro(&e.una, "beto", None, Rol::Lector, AHORA)
        .unwrap();

    // Empresa que no existe: no queda ni la cuenta.
    assert_eq!(
        a.agregar_miembro("no-existe", "carla", Some("h"), Rol::Editor, AHORA),
        Err(ErrorAlmacen::NoEncontrado)
    );
    assert_eq!(a.usuario_y_clave("carla").unwrap(), None);
}

#[test]
fn el_ultimo_dueno_no_se_quita() {
    let e = escena();
    let a = &e.almacen;
    a.agregar_miembro(&e.una, "beto", Some("h"), Rol::Editor, AHORA)
        .unwrap();
    assert_eq!(
        a.quitar_miembro(&e.una, &e.ana.id),
        Err(ErrorAlmacen::UltimoDueno)
    );
    assert_eq!(a.rol(&e.ana.id, &e.una).unwrap(), Some(Rol::Dueno));

    let carla = a
        .agregar_miembro(&e.una, "carla", Some("h"), Rol::Dueno, AHORA)
        .unwrap();
    a.quitar_miembro(&e.una, &e.ana.id).unwrap();
    assert_eq!(
        a.quitar_miembro(&e.una, &carla.id),
        Err(ErrorAlmacen::UltimoDueno)
    );
}

#[test]
fn dos_duenos_que_se_quitan_a_la_vez() {
    let e = escena();
    for vuelta in 0..30 {
        let r = repeticion(&e.ana.id, "/empresas", &format!("v{vuelta}"), 0);
        let empresa = e
            .almacen
            .crear_empresa("CL", &ficha("11111111-1", "X"), &r, AHORA)
            .unwrap()
            .valor
            .id;
        let otro = e
            .almacen
            .agregar_miembro(
                &empresa,
                &format!("u{vuelta}"),
                Some("h"),
                Rol::Dueno,
                AHORA,
            )
            .unwrap();
        let ids = [&e.ana.id, &otro.id];
        let resultados = a_la_vez(2, |i| e.almacen.quitar_miembro(&empresa, ids[i]));
        assert!(resultados.contains(&Ok(())), "{resultados:?}");
        assert!(
            resultados.contains(&Err(ErrorAlmacen::UltimoDueno)),
            "{resultados:?}"
        );
        let quedan = e.almacen.miembros(&empresa).unwrap();
        assert_eq!(quedan.len(), 1);
        assert_eq!(quedan[0].1, Rol::Dueno);
    }
}

#[test]
fn cliente_se_crea_y_se_edita() {
    let e = escena();
    let a = &e.almacen;
    let id = e.cliente(&e.una, "22222222-2", "Almacén");
    let otro = e.cliente(&e.una, "33333333-3", "Botillería");
    // El mismo identificador sí vale en otra empresa.
    e.cliente(&e.otra, "22222222-2", "Almacén");

    let repetido = a.crear_cliente(
        &e.una,
        &ficha("22222222-2", "Copia"),
        &e.repeticion(&e.una, "copia"),
        AHORA,
    );
    assert_eq!(repetido, Err(ErrorAlmacen::ClienteRepetido));
    assert_eq!(
        a.editar_cliente(&e.una, &otro, &ficha("22222222-2", "B"), 1, AHORA),
        Err(ErrorAlmacen::ClienteRepetido)
    );

    let nueva = ficha("44444444-4", "Zapatería");
    let editado = a.editar_cliente(&e.una, &id, &nueva, 1, AHORA + 9).unwrap();
    assert_eq!((editado.version, &editado.ficha), (2, &nueva));
    assert_eq!(
        (editado.creado_en, editado.actualizado_en),
        (AHORA, AHORA + 9)
    );
    assert_eq!(a.cliente(&e.una, &id).unwrap(), editado);
    assert_eq!(
        a.editar_cliente(&e.una, &id, &ficha("44444444-4", "Vieja"), 1, AHORA),
        Err(ErrorAlmacen::VersionDesactualizada)
    );
    assert_eq!(a.cliente(&e.una, &id).unwrap(), editado);
    assert_eq!(
        e.nombres("zapateria"),
        ["Zapatería"],
        "la búsqueda se pone al día"
    );
    assert!(e.nombres("almacen").is_empty());
}

#[test]
fn buscar_y_ordenar_clientes() {
    let e = escena();
    e.cliente(&e.una, "11111111-1", "Zoila");
    e.cliente(&e.una, "12345678-K", "ÑUÑOA Ltda.");
    e.cliente(&e.una, "33333333-3", "Álvarez 100%");
    e.cliente(&e.una, "44444444-4", "beto_y_cia");
    // La misma ñ, en dos piezas.
    e.cliente(&e.una, "55555555-5", "Pin\u{303}era");

    assert_eq!(
        e.nombres(""),
        [
            "Álvarez 100%",
            "beto_y_cia",
            "ÑUÑOA Ltda.",
            "Pin\u{303}era",
            "Zoila"
        ]
    );
    for texto in [
        "ñuñoa",
        "NUNOA",
        " nun\u{303}oa ",
        "ltda.",
        "12.345.678-k",
        "12345678-K",
    ] {
        assert_eq!(e.nombres(texto), ["ÑUÑOA Ltda."], "{texto}");
    }
    for texto in ["piñera", "PINERA", "pin\u{303}era"] {
        assert_eq!(e.nombres(texto), ["Pin\u{303}era"], "{texto}");
    }
    assert_eq!(e.nombres("%"), ["Álvarez 100%"]);
    assert_eq!(e.nombres("_"), ["beto_y_cia"]);
    assert_eq!(e.nombres("."), ["ÑUÑOA Ltda."]);
    assert!(e.nombres("' OR 1=1 --").is_empty());
}

#[test]
fn las_listas_van_de_a_cincuenta() {
    let e = escena();
    for n in 0..101 {
        // Mismo nombre y misma hora: el orden lo decide el id.
        let c = e.cliente(&e.una, &format!("{n}-0"), "Igual");
        e.borrador(&e.una, Some(&c), &format!("b{n}"), AHORA);
    }
    let mut clientes = Vec::new();
    let mut borradores = Vec::new();
    for (pagina, largo, hay_mas) in [(1, 50, true), (2, 50, true), (3, 1, false), (4, 0, false)] {
        let c = e.almacen.clientes(&e.una, "igual", pagina).unwrap();
        assert_eq!((c.datos.len(), c.hay_mas), (largo, hay_mas));
        clientes.extend(c.datos.into_iter().map(|c| c.id));
        let b = e.almacen.borradores(&e.una, None, "igual", pagina).unwrap();
        assert_eq!((b.datos.len(), b.hay_mas), (largo, hay_mas));
        borradores.extend(b.datos.into_iter().map(|b| b.id));
    }
    for ids in [clientes, borradores] {
        assert_eq!(ids.len(), 101);
        assert!(ids.is_sorted());
    }
    let lejos = e.almacen.clientes(&e.una, "", u32::MAX).unwrap();
    assert!(lejos.datos.is_empty());
}

#[test]
fn borrador_vuelve_identico() {
    let e = escena();
    let cliente = e.cliente(&e.una, "22222222-2", "Almacén");
    let id = e.borrador(&e.una, Some(&cliente), "b", AHORA);

    // Cerrar y reabrir: lo que vale es lo que quedó en el archivo.
    let Escena {
        ruta,
        almacen,
        una,
        _dir,
        ..
    } = e;
    drop(almacen);
    let almacen = Almacen::abrir(&ruta).unwrap();
    let leido = almacen.borrador(&una, &id).unwrap();
    let original = contenido(Some(&cliente));
    assert_eq!(leido.contenido, original);
    // `==` no mira los ceros del final; el texto sí.
    assert_eq!(format!("{:?}", leido.contenido), format!("{original:?}"));
    assert_eq!((leido.estado, leido.version), (Estado::Borrador, 1));
    assert_eq!(
        leido.cliente,
        Some(almacen.cliente(&una, &cliente).unwrap())
    );

    // Vacío también se guarda, y reemplaza todo.
    let vacio = Contenido {
        cliente_id: None,
        fecha: None,
        notas: String::new(),
        descuento_global: None,
        items: Vec::new(),
    };
    let editado = almacen
        .editar_borrador(&una, &id, &vacio, 1, AHORA + 3)
        .unwrap();
    assert_eq!(editado.contenido, vacio);
    assert_eq!((editado.version, editado.actualizado_en), (2, AHORA + 3));
    assert_eq!(editado.cliente, None);
}

#[test]
fn el_borrador_trae_los_datos_de_hoy_del_cliente() {
    let e = escena();
    let cliente = e.cliente(&e.una, "22222222-2", "Antes");
    let id = e.borrador(&e.una, Some(&cliente), "b", AHORA);
    let nueva = ficha("22222222-2", "Después");
    e.almacen
        .editar_cliente(&e.una, &cliente, &nueva, 1, AHORA)
        .unwrap();
    let leido = e.almacen.borrador(&e.una, &id).unwrap();
    assert_eq!(leido.cliente.unwrap().ficha, nueva);
}

/// Ni recién descartado, ni descartado después de completarlo. Con su versión al día.
#[test]
fn un_descartado_no_se_edita() {
    let e = escena();
    let a = &e.almacen;
    for (clave, pasos) in [
        ("b1", vec![Estado::Descartado]),
        ("b2", vec![Estado::Completo, Estado::Descartado]),
    ] {
        let id = e.borrador(&e.una, None, clave, AHORA);
        for (version, estado) in (1..).zip(pasos) {
            a.cambiar_estado(&e.una, &id, estado, version, AHORA + version)
                .unwrap();
        }
        let descartado = a.borrador(&e.una, &id).unwrap();
        assert_eq!(descartado.estado, Estado::Descartado);
        let mut otro = contenido(None);
        otro.notas = "Cambiado".into();
        otro.items.clear();
        assert_eq!(
            a.editar_borrador(&e.una, &id, &otro, descartado.version, AHORA + 9),
            Err(ErrorAlmacen::NoEditable)
        );
        assert_eq!(a.borrador(&e.una, &id).unwrap(), descartado);
    }
}

#[test]
fn estados_y_versiones_del_borrador() {
    let e = escena();
    let a = &e.almacen;
    let id = e.borrador(&e.una, None, "b", AHORA);
    let completo = a
        .cambiar_estado(&e.una, &id, Estado::Completo, 1, AHORA + 1)
        .unwrap();
    assert_eq!((completo.estado, completo.version), (Estado::Completo, 2));

    // Con las dos fallas manda la versión.
    let otro = contenido(None);
    assert_eq!(
        a.editar_borrador(&e.una, &id, &otro, 1, AHORA),
        Err(ErrorAlmacen::VersionDesactualizada)
    );
    assert_eq!(
        a.editar_borrador(&e.una, &id, &otro, 2, AHORA),
        Err(ErrorAlmacen::NoEditable)
    );
    assert_eq!(
        a.cambiar_estado(&e.una, &id, Estado::Descartado, 1, AHORA),
        Err(ErrorAlmacen::VersionDesactualizada)
    );
    assert_eq!(a.borrador(&e.una, &id).unwrap(), completo);
}

#[test]
fn dos_ediciones_a_la_vez_gana_una() {
    let e = escena();
    let id = e.borrador(&e.una, None, "b", AHORA);
    let resultados = a_la_vez(8, |i| {
        let mut c = contenido(None);
        c.notas = format!("hilo {i}");
        e.almacen.editar_borrador(&e.una, &id, &c, 1, AHORA)
    });
    let ganador: Vec<_> = resultados.iter().flatten().collect();
    assert_eq!(ganador.len(), 1);
    assert_eq!(e.almacen.borrador(&e.una, &id).unwrap(), *ganador[0]);
    assert_eq!(e.contar("borrador_items"), 3, "no quedan ítems sueltos");
}

#[test]
fn lista_de_borradores() {
    let e = escena();
    let nunoa = e.cliente(&e.una, "12345678-K", "Ñuñoa");
    let viejo = e.borrador(&e.una, Some(&nunoa), "1", AHORA);
    let sin_cliente = e.borrador(&e.una, None, "2", AHORA + 1);
    let descartado = e.borrador(&e.una, Some(&nunoa), "3", AHORA + 2);
    e.almacen
        .cambiar_estado(&e.una, &descartado, Estado::Descartado, 1, AHORA + 3)
        .unwrap();

    assert_eq!(e.ids(None, ""), [sin_cliente.clone(), viejo.clone()]);
    assert_eq!(e.ids(Some(Estado::Descartado), ""), [descartado]);
    assert!(e.ids(Some(Estado::Completo), "").is_empty());
    for texto in ["NUNOA", "12.345.678", "nun\u{303}oa"] {
        assert_eq!(e.ids(None, texto), [viejo.as_str()], "{texto}");
    }
    assert!(e.ids(None, "%").is_empty());

    e.almacen
        .editar_borrador(&e.una, &viejo, &contenido(None), 1, AHORA + 9)
        .unwrap();
    assert_eq!(e.ids(None, ""), [viejo, sin_cliente]);
    let listado = e.almacen.borradores(&e.una, None, "", 1).unwrap();
    assert_eq!(listado.datos[0].contenido, contenido(None));
}

#[test]
fn buscar_borradores_por_lo_vendido() {
    let e = escena();
    let vendiendo = |cliente: Option<&str>, descripciones: &[&str]| {
        let mut contenido = contenido(cliente);
        let modelo = contenido.items[0].clone();
        let items = descripciones.iter().map(|descripcion| Item {
            descripcion: (*descripcion).into(),
            ..modelo.clone()
        });
        contenido.items = items.collect();
        contenido
    };
    let crear = |empresa: &str, clave: &str, contenido: &Contenido, ahora: i64| {
        let r = e.repeticion(empresa, clave);
        let creado = e.almacen.crear_borrador(empresa, contenido, &r, ahora);
        creado.unwrap().valor.id
    };
    let nunoa = e.cliente(&e.una, "12345678-K", "Ñuñoa");
    let pan = ["Pan amasado", "Piñón 100% molido", "Cajón_grande"];
    let pan = crear(&e.una, "1", &vendiendo(None, &pan), AHORA);
    let varios = ["Leña", "Leña seca", "Carga d'agua"];
    let lena = crear(&e.una, "2", &vendiendo(Some(&nunoa), &varios), AHORA + 1);
    let vacio = crear(&e.una, "3", &vendiendo(None, &[]), AHORA + 2);
    let ajeno = crear(
        &e.otra,
        "4",
        &vendiendo(None, &["Leña ajena", "Pan"]),
        AHORA,
    );

    // Cualquier ítem, no solo el primero. Con las reglas del cliente.
    for texto in [
        "amasado",
        "PIÑON",
        "pinon",
        "pin\u{303}o\u{301}n",
        "100%",
        "cajon_g",
        " cajón ",
        "n a",
    ] {
        assert_eq!(e.ids(None, texto), [pan.as_str()], "{texto}");
    }
    // Calzan dos de sus ítems, o un ítem y el cliente: sale una vez.
    for texto in ["leña", "LENA", "d'agua", "nu", "12.345"] {
        assert_eq!(e.ids(None, texto), [lena.as_str()], "{texto}");
    }
    assert_eq!(e.ids(None, "a"), [lena.clone(), pan.clone()]);
    assert_eq!(e.ids(None, ""), [vacio, lena.clone(), pan.clone()]);
    for texto in [
        "1%0",
        "pan%molido",
        "caj_n",
        "ajena",
        "amasado piñon",
        "' OR 1=1 --",
    ] {
        assert!(e.ids(None, texto).is_empty(), "{texto}");
    }
    let otra = e.almacen.borradores(&e.otra, None, "pan", 1).unwrap();
    assert_eq!(otra.datos.len(), 1);
    assert_eq!(otra.datos[0].id, ajeno);

    // Se busca en lo de ahora, y el estado sigue mandando.
    let cambio = vendiendo(None, &["Queso"]);
    e.almacen
        .editar_borrador(&e.una, &pan, &cambio, 1, AHORA + 3)
        .unwrap();
    assert!(e.ids(None, "amasado").is_empty());
    e.almacen
        .cambiar_estado(&e.una, &pan, Estado::Descartado, 2, AHORA + 4)
        .unwrap();
    assert!(e.ids(None, "queso").is_empty());
    assert_eq!(e.ids(Some(Estado::Descartado), "queso"), [pan]);
    // Los clientes no se buscan por lo que compraron.
    assert!(e.nombres("leña").is_empty());
}

#[test]
fn nada_se_ve_ni_se_toca_desde_otra_empresa() {
    let e = escena();
    let a = &e.almacen;
    let cliente = e.cliente(&e.una, "22222222-2", "Almacén");
    let borrador = e.borrador(&e.una, Some(&cliente), "b", AHORA);
    let beto = a
        .agregar_miembro(&e.una, "beto", Some("h"), Rol::Editor, AHORA)
        .unwrap();
    let antes = (
        a.cliente(&e.una, &cliente).unwrap(),
        a.borrador(&e.una, &borrador).unwrap(),
    );

    let no = ErrorAlmacen::NoEncontrado;
    let f = ficha("99999999-9", "Robado");
    let c = contenido(None);
    assert_eq!(a.cliente(&e.otra, &cliente).unwrap_err(), no);
    assert_eq!(
        a.editar_cliente(&e.otra, &cliente, &f, 1, AHORA)
            .unwrap_err(),
        no
    );
    assert_eq!(a.borrador(&e.otra, &borrador).unwrap_err(), no);
    assert_eq!(
        a.editar_borrador(&e.otra, &borrador, &c, 1, AHORA)
            .unwrap_err(),
        no
    );
    assert_eq!(
        a.cambiar_estado(&e.otra, &borrador, Estado::Descartado, 1, AHORA)
            .unwrap_err(),
        no
    );
    assert_eq!(a.quitar_miembro(&e.otra, &beto.id).unwrap_err(), no);
    assert!(a.clientes(&e.otra, "", 1).unwrap().datos.is_empty());
    assert!(a.borradores(&e.otra, None, "", 1).unwrap().datos.is_empty());
    assert_eq!(a.miembros(&e.otra).unwrap().len(), 1);

    let despues = (
        a.cliente(&e.una, &cliente).unwrap(),
        a.borrador(&e.una, &borrador).unwrap(),
    );
    assert_eq!(antes, despues);
    assert_eq!(a.rol(&beto.id, &e.una).unwrap(), Some(Rol::Editor));
}

/// Sin cliente, lo único que lo protege es la empresa del propio borrador.
#[test]
fn un_borrador_sin_cliente_tampoco_se_ve_desde_otra_empresa() {
    let e = escena();
    let a = &e.almacen;
    let id = e.borrador(&e.una, None, "b", AHORA);
    let antes = a.borrador(&e.una, &id).unwrap();

    let c = contenido(None);
    for ajeno in [
        a.borrador(&e.otra, &id),
        a.editar_borrador(&e.otra, &id, &c, 1, AHORA + 1),
        a.cambiar_estado(&e.otra, &id, Estado::Descartado, 1, AHORA + 1),
    ] {
        assert_eq!(ajeno, Err(ErrorAlmacen::NoEncontrado));
    }
    assert_eq!(a.borrador(&e.una, &id).unwrap(), antes);
}

#[test]
fn quitar_de_una_empresa_no_quita_de_la_otra() {
    let e = escena();
    let a = &e.almacen;
    let beto = a
        .agregar_miembro(&e.una, "beto", Some("h"), Rol::Editor, AHORA)
        .unwrap();
    a.agregar_miembro(&e.otra, "beto", None, Rol::Lector, AHORA)
        .unwrap();
    a.quitar_miembro(&e.una, &beto.id).unwrap();
    assert_eq!(a.rol(&beto.id, &e.una).unwrap(), None);
    assert_eq!(a.rol(&beto.id, &e.otra).unwrap(), Some(Rol::Lector));
}

#[test]
fn la_base_rechaza_un_cliente_ajeno() {
    let e = escena();
    let a = &e.almacen;
    let ajeno = e.cliente(&e.otra, "22222222-2", "De la otra");
    let propio = e.borrador(&e.una, None, "b", AHORA);
    for malo in [ajeno.as_str(), "no-existe"] {
        let c = contenido(Some(malo));
        assert_eq!(
            a.crear_borrador(&e.una, &c, &e.repeticion(&e.una, malo), AHORA),
            Err(ErrorAlmacen::ClienteInvalido)
        );
        assert_eq!(
            a.editar_borrador(&e.una, &propio, &c, 1, AHORA),
            Err(ErrorAlmacen::ClienteInvalido)
        );
    }
    assert_eq!(e.contar("borradores"), 1);
    assert_eq!(a.borrador(&e.una, &propio).unwrap().version, 1);

    // Sin pasar por el código: la clave foránea sola basta.
    let con = Connection::open(&e.ruta).unwrap();
    con.pragma_update(None, "foreign_keys", true).unwrap();
    let error = con
        .execute(
            "UPDATE borradores SET cliente_id = ?1 WHERE id = ?2",
            [&ajeno, &propio],
        )
        .unwrap_err();
    assert!(error.to_string().contains("FOREIGN KEY"), "{error}");
}

#[test]
fn repetir_no_duplica() {
    let e = escena();
    let a = &e.almacen;
    let f = ficha("22222222-2", "Almacén");
    let r = e.repeticion(&e.una, "k");
    let primero = a.crear_cliente(&e.una, &f, &r, AHORA).unwrap();
    assert!(!primero.repetido);
    let segundo = a.crear_cliente(&e.una, &f, &r, AHORA + 50).unwrap();
    assert_eq!(
        segundo,
        Creado {
            valor: primero.valor.clone(),
            repetido: true
        }
    );

    // Devuelve el recurso como está hoy.
    let nueva = ficha("22222222-2", "Cambió");
    a.editar_cliente(&e.una, &primero.valor.id, &nueva, 1, AHORA)
        .unwrap();
    let tercero = a.crear_cliente(&e.una, &f, &r, AHORA).unwrap();
    assert_eq!(tercero.valor.ficha, nueva);

    let otro_cuerpo = Repeticion {
        cuerpo_hash: [9; 32],
        ..r.clone()
    };
    assert_eq!(
        a.crear_cliente(&e.una, &f, &otro_cuerpo, AHORA),
        Err(ErrorAlmacen::ClaveConOtroCuerpo)
    );
    assert_eq!(e.contar("clientes"), 1);

    // La misma clave vale aparte en otra ruta y para otra persona.
    e.borrador(&e.otra, None, "k", AHORA);
    let beto = a
        .agregar_miembro(&e.una, "beto", Some("h"), Rol::Editor, AHORA)
        .unwrap();
    let de_beto = Repeticion {
        usuario_id: beto.id,
        ..r
    };
    let f = ficha("33333333-3", "Otro");
    assert!(
        !a.crear_cliente(&e.una, &f, &de_beto, AHORA)
            .unwrap()
            .repetido
    );
    assert_eq!(e.contar("clientes"), 2);
}

#[test]
fn lo_rechazado_no_gasta_la_clave() {
    let e = escena();
    let a = &e.almacen;
    e.cliente(&e.una, "22222222-2", "Almacén");
    let r = e.repeticion(&e.una, "k");
    let antes = e.contar("repeticiones");
    let repetido = a.crear_cliente(&e.una, &ficha("22222222-2", "X"), &r, AHORA);
    assert_eq!(repetido, Err(ErrorAlmacen::ClienteRepetido));
    let malo = a.crear_borrador(&e.una, &contenido(Some("no")), &r, AHORA);
    assert_eq!(malo, Err(ErrorAlmacen::ClienteInvalido));
    assert_eq!(e.contar("repeticiones"), antes);

    let corregido = Repeticion {
        cuerpo_hash: [1; 32],
        ..r
    };
    let creado = a.crear_cliente(&e.una, &ficha("33333333-3", "X"), &corregido, AHORA);
    assert!(!creado.unwrap().repetido);
}

#[test]
fn repetir_a_la_vez_crea_uno_solo() {
    let e = escena();
    let a = &e.almacen;
    let r = e.repeticion(&e.una, "k");
    let f = ficha("22222222-2", "Almacén");
    let clientes = a_la_vez(12, |_| a.crear_cliente(&e.una, &f, &r, AHORA).unwrap());
    assert_eq!(clientes.iter().filter(|c| !c.repetido).count(), 1);
    assert!(clientes.iter().all(|c| c.valor == clientes[0].valor));

    let r = e.repeticion(&e.una, "k2");
    let c = contenido(None);
    let borradores = a_la_vez(12, |_| a.crear_borrador(&e.una, &c, &r, AHORA).unwrap());
    assert_eq!(borradores.iter().filter(|b| !b.repetido).count(), 1);
    assert_eq!(e.contar("borradores"), 1);
    assert_eq!(e.contar("borrador_items"), 3);

    let r = repeticion(&e.ana.id, "/empresas", "k3", 0);
    let empresas = a_la_vez(12, |_| a.crear_empresa("CL", &f, &r, AHORA).unwrap());
    assert_eq!(empresas.iter().filter(|m| !m.repetido).count(), 1);
    assert_eq!(e.contar("empresas"), 3);
    assert_eq!(e.contar("miembros"), 3);
}

#[test]
fn repetir_empresa_sin_acceso_no_la_muestra() {
    let e = escena();
    let a = &e.almacen;
    a.agregar_miembro(&e.una, "beto", Some("h"), Rol::Dueno, AHORA)
        .unwrap();
    a.quitar_miembro(&e.una, &e.ana.id).unwrap();
    let r = repeticion(&e.ana.id, "/empresas", "Una", 0);
    assert_eq!(
        a.crear_empresa("CL", &ficha("11111111-1", "Una"), &r, AHORA),
        Err(ErrorAlmacen::NoEncontrado)
    );
    assert_eq!(e.contar("empresas"), 2);
}
