//! La cuenta local, el borrador inicial y `empezar`: todo o nada.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Barrier;

use getfactura_domain::{Contenido, Ficha, Item, Rol, leer_decimal};
use getfactura_storage::{Almacen, Borrador, Creado, Empresa, ErrorAlmacen, Inicial, Repeticion};
use rusqlite::Connection;
use tempfile::TempDir;

const AHORA: i64 = 1_798_038_000;
const VARIABLE: &str = "GETFACTURA_PRUEBA_EMPEZAR";

type Resultado = Result<Creado<(Empresa, Option<Borrador>)>, ErrorAlmacen>;

fn base() -> (TempDir, PathBuf, Almacen, String) {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let almacen = Almacen::abrir(&ruta).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap().id;
    (dir, ruta, almacen, local)
}

fn ficha() -> Ficha {
    Ficha {
        identificador: "11111111-1".into(),
        nombre: "Panadería Inventada".into(),
        actividad: String::new(),
        direccion: String::new(),
        localidad: String::new(),
        correo: String::new(),
        telefono: String::new(),
    }
}

/// Aquí el contenido guardado es un texto cualquiera, que queda en las notas.
fn leer(inicial: &Inicial) -> Result<Contenido, ErrorAlmacen> {
    Ok(Contenido {
        cliente_id: None,
        fecha: None,
        notas: inicial.contenido.clone(),
        descuento_global: None,
        items: vec![Item {
            descripcion: "Harina".into(),
            cantidad: leer_decimal("1").unwrap(),
            precio_unitario: leer_decimal("1000").unwrap(),
            descuento: None,
            impuesto: "iva".into(),
        }],
    })
}

fn empezar(almacen: &Almacen, usuario: &str, clave: &str) -> Resultado {
    let repeticion = Repeticion {
        usuario_id: usuario.into(),
        ruta: "/empezar".into(),
        clave: clave.into(),
        cuerpo_hash: [0; 32],
    };
    almacen.empezar("CL", &ficha(), &repeticion, AHORA, leer)
}

fn contar(ruta: &Path) -> Vec<i64> {
    let con = Connection::open(ruta).unwrap();
    [
        "empresas",
        "miembros",
        "borradores",
        "borrador_items",
        "repeticiones",
        "borrador_inicial WHERE contenido IS NOT NULL",
    ]
    .map(|tabla| {
        con.query_row(&format!("SELECT count(*) FROM {tabla}"), [], |f| f.get(0))
            .unwrap()
    })
    .to_vec()
}

#[test]
fn la_cuenta_local_es_una_y_no_tiene_clave() {
    let (_dir, _ruta, almacen, local) = base();
    assert_eq!(almacen.cuenta_local(AHORA + 9).unwrap().id, local);
    assert_eq!(almacen.usuario_y_clave("local"), Ok(None));
    // Tampoco se le puede poner una.
    let cambio = almacen.cambiar_clave("local", "hash");
    assert_eq!(cambio, Err(ErrorAlmacen::NoEncontrado));
    let otra = almacen.crear_primer_usuario("ana", "hash", AHORA);
    assert_eq!(otra, Err(ErrorAlmacen::YaConfigurado));
    assert_eq!(almacen.cuenta_local(AHORA).unwrap().id, local);
    // Con una cuenta con clave al lado, ya no es una base sin claves.
    let empresa = empezar(&almacen, &local, "k").unwrap().valor.0.id;
    almacen
        .agregar_miembro(&empresa, "ana", Some("hash"), Rol::Editor, AHORA)
        .unwrap();
    let error = almacen.cuenta_local(AHORA);
    assert_eq!(error, Err(ErrorAlmacen::YaConfigurado));
}

#[test]
fn con_otra_cuenta_no_hay_cuenta_local() {
    let dir = tempfile::tempdir().unwrap();
    let almacen = Almacen::abrir(&dir.path().join("getfactura.db")).unwrap();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let error = almacen.cuenta_local(AHORA);
    assert_eq!(error, Err(ErrorAlmacen::YaConfigurado));
    let (cuenta, hash) = almacen.usuario_y_clave("ana").unwrap().unwrap();
    assert_eq!((cuenta, hash.as_str()), (ana, "hash"));
}

#[test]
fn hay_un_inicial_por_persona_y_manda_la_version() {
    let (_dir, _ruta, almacen, local) = base();
    let guardar = |texto: &str, version| {
        let guardado = almacen.guardar_inicial(&local, "CL", texto, version, AHORA);
        guardado.map(|inicial| inicial.version)
    };
    let vieja = Err(ErrorAlmacen::VersionDesactualizada);
    assert_eq!(almacen.inicial(&local), Ok(None));
    assert_eq!(guardar("a", Some(1)), vieja);
    assert_eq!(guardar("a", None), Ok(1));
    assert_eq!(guardar("b", None), vieja);
    assert_eq!(guardar("b", Some(1)), Ok(2));
    assert_eq!(guardar("c", Some(1)), vieja);
    let guardado = almacen.inicial(&local).unwrap().unwrap();
    assert_eq!((guardado.contenido.as_str(), guardado.version), ("b", 2));
    let nadie = almacen.guardar_inicial("nadie", "CL", "a", None, AHORA);
    assert_eq!(nadie, Err(ErrorAlmacen::NoEncontrado));
}

#[test]
fn empezar_pasa_el_inicial_a_la_empresa_y_repetir_devuelve_lo_mismo() {
    let (_dir, ruta, almacen, local) = base();
    almacen
        .guardar_inicial(&local, "CL", "primero", None, AHORA)
        .unwrap();
    let creado = empezar(&almacen, &local, "k").unwrap();
    let (empresa, borrador) = &creado.valor;
    let borrador = borrador.as_ref().unwrap();
    assert!(!creado.repetido);
    assert_eq!(borrador.contenido.notas, "primero");
    assert_eq!(
        almacen.borrador(&empresa.id, &borrador.id).as_ref(),
        Ok(borrador)
    );
    assert_eq!(almacen.rol(&local, &empresa.id), Ok(Some(Rol::Dueno)));
    assert_eq!(almacen.inicial(&local), Ok(None));
    assert_eq!(contar(&ruta), [1, 1, 1, 1, 2, 0]);

    // Un inicial nuevo no se va con la repetición, y el borrador vuelve como está hoy.
    // Sigue la cuenta: la versión 1 no vuelve a valer.
    let segundo = almacen
        .guardar_inicial(&local, "CL", "segundo", None, AHORA)
        .unwrap();
    assert_eq!(segundo.version, 2);
    let mut otro = borrador.contenido.clone();
    otro.notas = "editado".into();
    let editado = almacen
        .editar_borrador(&empresa.id, &borrador.id, &otro, 1, AHORA)
        .unwrap();
    let repetido = empezar(&almacen, &local, "k").unwrap();
    assert!(repetido.repetido);
    assert_eq!(repetido.valor, (empresa.clone(), Some(editado)));
    assert_eq!(contar(&ruta), [1, 1, 1, 1, 2, 1]);
}

#[test]
fn sin_inicial_solo_crea_la_empresa_tambien_al_repetir() {
    let (_dir, ruta, almacen, local) = base();
    let creado = empezar(&almacen, &local, "k").unwrap();
    assert_eq!(creado.valor.1, None);
    almacen
        .guardar_inicial(&local, "CL", "después", None, AHORA)
        .unwrap();
    assert_eq!(empezar(&almacen, &local, "k").unwrap().valor, creado.valor);
    assert_eq!(contar(&ruta), [1, 1, 0, 0, 1, 1]);
}

#[test]
fn con_otro_pais_no_cambia_nada() {
    let (_dir, ruta, almacen, local) = base();
    almacen
        .guardar_inicial(&local, "XX", "a", None, AHORA)
        .unwrap();
    let error = empezar(&almacen, &local, "k").unwrap_err();
    assert_eq!(error, ErrorAlmacen::OtroPais);
    assert_eq!(contar(&ruta), [0, 0, 0, 0, 0, 1]);
}

/// La base falla en cada paso, uno por uno: nunca queda nada a medias.
#[test]
fn una_falla_en_cualquier_paso_no_cambia_nada() {
    let (_dir, ruta, almacen, local) = base();
    almacen
        .guardar_inicial(&local, "CL", "a", None, AHORA)
        .unwrap();
    let antes = almacen.inicial(&local).unwrap();
    let con = Connection::open(&ruta).unwrap();
    for paso in [
        "INSERT ON empresas",
        "INSERT ON miembros",
        "INSERT ON borradores",
        "INSERT ON borrador_items",
        "UPDATE ON borrador_inicial",
        "INSERT ON repeticiones",
        "INSERT ON repeticiones WHEN NEW.ruta = '/empezar'",
    ] {
        con.execute_batch(&format!(
            "CREATE TRIGGER corte AFTER {paso} BEGIN SELECT RAISE(ABORT, 'corte'); END;"
        ))
        .unwrap();
        let error = empezar(&almacen, &local, "k").unwrap_err();
        assert!(
            matches!(error, ErrorAlmacen::Interno(_)),
            "{paso}: {error:?}"
        );
        assert_eq!(contar(&ruta), [0, 0, 0, 0, 0, 1], "{paso}");
        assert_eq!(almacen.inicial(&local).unwrap(), antes, "{paso}");
        con.execute_batch("DROP TRIGGER corte").unwrap();
    }
    // La clave no se gastó: ahora sí resulta.
    assert!(!empezar(&almacen, &local, "k").unwrap().repetido);
    assert_eq!(contar(&ruta), [1, 1, 1, 1, 2, 0]);
}

/// Ocho a la vez, cada uno con la clave que le toca.
fn a_la_vez(almacen: &Almacen, usuario: &str, clave: impl Fn(usize) -> String) -> Vec<Resultado> {
    let salida = Barrier::new(8);
    std::thread::scope(|hilos| {
        let hilos: Vec<_> = (0..8)
            .map(|n| {
                let (salida, clave) = (&salida, clave(n));
                hilos.spawn(move || {
                    salida.wait();
                    empezar(almacen, usuario, &clave)
                })
            })
            .collect();
        hilos.into_iter().map(|hilo| hilo.join().unwrap()).collect()
    })
}

#[test]
fn a_la_vez_nunca_salen_dos_borradores() {
    for _ in 0..10 {
        let (_dir, ruta, almacen, local) = base();
        let guardar = || almacen.guardar_inicial(&local, "CL", "a", None, AHORA);
        guardar().unwrap();
        // Con la misma clave: una empresa, un borrador, y todos reciben los mismos.
        let todos = a_la_vez(&almacen, &local, |_| "k".into());
        let todos: Vec<_> = todos.into_iter().map(Result::unwrap).collect();
        assert_eq!(todos.iter().filter(|creado| !creado.repetido).count(), 1);
        assert!(todos.iter().all(|creado| creado.valor == todos[0].valor));
        assert!(todos[0].valor.1.is_some());
        assert_eq!(contar(&ruta), [1, 1, 1, 1, 2, 0]);

        // Con claves distintas: cada una crea su empresa, pero el borrador lo lleva una sola.
        guardar().unwrap();
        let todos = a_la_vez(&almacen, &local, |n| format!("k{n}"));
        let con_borrador = todos
            .into_iter()
            .filter(|creado| creado.as_ref().unwrap().valor.1.is_some());
        assert_eq!(con_borrador.count(), 1);
        assert_eq!(contar(&ruta), [9, 9, 2, 2, 11, 0]);
    }
}

#[test]
fn nadie_ve_ni_se_lleva_el_inicial_ajeno() {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let almacen = Almacen::abrir(&ruta).unwrap();
    let ana = almacen.crear_primer_usuario("ana", "h", AHORA).unwrap().id;
    let de_ana = empezar(&almacen, &ana, "k").unwrap().valor.0;
    let beto = almacen.agregar_miembro(&de_ana.id, "beto", Some("h"), Rol::Dueno, AHORA);
    let beto = beto.unwrap().id;

    let inicial = almacen.guardar_inicial(&ana, "CL", "secreto", None, AHORA);
    assert_eq!(almacen.inicial(&beto), Ok(None));
    let pisar = almacen.guardar_inicial(&beto, "CL", "x", Some(1), AHORA);
    assert_eq!(pisar, Err(ErrorAlmacen::VersionDesactualizada));
    // La misma clave de Ana, usada por Beto, es otra petición.
    let de_beto = empezar(&almacen, &beto, "k").unwrap();
    assert!(!de_beto.repetido);
    assert_eq!(de_beto.valor.1, None);
    assert_ne!(de_beto.valor.0.id, de_ana.id);
    assert_eq!(almacen.inicial(&ana).unwrap(), Some(inicial.unwrap()));

    // Quien perdió el acceso no recibe la empresa ni el borrador al repetir.
    let empezada = empezar(&almacen, &ana, "k2").unwrap().valor;
    assert_eq!(empezada.1.unwrap().contenido.notas, "secreto");
    almacen
        .agregar_miembro(&empezada.0.id, "beto", None, Rol::Dueno, AHORA)
        .unwrap();
    almacen.quitar_miembro(&empezada.0.id, &ana).unwrap();
    assert_eq!(
        empezar(&almacen, &ana, "k2"),
        Err(ErrorAlmacen::NoEncontrado)
    );
}

/// No es una prueba: es el proceso hijo. Sin la variable no hace nada.
#[test]
fn hijo_que_empieza() {
    let Ok(ruta) = std::env::var(VARIABLE) else {
        return;
    };
    let almacen = Almacen::abrir(Path::new(&ruta)).unwrap();
    let local = almacen.cuenta_local(AHORA).unwrap().id;
    let mut n = almacen.empresas_de(&local).unwrap().len();
    loop {
        // Tras un corte, el que se había guardado sigue esperando.
        if almacen.inicial(&local).unwrap().is_none() {
            almacen
                .guardar_inicial(&local, "CL", &n.to_string(), None, AHORA)
                .unwrap();
        }
        empezar(&almacen, &local, &n.to_string()).unwrap();
        println!("ok {n}");
        std::io::stdout().flush().unwrap();
        n += 1;
    }
}

#[test]
fn corte_en_medio_de_empezar() {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("getfactura.db");
    let mut hechas = 0;
    for vuelta in 0..8 {
        let mut hijo = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hijo_que_empieza", "--nocapture"])
            .env(VARIABLE, &ruta)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let avisos = BufReader::new(hijo.stdout.take().unwrap()).lines();
        let mut avisos = avisos.map_while(Result::ok).filter(|l| l.contains("ok "));
        for _ in 0..10 + vuelta * 7 {
            avisos.next().expect("el hijo terminó antes de tiempo");
            hechas += 1;
        }
        hijo.kill().unwrap(); // SIGKILL
        hijo.wait().unwrap();
        hechas += avisos.count();

        let almacen = Almacen::abrir(&ruta).unwrap();
        let local = almacen.cuenta_local(AHORA).unwrap().id;
        let empresas = almacen.empresas_de(&local).unwrap();
        assert!(empresas.len() >= hechas, "se perdió una ya confirmada");
        hechas = empresas.len();
        let mut notas: Vec<usize> = Vec::new();
        for (empresa, _) in &empresas {
            let borradores = almacen.borradores(&empresa.id, None, "", 1).unwrap().datos;
            assert_eq!(borradores.len(), 1, "una empresa quedó a medias");
            assert_eq!(borradores[0].contenido.items.len(), 1);
            notas.push(borradores[0].contenido.notas.parse().unwrap());
        }
        if let Some(inicial) = almacen.inicial(&local).unwrap() {
            notas.push(inicial.contenido.parse().unwrap());
        }
        // Cada borrador está una sola vez: en su empresa o todavía esperando.
        notas.sort_unstable();
        assert_eq!(notas, (0..notas.len()).collect::<Vec<_>>());
    }
}
