//! Todas las secuencias cortas de emitir, copiar, volver, recuperar, reanudar y cortar. Un corte
//! deja el `-wal` al lado, y volver a una copia escribe encima sin quitarlo, como `cp`. En ninguna
//! se entrega dos veces un folio, ni queda uno sin explicar.
//!
//! `GETFACTURA_MODELO` dice de cuántos pasos. Por omisión, pocos.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use getfactura_fiscal::Tipo::{self, Boleta, Factura};
use rusqlite::Connection;

use super::*;
use crate::ErrorAlmacen;
use crate::pruebas_comun::*;
use crate::testigo::Paso;
use crate::testigo::pruebas::{Foto, fallando, poner_foto, sacar_foto};

/// Lo que se le hace a la base. Cada cosa la abre y la cierra, como un programa que se corta.
#[derive(Debug, Clone, Copy)]
enum Accion {
    Emitir(Tipo),
    /// La recibió, y el programa se mata sin cerrar.
    EmitirYMatar(Tipo),
    EmitirYCortar(Paso),
    /// Guarda una copia de la carpeta, a mano.
    Copiar,
    /// Pone encima solo la base de esa copia, en el mismo archivo. El `-wal` que haya se queda.
    Volver,
    /// Lo mismo con la carpeta entera: la base y el testigo.
    VolverTodo,
    Respaldar,
    Recuperar,
    /// La persona dice el último folio que recibió, o el mínimo que le piden.
    Reanudar,
    ReanudarYCortar,
}
use Accion::*;

const ACCIONES: [Accion; 15] = [
    Emitir(Boleta),
    Emitir(Factura),
    EmitirYMatar(Boleta),
    EmitirYMatar(Factura),
    EmitirYCortar(Paso::Preparar),
    EmitirYCortar(Paso::Confirmar),
    EmitirYCortar(Paso::Terminar),
    EmitirYCortar(Paso::Entregar),
    Copiar,
    Volver,
    VolverTodo,
    Respaldar,
    Recuperar,
    Reanudar,
    ReanudarYCortar,
];

/// Todo lo que hay en un momento, para volver a él y probar otra cosa.
#[derive(Clone)]
struct Momento {
    base: Vec<u8>,
    /// El que quedó de un corte.
    wal: Option<Vec<u8>>,
    testigo: Foto,
    copia: Option<Copia>,
    respaldo: Option<Vec<u8>>,
    /// Lo que alguien recibió: tipo, folio y clave.
    entregados: Vec<(Tipo, u32, String)>,
    /// La clave de lo que se pidió y no llegó: se pide de nuevo con la misma.
    pendiente: Option<String>,
    /// La base puede ser una mezcla: hasta que el almacén la acepte, no se le pide que calce.
    mezclada: bool,
    claves: u32,
}

#[derive(Clone)]
struct Copia {
    base: Vec<u8>,
    wal: Option<Vec<u8>>,
    testigo: Foto,
    mezclada: bool,
}

struct Modelo {
    ruta: PathBuf,
    respaldo: PathBuf,
    /// Los momentos ya probados, y con cuántos pasos por delante.
    vistos: HashMap<String, usize>,
    probados: usize,
}

fn corte() -> Result<(), ErrorAlmacen> {
    Err(ErrorAlmacen::Interno("corte".into()))
}

impl Modelo {
    fn poner(&self, m: &Momento) {
        fs::write(&self.ruta, &m.base).unwrap();
        let _ = fs::remove_file(self.al_lado("-shm"));
        match &m.wal {
            Some(wal) => fs::write(self.al_lado("-wal"), wal).unwrap(),
            None => drop(fs::remove_file(self.al_lado("-wal"))),
        }
        poner_foto(&self.ruta, &m.testigo);
    }

    fn al_lado(&self, sufijo: &str) -> PathBuf {
        PathBuf::from(format!("{}{sufijo}", self.ruta.display()))
    }

    fn leer(&self, m: &mut Momento) {
        m.base = fs::read(&self.ruta).unwrap();
        m.wal = fs::read(self.al_lado("-wal")).ok();
        m.testigo = sacar_foto(&self.ruta).unwrap();
    }

    /// `None` si dice que está dañada: solo puede pasar si es una mezcla.
    fn abrir(&self, m: &Momento) -> Option<Almacen> {
        let llavero = crate::ArchivoDeLlave::junto_a(&self.ruta).unwrap();
        match Almacen::abrir_prueba(&self.ruta, Box::new(llavero)) {
            Ok(almacen) => Some(almacen),
            Err(error) => {
                assert!(m.mezclada && danada(&error), "{error:?}");
                None
            }
        }
    }

    /// `false` si aquí no tiene sentido.
    fn hacer(&self, m: &mut Momento, accion: Accion) -> bool {
        self.poner(m);
        match accion {
            Emitir(_) | EmitirYMatar(_) | EmitirYCortar(_) => {
                let Some(almacen) = self.abrir(m) else {
                    return false;
                };
                if almacen.pausa().unwrap().is_some() {
                    return false;
                }
                let tipo = match accion {
                    Emitir(tipo) | EmitirYMatar(tipo) => tipo,
                    _ => Boleta,
                };
                // La clave dice el tipo: lo pendiente se repite tal cual.
                let clave = match &m.pendiente {
                    Some(clave) if tipo == Boleta => clave.clone(),
                    _ => {
                        m.claves += 1;
                        m.claves.to_string()
                    }
                };
                let emitir = || almacen.emitir("e", &emision(&clave, tipo), AHORA);
                let hecho = match accion {
                    EmitirYCortar(paso) => fallando(paso, corte, emitir),
                    _ => Ok(emitir().unwrap()),
                };
                match hecho {
                    Ok(hecho) => {
                        if m.pendiente.as_ref() == Some(&clave) {
                            m.pendiente = None;
                        }
                        m.entregados.push((tipo, hecho.valor.folio, clave));
                    }
                    Err(_) => m.pendiente = Some(clave),
                }
                m.mezclada = false;
                if !matches!(accion, Emitir(_)) {
                    // Como quedó en el disco antes de cerrar.
                    self.leer(m);
                    return true;
                }
            }
            Copiar => {
                m.copia = Some(Copia {
                    base: m.base.clone(),
                    wal: m.wal.clone(),
                    testigo: m.testigo.clone(),
                    mezclada: m.mezclada,
                });
                return true;
            }
            Volver | VolverTodo => {
                let Some(copia) = &m.copia else {
                    return false;
                };
                m.mezclada = copia.mezclada
                    || m.wal.is_some() && (&m.base, &m.wal) != (&copia.base, &copia.wal);
                m.base.clone_from(&copia.base);
                if let VolverTodo = accion {
                    if copia.wal.is_some() {
                        m.wal.clone_from(&copia.wal);
                        m.mezclada = copia.mezclada;
                    }
                    m.testigo = copia.testigo.encima_de(&m.testigo);
                }
                return true;
            }
            Respaldar => {
                let _ = fs::remove_file(&self.respaldo);
                if let Err(error) = Almacen::respaldar_archivo(&self.ruta, &self.respaldo) {
                    assert!(m.mezclada, "{error:?}");
                    return false;
                }
                if m.mezclada {
                    return false;
                }
                m.respaldo = Some(fs::read(&self.respaldo).unwrap());
            }
            Recuperar => {
                let Some(respaldo) = &m.respaldo else {
                    return false;
                };
                fs::write(&self.respaldo, respaldo).unwrap();
                let ahora = AHORA.unix_timestamp();
                let hecho = Almacen::restaurar_prueba(&self.respaldo, &self.ruta, ahora);
                fs::remove_file(hecho.unwrap().anterior.unwrap()).unwrap();
                m.mezclada = false;
                assert!(abrir(&self.ruta).pausa().unwrap().is_some());
            }
            Reanudar | ReanudarYCortar => {
                let Some(almacen) = self.abrir(m) else {
                    return false;
                };
                let Some(pausa) = almacen.pausa().unwrap() else {
                    return false;
                };
                let usados: Vec<UltimoFolio> = [Boleta, Factura]
                    .into_iter()
                    .map(|tipo| {
                        let suyos = m.entregados.iter().filter(|e| e.0 == tipo);
                        let recibido = suyos.map(|e| e.1).max().unwrap_or(0);
                        let sabido = pausa.conocidos.iter().find(|c| c.ultimo.tipo == tipo);
                        UltimoFolio {
                            rut: "76123456-0".into(),
                            tipo,
                            folio: recibido.max(sabido.map_or(0, |c| c.ultimo.folio)),
                        }
                    })
                    .collect();
                if let ReanudarYCortar = accion {
                    let hecho =
                        fallando(Paso::Terminar, corte, || almacen.reanudar(&usados, AHORA));
                    if danada(&hecho.unwrap_err()) {
                        assert!(m.mezclada);
                        return false;
                    }
                    self.leer(m);
                    return true;
                }
                if let Err(error) = almacen.reanudar(&usados, AHORA) {
                    assert!(m.mezclada && danada(&error), "{error:?}");
                    return false;
                }
            }
        }
        self.leer(m);
        true
    }

    fn revisar(&self, m: &Momento, hecho: &[Accion]) {
        for (i, (tipo, folio, clave)) in m.entregados.iter().enumerate() {
            for (otro_tipo, otro, otra) in &m.entregados[..i] {
                assert!(
                    (tipo, folio) != (otro_tipo, otro) || clave == otra,
                    "la {tipo:?} {folio} salió dos veces: {hecho:?}"
                );
            }
        }
        if m.mezclada {
            return;
        }
        // En esta base, cada folio tomado está en un documento o anotado como perdido.
        let con = self.mirar(&m.base, m.wal.as_ref());
        for tipo in [Boleta, Factura] {
            let siguiente: u32 = con
                .query_row(
                    "SELECT siguiente FROM cafs WHERE tipo = ?1",
                    [tipo.codigo()],
                    |f| f.get(0),
                )
                .unwrap();
            let todos = "SELECT folio, folio FROM documentos WHERE tipo = ?1
                 UNION ALL SELECT desde, hasta FROM folios_perdidos WHERE tipo = ?1 ORDER BY 1";
            let mut espera = 1;
            for tramo in con
                .prepare(todos)
                .unwrap()
                .query_map([tipo.codigo()], |f| Ok((f.get(0)?, f.get(1)?)))
                .unwrap()
            {
                let (desde, hasta): (u32, u32) = tramo.unwrap();
                assert_eq!(desde, espera, "{tipo:?} {hecho:?}");
                espera = hasta + 1;
            }
            assert_eq!(siguiente, espera, "{tipo:?} {hecho:?}");
        }
    }

    /// Una copia aparte, para no tocar la de verdad.
    fn mirar(&self, base: &[u8], wal: Option<&Vec<u8>>) -> Connection {
        let archivo = self.respaldo.with_extension("mira");
        let suyo = |sufijo| format!("{}{sufijo}", archivo.display());
        let _ = fs::remove_file(suyo("-shm"));
        let _ = fs::remove_file(suyo("-wal"));
        fs::write(&archivo, base).unwrap();
        if let Some(wal) = wal {
            fs::write(suyo("-wal"), wal).unwrap();
        }
        Connection::open(&archivo).unwrap()
    }

    /// Dos momentos con el mismo resumen siguen igual.
    fn resumen(&self, m: &Momento) -> String {
        let mut marcas = Vec::new();
        let mut marca = |marca| {
            marcas.iter().position(|m| *m == marca).unwrap_or_else(|| {
                marcas.push(marca);
                marcas.len() - 1
            })
        };
        let mut texto = m.testigo.resumen(&mut marca);
        let copia = m.copia.as_ref();
        if let Some(copia) = copia {
            texto += &format!(
                " / {}",
                copia.testigo.encima_de(&m.testigo).resumen(&mut marca)
            );
        }
        // La base sin el `-wal` también cuenta: es lo que queda al volver.
        for (base, wal) in [
            (Some(&m.base), m.wal.as_ref()),
            (Some(&m.base), None),
            (copia.map(|c| &c.base), copia.and_then(|c| c.wal.as_ref())),
            (copia.map(|c| &c.base), m.wal.as_ref()),
            (m.respaldo.as_ref(), None),
        ] {
            let Some(base) = base else {
                texto += " | nada";
                continue;
            };
            let con = self.mirar(base, wal);
            let sano = con.query_row("PRAGMA integrity_check", [], |f| f.get::<_, String>(0));
            let leido = con.query_row(
                "SELECT marca, pausa, (SELECT group_concat(tipo || ':' || siguiente) FROM cafs),
                     (SELECT group_concat(tipo || ':' || folio) FROM documentos),
                     (SELECT group_concat(tipo || ':' || hasta) FROM folios_perdidos)
                 FROM base",
                [],
                |f| {
                    let suya: [u8; 16] = f.get(0)?;
                    let datos: [Option<String>; 3] = [f.get(2)?, f.get(3)?, f.get(4)?];
                    Ok((suya, f.get::<_, bool>(1)?, datos))
                },
            );
            // Qué claves tiene, por si se repite la que quedó pendiente.
            let pendiente = con.query_row(
                "SELECT EXISTS (SELECT 1 FROM documentos WHERE clave = ?1)",
                [&m.pendiente],
                |f| f.get::<_, bool>(0),
            );
            texto += &match leido {
                Ok((suya, pausa, datos)) => format!(
                    " | {} {pausa} {datos:?} {:?} {}",
                    marca(suya),
                    pendiente.ok(),
                    sano.is_ok_and(|s| s == "ok")
                ),
                Err(_) => " | rota".into(),
            };
        }
        let entregados: Vec<_> = m.entregados.iter().map(|e| (e.0, e.1)).collect();
        texto + &format!(" | {entregados:?} {} {}", m.pendiente.is_some(), m.mezclada)
    }

    fn seguir(&mut self, m: &Momento, hecho: &mut Vec<Accion>, quedan: usize) {
        if quedan == 0 {
            return;
        }
        for accion in ACCIONES {
            let mut nuevo = m.clone();
            hecho.push(accion);
            if self.hacer(&mut nuevo, accion) {
                self.probados += 1;
                self.revisar(&nuevo, hecho);
                let resumen = self.resumen(&nuevo);
                if self
                    .vistos
                    .get(&resumen)
                    .is_none_or(|visto| *visto < quedan)
                {
                    self.vistos.insert(resumen, quedan);
                    self.seguir(&nuevo, hecho, quedan - 1);
                }
            }
            hecho.pop();
        }
    }
}

fn danada(error: &ErrorAlmacen) -> bool {
    error.to_string().contains("dañad")
}

fn comienzo(ruta: &Path, documentos: u32) -> Momento {
    llenar(ruta, documentos + 100, documentos, 100);
    Momento {
        base: fs::read(ruta).unwrap(),
        wal: None,
        testigo: sacar_foto(ruta).unwrap(),
        copia: None,
        respaldo: None,
        entregados: Vec::new(),
        pendiente: None,
        mezclada: false,
        claves: 0,
    }
}

/// Desde el estado al que llevan `antes`, todo lo que se puede hacer en unos pasos.
/// `documentos` es cuántos de cada tipo hay de antes: con pocos, todo cabe en las mismas páginas, y
/// un `-wal` ajeno trae la base entera.
fn recorrer(documentos: u32, antes: &[Accion]) {
    let pasos = std::env::var("GETFACTURA_MODELO").map_or(2, |n| n.parse().unwrap());
    let (dir, ruta) = carpeta();
    let mut inicio = comienzo(&ruta, documentos);
    let mut modelo = Modelo {
        respaldo: dir.path().join("r.respaldo"),
        ruta,
        vistos: HashMap::new(),
        probados: 0,
    };
    for accion in antes {
        assert!(modelo.hacer(&mut inicio, *accion), "{accion:?}");
    }
    modelo.revisar(&inicio, antes);
    modelo.seguir(&inicio, &mut antes.to_vec(), pasos);
    println!("{antes:?} y {pasos} pasos: {} probados", modelo.probados);
    assert!(modelo.probados > 30);
}

#[test]
fn ninguna_secuencia_corta_repite_desde_una_base_nueva() {
    recorrer(0, &[]);
}

#[test]
fn ninguna_secuencia_corta_repite_con_una_copia_vieja() {
    recorrer(0, &[Emitir(Boleta), Copiar, Emitir(Factura)]);
}

#[test]
fn ninguna_secuencia_corta_repite_con_una_copia_vieja_y_un_wal() {
    recorrer(300, &[Copiar, Emitir(Factura), EmitirYMatar(Boleta)]);
}

#[test]
fn ninguna_secuencia_corta_repite_tras_recuperar() {
    recorrer(0, &[Respaldar, Emitir(Factura), Recuperar, Copiar]);
}
