//! Contrato de la tanda B, pruebas 6, 7, 8, 9, 11 y 12.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Barrier;
use std::time::{Duration, Instant};

use getfactura_domain::planilla::leer_planilla;
use getfactura_domain::{Estado, Ficha, perfil};
use getfactura_fiscal::Tipo;
use time::macros::date;

use super::*;
use crate::pruebas_comun::{AHORA, abrir, carpeta, emision, empresa};

const HORA: i64 = 1_798_000_000;
const HOY: Date = date!(2026 - 12 - 25);
const TITULOS: &str = "documento;rut;fecha;descripcion;cantidad;exento;notas;precio\n";
const TRES: &str = "A-1;76.123.456-0;24-12-2026;Pan;2,5;;Hola;1.500\n\
    A-1;;;Queso;1;sí;;12345\n\
    A-2;77654321-7;;Vino;10;;;0,500\n\
    A-3;76123456-0;;Sal;;;;100\n";

struct Mesa {
    almacen: Almacen,
    usuario: String,
    claves: std::cell::Cell<u32>,
}

fn ficha(rut: &str, nombre: &str) -> Ficha {
    Ficha {
        identificador: rut.into(),
        nombre: nombre.into(),
        actividad: String::new(),
        direccion: String::new(),
        localidad: String::new(),
        correo: String::new(),
        telefono: String::new(),
    }
}

impl Mesa {
    /// `e` tiene dos clientes, y `f` otro que `e` no tiene.
    fn nueva(almacen: Almacen) -> Mesa {
        empresa(&almacen, "e", "11111111-1");
        empresa(&almacen, "f", "22222222-2");
        let usuario = almacen.cuenta_local(HORA).unwrap().id;
        let mesa = Mesa {
            almacen,
            usuario,
            claves: 0.into(),
        };
        for (e, rut, nombre) in [
            ("e", "76123456-0", "Uno"),
            ("e", "77654321-7", "Dos"),
            ("f", "12345678-5", "Ajeno"),
        ] {
            let ficha = ficha(rut, nombre);
            let clave = mesa.clave();
            mesa.almacen.crear_cliente(e, &ficha, &clave, HORA).unwrap();
        }
        mesa
    }

    fn clave(&self) -> Repeticion {
        self.claves.set(self.claves.get() + 1);
        Repeticion {
            usuario_id: self.usuario.clone(),
            ruta: "/planilla".into(),
            clave: self.claves.get().to_string(),
            cuerpo_hash: [1; 32],
        }
    }

    fn ver(&self, carga: &Carga) -> Revision {
        let revision = self.almacen.revisar_planilla("e", carga.clone()).unwrap();
        assert_eq!(revision.errores, []);
        revision
    }

    fn crear(&self, carga: &Carga, vista: &Revision) -> Result<PlanillaCreada, ErrorAlmacen> {
        let huella = vista.huella.unwrap();
        let clave = self.clave();
        let hecho = self
            .almacen
            .crear_de_planilla("e", carga.clone(), &huella, &clave, HORA)?;
        assert!(!hecho.repetido);
        Ok(hecho.valor)
    }

    fn cargar(&self, filas: &str) -> PlanillaCreada {
        let carga = carga(filas);
        self.crear(&carga, &self.ver(&carga)).unwrap()
    }

    fn cuantos(&self) -> [i64; 4] {
        let con = self.almacen.con();
        [
            "borradores",
            "borrador_items",
            "planillas",
            "planilla_borradores",
        ]
        .map(|tabla| {
            let sql = format!("SELECT count(*) FROM {tabla}");
            con.query_row(&sql, [], |f| f.get(0)).unwrap()
        })
    }
}

fn mesa() -> (tempfile::TempDir, Mesa) {
    let (dir, ruta) = carpeta();
    let mesa = Mesa::nueva(abrir(&ruta));
    (dir, mesa)
}

/// Una base de las de verdad, sin nada de prueba.
fn abrir_normal(ruta: &Path) -> Almacen {
    std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    Almacen::abrir(ruta).unwrap()
}

fn carga_de(texto: &str) -> Carga {
    Carga {
        lectura: leer_planilla(perfil("CL").unwrap(), texto.as_bytes()),
        repetir: false,
        hoy: HOY,
    }
}

fn carga(filas: &str) -> Carga {
    carga_de(&format!("{TITULOS}{filas}"))
}

fn repetir(carga: &Carga) -> Carga {
    Carga {
        repetir: true,
        ..carga.clone()
    }
}

#[test]
fn se_crea_lo_que_se_vio() {
    let (_dir, mesa) = mesa();
    let carga = carga(TRES);
    let vista = mesa.ver(&carga);
    assert_eq!(mesa.cuantos(), [0; 4], "revisar no guarda");
    assert_eq!((vista.filas, vista.se_crean), (4, 3));
    // 3.750 + IVA + 12.345 exento; 5 + IVA; 100 + IVA.
    let totales: Vec<_> = vista.documentos.iter().map(|d| d.totales.total).collect();
    assert_eq!(totales, [16_808.into(), 6.into(), 119.into()]);
    assert_eq!(vista.total, 16_933.into());
    let nuevos = |d: &PorCrear| d.situacion == Situacion::Nuevo && d.se_crea;
    assert!(vista.documentos.iter().all(nuevos) && vista.cargas.is_empty());

    let (huella, clave) = (vista.huella.unwrap(), mesa.clave());
    let crear = || {
        let hecho = mesa
            .almacen
            .crear_de_planilla("e", carga.clone(), &huella, &clave, HORA);
        hecho.unwrap()
    };
    let hecho = crear();
    assert_eq!(mesa.cuantos(), [3, 4, 1, 3]);
    for (id, visto) in hecho.valor.borradores.iter().zip(&vista.documentos) {
        let borrador = mesa.almacen.borrador("e", id).unwrap();
        assert_eq!(borrador.contenido, visto.contenido);
        assert_eq!((borrador.estado, borrador.version), (Estado::Borrador, 1));
    }
    let fechas: Vec<_> = vista.documentos.iter().map(|d| d.contenido.fecha).collect();
    let espera = [Some(date!(2026 - 12 - 24)), Some(HOY), Some(HOY)];
    assert_eq!(fechas, espera);

    // La misma clave da lo mismo, aunque ya no quede nada nuevo.
    let otra = crear();
    assert!(otra.repetido && otra.valor == hecho.valor);
    assert_eq!(mesa.cuantos(), [3, 4, 1, 3]);
}

/// Prueba 6.
#[test]
fn entre_revisar_y_crear() {
    let (_dir, mesa) = mesa();
    let vista = mesa.ver(&carga(TRES));
    let cambio = |carga: Carga| {
        let hecho = mesa.crear(&carga, &vista);
        assert!(
            matches!(hecho, Err(ErrorAlmacen::PlanillaCambio)),
            "{hecho:?}"
        );
        assert_eq!(mesa.cuantos(), [0; 4]);
    };
    let (uno, dos) = ("76.123.456-0", "77654321-7");
    cambio(carga(
        &TRES.replace(uno, "x").replace(dos, uno).replace('x', dos),
    ));
    for (viejo, nuevo) in [
        ("Vino", "Vinos"),
        ("Hola", "Hola."),
        ("0,500", "0,501"),
        (";10;", ";11;"),
        (";sí;", ";no;"),
        ("24-12", "23-12"),
        ("A-3", "A-4"),
        ("A-1;;;Queso", "A-0;76123456-0;;Queso"),
    ] {
        assert!(TRES.contains(viejo));
        cambio(carga(&TRES.replace(viejo, nuevo)));
    }
    cambio(repetir(&carga(TRES)));
    cambio(Carga {
        hoy: date!(2026 - 12 - 26),
        ..carga(TRES)
    });
    // Con otra huella cualquiera, tampoco.
    let hecho = mesa
        .almacen
        .crear_de_planilla("e", carga(TRES), &[0; 32], &mesa.clave(), HORA);
    assert!(matches!(hecho, Err(ErrorAlmacen::PlanillaCambio)));

    let cliente = &vista.documentos[1].cliente;
    let ficha = ficha("77654321-7", "Dos y medio");
    let almacen = &mesa.almacen;
    almacen
        .editar_cliente("e", &cliente.id, &ficha, 1, HORA)
        .unwrap();
    cambio(carga(TRES));
    // Aunque vuelva a decir lo mismo, alguien lo tocó.
    almacen
        .editar_cliente("e", &cliente.id, &cliente.ficha, 2, HORA)
        .unwrap();
    cambio(carga(TRES));

    // Con todas las fechas escritas, cambiar de día no cambia nada.
    let fija = carga("9;76123456-0;1-1-2026;Pan;;;;1\n");
    let vista = mesa.ver(&fija);
    let mañana = Carga {
        hoy: date!(2026 - 12 - 26),
        ..fija
    };
    mesa.crear(&mañana, &vista).unwrap();
}

fn situaciones(vista: &Revision) -> Vec<&'static str> {
    vista
        .documentos
        .iter()
        .map(|d| match d.situacion {
            Situacion::Nuevo => "nuevo",
            Situacion::YaCargado { .. } => "ya",
            Situacion::Parecido { .. } => "parecido",
        })
        .collect()
}

/// Prueba 7.
#[test]
fn lo_ya_cargado_no_se_duplica_sin_decirlo() {
    let (_dir, mesa) = mesa();
    let primera = mesa.cargar(TRES);
    // Guardada otra vez, con otra cara y el mismo valor; y al otro día.
    let otra_cara = "PRECIO,Notas,Rut,Documento,Descripción,Cantidad,Exento,Fecha\r\n\
         $ 1500,Hola,76123456-0,A-1,Pan,\"2,50\",no,2026-12-24\r\n\
         12.345,,,A-1,Queso,,SI,\r\n,,,,,,,\r\n\
         \"0,5\",,77.654.321-7,A-2,Vino,\"10,0\",,\r\n\
         \"100,00\",,76123456-0,A-3,Sal,1,,\r\n";
    for texto in [format!("{TITULOS}{TRES}"), otra_cara.into()] {
        let otra = Carga {
            hoy: date!(2027 - 01 - 02),
            ..carga_de(&texto)
        };
        let vista = mesa.ver(&otra);
        assert_eq!(situaciones(&vista), ["ya"; 3]);
        assert_eq!((vista.se_crean, vista.total), (0, 0.into()));
        let anterior = CargaAnterior {
            planilla_id: primera.planilla_id.clone(),
            creada_en: HORA,
            borradores: 3,
        };
        assert_eq!(vista.cargas, [anterior]);
        let hecho = mesa.crear(&otra, &vista);
        assert!(matches!(hecho, Err(ErrorAlmacen::PlanillaRepetida)));
    }
    assert_eq!(mesa.cuantos()[0], 3);

    // Uno más, y uno cambiado: se crean esos, y el otro queda.
    let corregida = TRES.replace("Vino", "Vino tinto") + "A-4;76123456-0;;Té;;;;7\n";
    let vista = mesa.ver(&carga(&corregida));
    assert_eq!(situaciones(&vista), ["ya", "parecido", "ya", "nuevo"]);
    assert_eq!((vista.se_crean, vista.total), (2, 14.into()));
    let hecho = mesa.crear(&carga(&corregida), &vista).unwrap();
    assert_eq!((hecho.borradores.len(), mesa.cuantos()[0]), (2, 5));

    // Elegirlo es otra huella, y crea todos.
    let todos = repetir(&carga(&corregida));
    let vista = mesa.ver(&todos);
    assert_eq!((vista.se_crean, vista.cargas.len()), (4, 2));
    assert_eq!(mesa.crear(&todos, &vista).unwrap().borradores.len(), 4);
}

#[test]
fn dos_ventas_iguales_son_dos_borradores() {
    let (_dir, mesa) = mesa();
    let pan = |nombre: &str| format!("{nombre};76123456-0;;Pan;;;;5\n");
    let (uno, dos, tres) = (pan("1"), pan("2"), pan("3"));
    // El 4 dice la fecha, aunque sea la de hoy: no es lo mismo que dejarla vacía.
    let filas = format!("{uno}{dos}4;76123456-0;25-12-2026;Pan;;;;5\n");
    let vista = mesa.ver(&carga(&filas));
    assert_eq!(situaciones(&vista), ["nuevo"; 3]);
    let [aviso] = &vista.avisos[..] else {
        panic!("{:?}", vista.avisos);
    };
    let dicho = aviso.to_string();
    assert!(
        dicho.starts_with("Fila 3, documento: ") && dicho.contains("fila 2"),
        "{dicho}"
    );
    assert_eq!(mesa.cargar(&filas).borradores.len(), 3);

    // Antes dos y ahora dos: ninguno, ni en otro orden ni con otros nombres. Y ya no se avisa.
    for filas in [
        uno.clone(),
        format!("{dos}{uno}"),
        format!("{tres}{}", pan("9")),
    ] {
        let vista = mesa.ver(&carga(&filas));
        assert_eq!((vista.se_crean, vista.avisos.len()), (0, 0), "{filas}");
    }
    // Antes dos y ahora tres: el nuevo es el que trae otro nombre, aunque venga primero.
    let filas = format!("{tres}{uno}{dos}");
    let vista = mesa.ver(&carga(&filas));
    assert_eq!(situaciones(&vista), ["nuevo", "ya", "ya"]);
    assert_eq!(
        (vista.se_crean, vista.total, vista.avisos.len()),
        (1, 6.into(), 2)
    );
    // Lo descartado cuenta como cargado, y se dice de cada uno.
    let hecho = mesa.cargar(&filas);
    mesa.almacen
        .descartar_planilla("e", &hecho.planilla_id, HORA)
        .unwrap();
    let vista = mesa.ver(&carga(&filas));
    let descartado = |d: &PorCrear| {
        matches!(
            d.situacion,
            Situacion::YaCargado {
                descartado: true,
                ..
            }
        )
    };
    let descartados: Vec<_> = vista.documentos.iter().map(descartado).collect();
    assert_eq!((descartados, vista.se_crean), (vec![true, false, false], 0));
    // Al repetir se crean todos, y también se avisa.
    let vista = mesa.ver(&repetir(&carga(&filas)));
    assert_eq!((vista.se_crean, vista.avisos.len()), (3, 2));
    // Con dos cargados, uno descartado, y otro nombre: se nombra el que sigue.
    let vista = mesa.ver(&carga(&pan("7")));
    assert!(!descartado(&vista.documentos[0]));
}

/// Un azar que se repite con la misma semilla.
struct Azar(u64);

impl Azar {
    fn hasta(&mut self, tope: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % tope as u64) as usize
    }

    fn mezclar<T>(&mut self, lista: &mut [T]) {
        for i in (1..lista.len()).rev() {
            lista.swap(i, self.hasta(i + 1));
        }
    }
}

/// Una planilla que crece, con muchas ventas iguales. Cargarla otra vez, también en otro orden y
/// con algo descartado, no crea nada. Si creció, crea justo lo agregado.
#[test]
fn una_planilla_que_crece_al_azar() {
    let semilla = std::env::var("GETFACTURA_SEMILLA").map_or(20_261_225, |s| s.parse().unwrap());
    let mut azar = Azar(semilla);
    for _ in 0..8 {
        let (_dir, mesa) = mesa();
        let mut filas: Vec<(String, usize)> = Vec::new();
        let escribir = |filas: &[(String, usize)]| -> String {
            let fila = |(nombre, tipo): &(String, usize)| {
                let (rut, precio) = (["76123456-0", "77654321-7"][tipo % 2], tipo / 2 + 1);
                format!("{nombre};{rut};;Pan;;;;{precio}\n")
            };
            filas.iter().map(fila).collect()
        };
        let mut hechos = 0;
        for vuelta in 0..12 {
            let nuevas: Vec<_> = (0..=azar.hasta(5))
                .map(|i| (format!("V{vuelta}-{i}"), azar.hasta(4)))
                .collect();
            filas.extend(nuevas.clone());
            azar.mezclar(&mut filas);
            let pedido = carga(&escribir(&filas));
            let vista = mesa.ver(&pedido);
            let se_crean = vista.documentos.iter().filter(|d| d.se_crea);
            let mut nombres: Vec<_> = se_crean.map(|d| d.nombre.clone()).collect();
            nombres.sort();
            let espera: Vec<_> = nuevas.into_iter().map(|(nombre, _)| nombre).collect();
            assert_eq!(nombres, espera, "semilla {semilla}");
            let hecho = mesa.crear(&pedido, &vista).unwrap();
            hechos += espera.len() as i64;
            assert_eq!(mesa.cuantos()[0], hechos);
            if azar.hasta(3) == 0 {
                mesa.almacen
                    .descartar_planilla("e", &hecho.planilla_id, HORA)
                    .unwrap();
            }

            azar.mezclar(&mut filas);
            let mut otros_nombres = filas.clone();
            for (i, (nombre, _)) in otros_nombres.iter_mut().enumerate() {
                *nombre = format!("otro {i}");
            }
            for filas in [&filas, &otros_nombres] {
                let pedido = carga(&escribir(filas));
                let hecho = mesa.crear(&pedido, &mesa.ver(&pedido));
                let repetida = matches!(hecho, Err(ErrorAlmacen::PlanillaRepetida));
                assert!(repetida, "{hecho:?}, semilla {semilla}");
            }
            assert_eq!(mesa.cuantos()[0], hechos);
        }
    }
}

/// Planillas sin relación entre sí: de cada venta igual se crea lo que falta para las que trae.
#[test]
fn contra_lo_cargado_se_cuenta() {
    let mut azar = Azar(77);
    for _ in 0..8 {
        let (_dir, mesa) = mesa();
        let mut cargados = [0; 3];
        for _ in 0..15 {
            let tipos: Vec<usize> = (0..=azar.hasta(8)).map(|_| azar.hasta(3)).collect();
            let filas: String = tipos
                .iter()
                .enumerate()
                .map(|(i, tipo)| format!("{i};76123456-0;;Pan {tipo};;;;5\n"))
                .collect();
            let vienen = [0, 1, 2].map(|tipo| tipos.iter().filter(|t| **t == tipo).count());
            let faltan: usize = (0..3)
                .map(|t| usize::saturating_sub(vienen[t], cargados[t]))
                .sum();
            let pedido = carga(&filas);
            let vista = mesa.ver(&pedido);
            assert_eq!(vista.se_crean, faltan, "{filas} con {cargados:?}");
            if faltan > 0 {
                mesa.crear(&pedido, &vista).unwrap();
            }
            cargados = [0, 1, 2].map(|t| vienen[t].max(cargados[t]));
        }
    }
}

/// A más de un año de hoy puede ser un año mal escrito. Se avisa, y se puede crear igual.
#[test]
fn una_fecha_lejana_lleva_aviso() {
    let (_dir, mesa) = mesa();
    for (fecha, hoy, avisa) in [
        ("25-12-2025", HOY, false),
        ("24-12-2025", HOY, true),
        ("25-12-2027", HOY, false),
        ("26-12-2027", HOY, true),
        ("24-12-0026", HOY, true),
        ("31-12-9999", HOY, true),
        ("", HOY, false),
        ("28-2-2027", date!(2028 - 02 - 29), true),
        ("1-3-2027", date!(2028 - 02 - 29), false),
        ("29-2-2028", date!(2029 - 03 - 01), false),
        ("29-2-2028", date!(2029 - 03 - 02), true),
    ] {
        let filas = format!("1;76123456-0;;Pan;;;;1\n1;;{fecha};Té;;;;1\n");
        let pedido = Carga {
            hoy,
            ..carga(&filas)
        };
        let vista = mesa.ver(&pedido);
        let dichos: Vec<_> = vista.avisos.iter().map(ToString::to_string).collect();
        assert_eq!(
            dichos.len(),
            usize::from(avisa),
            "{fecha} {hoy}: {dichos:?}"
        );
        if avisa {
            // En la fila que trae la fecha, no en la primera del documento.
            assert!(dichos[0].starts_with("Fila 3, fecha: "), "{dichos:?}");
        }
        assert_eq!(vista.se_crean, 1);
    }
}

/// El mes siguiente la numeración empieza otra vez.
#[test]
fn el_mismo_nombre_no_basta() {
    let (_dir, mesa) = mesa();
    mesa.cargar("12;76123456-0;;Pan;;;;5\n");
    let ver = |filas: &str| situaciones(&mesa.ver(&carga(filas)))[0];
    assert_eq!(ver("12;76123456-0;;Pan;;;;6\n"), "parecido");
    assert_eq!(ver("12;77654321-7;;Pan;;;;5\n"), "nuevo");
    for otro in [
        "12;76123456-0;1-1-2026;Pan;;;;5\n",
        "12;76123456-0;;pan;;;;5\n",
        "12;76123456-0;;Pan;1,1;;;5\n",
        "12;76123456-0;;Pan;;sí;;5\n",
        "12;76123456-0;;Pan;;;Nota;5\n",
        "12;76123456-0;;Pan;;;;5\n12;;;Pan;;;;5\n",
    ] {
        assert_eq!(ver(otro), "parecido", "{otro}");
    }
    // Otro nombre no lo hace nuevo.
    assert_eq!(ver("13;76123456-0;;Pan;;;;5\n"), "ya");
}

#[test]
fn dos_cargas_a_la_vez() {
    let (_dir, ruta) = carpeta();
    let Mesa {
        almacen, usuario, ..
    } = Mesa::nueva(abrir_normal(&ruta));
    let huella = almacen
        .revisar_planilla("e", carga(TRES))
        .unwrap()
        .huella
        .unwrap();
    let salida = Barrier::new(8);
    let bien = std::thread::scope(|hilos| {
        let todos: Vec<_> = (0..8)
            .map(|i| {
                let (almacen, usuario, salida) = (&almacen, &usuario, &salida);
                hilos.spawn(move || {
                    let clave = Repeticion {
                        usuario_id: usuario.clone(),
                        ruta: "/p".into(),
                        clave: format!("hilo {i}"),
                        cuerpo_hash: [2; 32],
                    };
                    salida.wait();
                    almacen
                        .crear_de_planilla("e", carga(TRES), &huella, &clave, HORA)
                        .map_err(|e| assert!(matches!(e, ErrorAlmacen::PlanillaCambio)))
                        .is_ok()
                })
            })
            .collect();
        todos
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|bien| *bien)
            .count()
    });
    assert_eq!(bien, 1);
}

#[test]
fn con_errores_no_hay_huella() {
    let (_dir, mesa) = mesa();
    // Un RUT bueno de nadie, el de otra empresa, y un precio malo: se dicen los tres.
    let filas = "1;11111111-1;;Pan;;;;5\n2;;;Pan;;;;1.5\n2;12345678-5;;Pan;;;;5\n";
    let mala = carga(filas);
    let vista = mesa.almacen.revisar_planilla("e", mala.clone()).unwrap();
    assert!(vista.huella.is_none() && vista.documentos.is_empty());
    let dichos: Vec<_> = vista.errores.iter().map(ToString::to_string).collect();
    let nadie = "rut: no hay un cliente con ese RUT. Créalo primero.";
    let espera = [
        format!("Fila 2, {nadie}"),
        "Fila 3, precio: escribe 1500 o 1,5.".into(),
        format!("Fila 4, {nadie}"),
    ];
    assert_eq!(dichos, espera);
    let hecho = mesa
        .almacen
        .crear_de_planilla("e", mala, &[0; 32], &mesa.clave(), HORA);
    let Err(ErrorAlmacen::PlanillaInvalida(dicho)) = hecho else {
        panic!("{hecho:?}");
    };
    assert_eq!(dicho, espera[0]);
}

/// Prueba 11, la parte del almacén. El rol lo mira el motor.
#[test]
fn de_otra_empresa_nada() {
    let (_dir, mesa) = mesa();
    let creada = mesa.cargar(TRES);
    let antes = mesa.cuantos();
    let a = &mesa.almacen;
    for otra in ["f", "no-esta"] {
        let hecho = a.descartar_planilla(otra, &creada.planilla_id, HORA);
        assert!(matches!(hecho, Err(ErrorAlmacen::NoEncontrado)));
    }
    let hecho = a.descartar_planilla("e", "no-esta", HORA);
    assert!(matches!(hecho, Err(ErrorAlmacen::NoEncontrado)));
    let hecho = a.revisar_planilla("no-esta", carga(TRES));
    assert!(matches!(hecho, Err(ErrorAlmacen::NoEncontrado)));
    let hecho = a.crear_de_planilla("no-esta", carga(TRES), &[0; 32], &mesa.clave(), HORA);
    assert!(matches!(hecho, Err(ErrorAlmacen::NoEncontrado)));

    // Lo que cargó una empresa no marca nada en la otra, ni vale su huella.
    for (rut, nombre) in [("76123456-0", "Uno"), ("77654321-7", "Dos")] {
        let ficha = ficha(rut, nombre);
        a.crear_cliente("f", &ficha, &mesa.clave(), HORA).unwrap();
    }
    let vista = a.revisar_planilla("f", carga(TRES)).unwrap();
    assert_eq!(situaciones(&vista), ["nuevo"; 3]);
    assert!(vista.cargas.is_empty());
    let huella = vista.huella.unwrap();
    let hecho = a.crear_de_planilla("e", carga(TRES), &huella, &mesa.clave(), HORA);
    assert!(matches!(hecho, Err(ErrorAlmacen::PlanillaCambio)));
    assert_eq!(mesa.cuantos(), antes);
}

/// Prueba 12.
#[test]
fn descartar_no_toca_lo_que_alguien_uso() {
    let (_dir, mesa) = mesa();
    let a = &mesa.almacen;
    let otra = mesa.cargar("Z;76123456-0;;Otra;;;;9\n");
    let filas: String = (0..6)
        .map(|i| format!("{i};76123456-0;;Pan {i};;;;5\n"))
        .collect();
    let PlanillaCreada {
        planilla_id,
        borradores: ids,
    } = mesa.cargar(&filas);
    let editado = a.borrador("e", &ids[0]).unwrap().contenido;
    a.editar_borrador("e", &ids[0], &editado, 1, HORA).unwrap();
    a.cambiar_estado("e", &ids[1], Estado::Completo, 1, HORA)
        .unwrap();
    // Fue y volvió: quedó igual, pero alguien lo tocó.
    a.cambiar_estado("e", &ids[2], Estado::Completo, 1, HORA)
        .unwrap();
    a.cambiar_estado("e", &ids[2], Estado::Borrador, 2, HORA)
        .unwrap();
    a.pedir_folios("e", Tipo::Factura, 5, AHORA).unwrap();
    let mut pedido = emision("doc", Tipo::Factura);
    pedido.borrador_id = Some(ids[3].clone());
    a.emitir("e", &pedido, AHORA).unwrap();

    let descartar = || a.descartar_planilla("e", &planilla_id, HORA + 9).unwrap();
    let cuantos = |descartados, dejados| Descartados {
        descartados,
        dejados,
    };
    assert_eq!(descartar(), cuantos(2, 4));
    let como = |id: &String| {
        let b = a.borrador("e", id).unwrap();
        (b.estado, b.version, b.actualizado_en)
    };
    let quedaron = || ids.iter().map(como).collect::<Vec<_>>();
    let foto = quedaron();
    let espera = [
        (Estado::Borrador, 2, HORA),
        (Estado::Completo, 2, HORA),
        (Estado::Borrador, 3, HORA),
        (Estado::Borrador, 1, HORA),
        (Estado::Descartado, 2, HORA + 9),
        (Estado::Descartado, 2, HORA + 9),
    ];
    assert_eq!(foto, espera);
    assert_eq!(descartar(), cuantos(0, 4));
    assert_eq!(quedaron(), foto);
    assert_eq!(como(&otra.borradores[0]).0, Estado::Borrador);

    // Sigue contando como cargado, y se dice cuáles se descartaron.
    let vista = mesa.ver(&carga(&filas));
    let descartados: Vec<_> = vista
        .documentos
        .iter()
        .map(|d| match d.situacion {
            Situacion::YaCargado { descartado, .. } => descartado,
            _ => panic!("{d:?}"),
        })
        .collect();
    assert_eq!(descartados, [false, false, false, false, true, true]);
    // Cargado de nuevo y descartado eso: el primero sigue ahí.
    let todos = repetir(&carga(&filas));
    let segunda = mesa.crear(&todos, &mesa.ver(&todos)).unwrap();
    a.descartar_planilla("e", &segunda.planilla_id, HORA)
        .unwrap();
    let vista = mesa.ver(&carga(&filas));
    let Situacion::YaCargado { descartado, .. } = &vista.documentos[0].situacion else {
        panic!("{vista:?}");
    };
    assert!(!descartado);
}

/// Cinco mil filas en quinientos documentos.
fn grande() -> String {
    let fila = |i: usize| {
        let (rut, precio) = (["76123456-0", "77654321-7"][i / 10 % 2], i * 7 + 1);
        format!("D{};{rut};;Cosa inventada {i};2,5;;;{precio}\n", i / 10)
    };
    (0..5000).map(fila).collect()
}

/// Si algo falla al medio, no queda nada, y la clave no se gasta.
#[test]
fn una_falla_al_medio_no_deja_nada() {
    let (_dir, mesa) = mesa();
    let carga = carga(&grande());
    let vista = mesa.ver(&carga);
    let sql = "CREATE TRIGGER falla BEFORE INSERT ON planilla_borradores
         WHEN NEW.documento = 'D377' BEGIN SELECT RAISE(ABORT, 'a propósito'); END";
    mesa.almacen.con().execute_batch(sql).unwrap();
    let (huella, clave) = (vista.huella.unwrap(), mesa.clave());
    let crear = || {
        mesa.almacen
            .crear_de_planilla("e", carga.clone(), &huella, &clave, HORA)
    };
    assert!(matches!(crear(), Err(ErrorAlmacen::Interno(_))));
    assert_eq!(mesa.cuantos(), [0; 4]);
    mesa.almacen
        .con()
        .execute_batch("DROP TRIGGER falla")
        .unwrap();
    assert!(!crear().unwrap().repetido);
    assert_eq!(mesa.cuantos(), [500, 5000, 1, 500]);
}

/// Prueba 9. En la versión que se publica demora mucho menos; aquí va el mismo tope.
#[test]
fn quinientos_borradores_en_menos_de_dos_segundos() {
    let (_dir, mesa) = mesa();
    let texto = format!("{TITULOS}{}", grande());
    let medir = |que: &str, hecho: &dyn Fn()| {
        let inicio = Instant::now();
        hecho();
        let demora = inicio.elapsed();
        println!("{que}: {demora:?}");
        assert!(demora < Duration::from_secs(2), "{que}: {demora:?}");
    };
    let crear = |repetir: bool| {
        let pedido = Carga {
            repetir,
            ..carga_de(&texto)
        };
        mesa.crear(&pedido, &mesa.ver(&pedido)).unwrap();
    };
    medir("revisar", &|| drop(mesa.ver(&carga_de(&texto))));
    medir("revisar y crear", &|| crear(false));
    // Con ocho cargas iguales detrás.
    (0..8).for_each(|_| crear(true));
    medir("revisar y repetir", &|| crear(true));
    assert_eq!(mesa.cuantos()[0], 5000);
}

const HIJO: &str = "GETFACTURA_PRUEBA_PLANILLA";

/// Lo corre `matar_al_crear` en otro proceso: carga una vez y avisa antes y después.
#[test]
#[ignore = "lo usa matar_al_crear"]
fn hijo_que_carga() {
    let Ok(ruta) = std::env::var(HIJO) else {
        return;
    };
    let almacen = Almacen::abrir(Path::new(&ruta)).unwrap();
    let usuario = almacen.cuenta_local(HORA).unwrap().id;
    let mesa = Mesa {
        almacen,
        usuario,
        claves: 100.into(),
    };
    let carga = carga(&grande());
    let vista = mesa.ver(&carga);
    println!("\nempieza");
    mesa.crear(&carga, &vista).unwrap();
    println!("\ntermina");
    std::thread::sleep(Duration::from_secs(60));
}

/// Prueba 8, con SIGKILL: están todos o ninguno, y si no están se pueden crear.
#[test]
fn matar_al_crear() {
    let (_dir, ruta) = carpeta();
    drop(Mesa::nueva(abrir_normal(&ruta)));
    let limpia = std::fs::read(&ruta).unwrap();
    let correr = |espera: Option<Duration>| {
        for sufijo in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{sufijo}", ruta.display()));
        }
        std::fs::write(&ruta, &limpia).unwrap();
        let mut hijo = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--nocapture", "hijo_que_carga"])
            .env(HIJO, &ruta)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut dice = BufReader::new(hijo.stdout.take().unwrap()).lines();
        dice.find(|l| l.as_ref().unwrap() == "empieza")
            .unwrap()
            .unwrap();
        let inicio = Instant::now();
        match espera {
            Some(espera) => std::thread::sleep(espera),
            None => drop(dice.find(|l| l.as_ref().unwrap() == "termina").unwrap()),
        }
        let demora = inicio.elapsed();
        hijo.kill().unwrap();
        hijo.wait().unwrap();

        let almacen = Almacen::abrir(&ruta).unwrap();
        let usuario = almacen.cuenta_local(HORA).unwrap().id;
        let mesa = Mesa {
            almacen,
            usuario,
            claves: 200.into(),
        };
        let cuantos = mesa.cuantos();
        let todos = cuantos == [500, 5000, 1, 500];
        assert!(todos || cuantos == [0; 4], "{cuantos:?} a los {demora:?}");
        let vista = mesa.ver(&carga(&grande()));
        assert_eq!(vista.se_crean, if todos { 0 } else { 500 });
        (todos, demora)
    };
    let (todos, entera) = correr(None);
    assert!(todos);
    let cortes = 30;
    let quedaron: Vec<bool> = (0..cortes)
        .map(|i| correr(Some(entera * (i * 4 + 1) / (cortes * 3))).0)
        .collect();
    let con_todo = quedaron.iter().filter(|todos| **todos).count();
    println!("de {cortes} cortes en {entera:?}, {con_todo} con todos y el resto sin ninguno");
    assert!((1..quedaron.len()).contains(&con_todo), "{quedaron:?}");
}
