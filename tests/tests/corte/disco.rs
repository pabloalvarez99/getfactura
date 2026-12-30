//! Lo que habría en el disco si la luz se corta: solo es seguro lo asentado con `fsync`.
//! Lo demás puede estar, faltar o quedar a pedazos, y en cualquier orden.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

const SECTOR: usize = 512;

/// Números al azar que se pueden repetir con la misma semilla (xorshift).
pub struct Azar(pub u64);

impl Azar {
    pub fn hasta(&mut self, tope: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % tope.max(1)
    }
}

/// Compila `capa.c` en esa carpeta.
pub fn compilar_capa(carpeta: &Path) -> PathBuf {
    compilar(carpeta, "corte/capa.c")
}

pub fn compilar(carpeta: &Path, fuente: &str) -> PathBuf {
    let capa = carpeta.join("capa.so");
    let fuente = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(fuente);
    let salida = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .args(["-std=gnu11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .args(["-shared", "-fPIC", "-U_FORTIFY_SOURCE", "-o"])
        .arg(&capa)
        .arg(fuente)
        .arg("-ldl")
        .output()
        .expect("compilador de C");
    let error = String::from_utf8_lossy(&salida.stderr);
    assert!(salida.status.success(), "{error}");
    capa
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Que {
    Abre,
    Escribe,
    Trunca,
    Asienta,
    AsientaNombres,
    Renombra,
    Enlaza,
    Borra,
}

pub struct Paso {
    pub que: Que,
    archivo: u64,
    lugar: usize,
    datos: Vec<u8>,
    /// Hasta dónde llega en la bitácora.
    pub fin: u64,
}

impl Paso {
    fn texto(&self) -> String {
        String::from_utf8(self.datos.clone()).expect("nombre")
    }
}

pub fn leer_bitacora(bitacora: &[u8]) -> Vec<Paso> {
    let mut pasos = vec![];
    let mut resto = bitacora;
    while !resto.is_empty() {
        let numero = |i: usize| {
            let ocho = resto[i * 8..][..8].try_into().expect("ocho bytes");
            u64::from_le_bytes(ocho)
        };
        let que = match numero(0) as u8 {
            b'A' => Que::Abre,
            b'E' => Que::Escribe,
            b'T' => Que::Trunca,
            b'S' => Que::Asienta,
            b'D' => Que::AsientaNombres,
            b'R' => Que::Renombra,
            b'L' => Que::Enlaza,
            b'B' => Que::Borra,
            otro => panic!("bitácora dañada: {otro}"),
        };
        let (archivo, lugar, largo) = (numero(1), numero(2) as usize, numero(3) as usize);
        let datos = resto[32..][..largo].to_vec();
        resto = &resto[32 + largo..];
        let fin = (bitacora.len() - resto.len()) as u64;
        pasos.push(Paso {
            que,
            archivo,
            lugar,
            datos,
            fin,
        });
    }
    pasos
}

#[derive(Clone)]
enum Cambio {
    Escribe(usize, Vec<u8>),
    Trunca(usize),
}

impl Cambio {
    fn aplicar(&self, archivo: &mut Vec<u8>) {
        match self {
            Cambio::Trunca(largo) => archivo.resize(*largo, 0),
            Cambio::Escribe(lugar, datos) => {
                let fin = lugar + datos.len();
                if archivo.len() < fin {
                    archivo.resize(fin, 0);
                }
                archivo[*lugar..fin].copy_from_slice(datos);
            }
        }
    }
}

#[derive(Default)]
struct Archivo {
    asentado: Vec<u8>,
    en_el_aire: Vec<Cambio>,
}

#[derive(Clone)]
enum Nombre {
    Pone(String, usize),
    Renombra(String, String),
    Borra(String),
}

type Nombres = BTreeMap<String, usize>;

impl Nombre {
    fn aplicar(&self, nombres: &mut Nombres) {
        match self {
            Nombre::Pone(nombre, archivo) => {
                nombres.insert(nombre.clone(), *archivo);
            }
            Nombre::Renombra(de, a) => {
                let archivo = nombres.remove(de).expect("renombra algo que no está");
                nombres.insert(a.clone(), archivo);
            }
            Nombre::Borra(nombre) => {
                nombres.remove(nombre).expect("borra algo que no está");
            }
        }
    }
}

/// Qué pasa con lo que no se alcanzó a asentar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Perdida {
    Todo,
    /// Cada sector por su cuenta; los nombres, hasta cualquiera de ellos.
    Pedazos,
    /// Todo alcanzó a llegar menos un sector: es lo que más cuesta notar.
    UnSector,
    Nada,
}

impl Perdida {
    pub fn alguna(azar: &mut Azar) -> Perdida {
        [Perdida::Todo, Perdida::Pedazos, Perdida::UnSector][azar.hasta(3)]
    }
}

#[derive(Default)]
pub struct Disco {
    archivos: Vec<Archivo>,
    por_numero: HashMap<u64, usize>,
    nombres: Nombres,
    nombres_asentados: Nombres,
    nombres_en_el_aire: Vec<Nombre>,
}

impl Disco {
    /// Con esos archivos ya asentados.
    pub fn con(archivos: &BTreeMap<String, Vec<u8>>) -> Disco {
        let mut disco = Disco::default();
        for (nombre, bytes) in archivos {
            disco.nombres.insert(nombre.clone(), disco.archivos.len());
            disco.archivos.push(Archivo {
                asentado: bytes.clone(),
                en_el_aire: vec![],
            });
        }
        disco.nombres_asentados = disco.nombres.clone();
        disco
    }

    pub fn aplicar(&mut self, paso: &Paso) {
        match paso.que {
            Que::Abre => {
                let nombre = paso.texto();
                let archivo = match self.nombres.get(&nombre) {
                    Some(archivo) => *archivo,
                    None => {
                        self.archivos.push(Archivo::default());
                        let nuevo = self.archivos.len() - 1;
                        self.nombrar(Nombre::Pone(nombre, nuevo));
                        nuevo
                    }
                };
                // El sistema puede repetir el número de un archivo borrado.
                self.por_numero.insert(paso.archivo, archivo);
            }
            Que::Escribe => {
                let cambio = Cambio::Escribe(paso.lugar, paso.datos.clone());
                self.archivo(paso).en_el_aire.push(cambio);
            }
            Que::Trunca => {
                let cambio = Cambio::Trunca(paso.lugar);
                self.archivo(paso).en_el_aire.push(cambio);
            }
            Que::Asienta => {
                let archivo = self.archivo(paso);
                for cambio in std::mem::take(&mut archivo.en_el_aire) {
                    cambio.aplicar(&mut archivo.asentado);
                }
            }
            Que::AsientaNombres => {
                self.nombres_asentados = self.nombres.clone();
                self.nombres_en_el_aire.clear();
            }
            Que::Renombra => {
                let texto = paso.texto();
                let (de, a) = texto.split_once('/').expect("dos nombres");
                self.nombrar(Nombre::Renombra(de.into(), a.into()));
            }
            Que::Enlaza => {
                let texto = paso.texto();
                let (de, a) = texto.split_once('/').expect("dos nombres");
                let archivo = self.nombres[de];
                self.nombrar(Nombre::Pone(a.into(), archivo));
            }
            Que::Borra => self.nombrar(Nombre::Borra(paso.texto())),
        }
    }

    fn archivo(&mut self, paso: &Paso) -> &mut Archivo {
        &mut self.archivos[self.por_numero[&paso.archivo]]
    }

    fn nombrar(&mut self, cambio: Nombre) {
        cambio.aplicar(&mut self.nombres);
        self.nombres_en_el_aire.push(cambio);
    }

    /// Si ese archivo tiene cambios sin asentar.
    pub fn en_el_aire(&self, nombre: &str) -> bool {
        let archivo = self.nombres.get(nombre);
        archivo.is_some_and(|a| !self.archivos[*a].en_el_aire.is_empty())
    }

    /// Lo que puede dejar un corte si cada nombre sin asentar llega o no por su cuenta: todas las
    /// combinaciones. El contenido de los archivos llega entero.
    pub fn con_los_nombres_sueltos(&self) -> Vec<BTreeMap<String, Vec<u8>>> {
        let cambios = &self.nombres_en_el_aire;
        assert!(cambios.len() <= 12, "demasiados nombres sin asentar");
        (0..1u32 << cambios.len())
            .map(|cuales| {
                let mut nombres = self.nombres_asentados.clone();
                let llegan = cambios.iter().enumerate();
                for (_, cambio) in llegan.filter(|(i, _)| cuales >> i & 1 == 1) {
                    match cambio {
                        // Lo que cambiaba de nombre o se borraba no alcanzó a estar.
                        Nombre::Renombra(nombre, _) | Nombre::Borra(nombre)
                            if !nombres.contains_key(nombre) => {}
                        cambio => cambio.aplicar(&mut nombres),
                    }
                }
                let entero = |archivo: usize| {
                    let archivo = &self.archivos[archivo];
                    let mut datos = archivo.asentado.clone();
                    archivo
                        .en_el_aire
                        .iter()
                        .for_each(|c| c.aplicar(&mut datos));
                    datos
                };
                let archivos = nombres.into_iter();
                archivos.map(|(nombre, a)| (nombre, entero(a))).collect()
            })
            .collect()
    }

    /// Los archivos como los deja un corte en este momento.
    pub fn cortar(&self, perdida: Perdida, azar: &mut Azar) -> BTreeMap<String, Vec<u8>> {
        let mut nombres = self.nombres_asentados.clone();
        let quedan = match perdida {
            Perdida::Todo => 0,
            Perdida::Pedazos => azar.hasta(self.nombres_en_el_aire.len() + 1),
            Perdida::UnSector | Perdida::Nada => self.nombres_en_el_aire.len(),
        };
        for cambio in &self.nombres_en_el_aire[..quedan] {
            cambio.aplicar(&mut nombres);
        }
        // Cuál escritura pierde un sector, contando las de los archivos que quedan.
        let sin_asentar = |archivo: &usize| self.archivos[*archivo].en_el_aire.len();
        let mut faltan = azar.hasta(nombres.values().map(sin_asentar).sum());
        let mut armar = |archivo: usize| {
            let Archivo {
                asentado,
                en_el_aire,
            } = &self.archivos[archivo];
            let mut datos = asentado.clone();
            for cambio in en_el_aire {
                let le_toca = perdida == Perdida::UnSector && faltan == 0;
                faltan = faltan.wrapping_sub(1);
                match (perdida, cambio) {
                    (Perdida::Todo, _) => {}
                    (Perdida::UnSector, Cambio::Escribe(lugar, bytes)) if le_toca => {
                        let desde = azar.hasta(bytes.len().div_ceil(SECTOR)) * SECTOR;
                        let hasta = (desde + SECTOR).min(bytes.len());
                        // El largo del archivo sí llegó: el hueco se lee como ceros.
                        datos.resize(datos.len().max(lugar + bytes.len()), 0);
                        datos[*lugar..lugar + desde].copy_from_slice(&bytes[..desde]);
                        datos[lugar + hasta..lugar + bytes.len()].copy_from_slice(&bytes[hasta..]);
                    }
                    (Perdida::UnSector | Perdida::Nada, _) => cambio.aplicar(&mut datos),
                    (Perdida::Pedazos, Cambio::Trunca(_)) => {
                        if azar.hasta(2) == 0 {
                            cambio.aplicar(&mut datos);
                        }
                    }
                    (Perdida::Pedazos, Cambio::Escribe(lugar, bytes)) => {
                        let mut desde = 0;
                        while desde < bytes.len() {
                            let hasta =
                                (SECTOR - (lugar + desde) % SECTOR + desde).min(bytes.len());
                            if azar.hasta(2) == 0 {
                                Cambio::Escribe(lugar + desde, bytes[desde..hasta].to_vec())
                                    .aplicar(&mut datos);
                            }
                            desde = hasta;
                        }
                    }
                }
            }
            datos
        };
        nombres
            .into_iter()
            .map(|(nombre, archivo)| (nombre, armar(archivo)))
            .collect()
    }
}
