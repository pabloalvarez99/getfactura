//! El testigo: un archivo aparte que dice por dónde iban los folios. Con él se nota si la base es
//! una copia vieja o de otro lugar, y entonces no se emite. Contrato fiscal, sección 4.

use std::fs::{self, File, Metadata};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use getfactura_fiscal::Tipo;
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::ErrorAlmacen;
use crate::archivo::{
    al_azar, borrar, con_sufijo, crear_archivo, crear_carpeta, sincronizar_carpeta,
};
use crate::folios::leer_tipo;

pub(crate) const TESTIGO: &str = ".testigo";
const TITULO: &str = "getfactura testigo 1";

type Marca = [u8; 16];

/// El último folio que se sabe usado de un tipo, para un RUT.
#[derive(Debug, Clone, PartialEq)]
pub struct UltimoFolio {
    pub rut: String,
    pub tipo: Tipo,
    pub folio: u32,
}

/// Cuál es el archivo del testigo. Se escribe siempre en uno nuevo: si le copian uno viejo encima,
/// lo de adentro ya no calza.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Propio {
    inodo: u64,
    /// Nanosegundos desde 1970, donde el disco lo dice.
    creado: Option<u128>,
}

#[derive(Debug, Clone, PartialEq)]
struct Testigo {
    /// Este mismo archivo.
    propio: Propio,
    /// El número de la base.
    numero: Marca,
    /// La marca vigente.
    marca: Marca,
    /// La que se está por confirmar.
    prepara: Option<Marca>,
    /// Lo que se confirma es la salida de un documento: no toma folio.
    envio: bool,
    /// Qué archivo es la base: su inodo, sin el número de disco.
    archivo: u64,
    /// Huella del equipo, donde se puede saber.
    equipo: Option<[u8; 32]>,
    folios: Vec<UltimoFolio>,
}

/// Lo que dice el testigo de una base, según la tabla del contrato.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Situacion {
    Sigue,
    /// La base confirmó y falta escribir «listo». Un envío no deja ningún documento sin mostrar.
    PorTerminar {
        envio: bool,
    },
    Pausa(Motivo),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Motivo {
    /// Se recuperó un respaldo.
    Respaldo,
    /// No hay testigo o no se lee.
    SinTestigo,
    OtroEquipo,
    OtroArchivo,
    BaseVieja,
    /// La llave maestra falta o no abre lo de esta base.
    SinLlave,
}

impl Motivo {
    /// Si la base puede no saber lo que pasó en otra. Sin la llave es la misma de siempre.
    pub(crate) fn es_copia(self) -> bool {
        self != Motivo::SinLlave
    }

    /// Lo que queda anotado en `folios_perdidos`.
    pub(crate) fn como_texto(self) -> &'static str {
        match self {
            Motivo::Respaldo => "respaldo",
            Motivo::SinTestigo => "sin_testigo",
            Motivo::OtroEquipo => "otro_equipo",
            Motivo::OtroArchivo => "otro_archivo",
            Motivo::BaseVieja => "base_vieja",
            Motivo::SinLlave => "sin_llave",
        }
    }
}

struct Base {
    numero: Marca,
    marca: Marca,
    pausa: bool,
    /// Los que dice la base, y los que dicen sus documentos. Son los mismos si está sana.
    folios: Vec<UltimoFolio>,
    en_documentos: Vec<UltimoFolio>,
}

fn leer_base(con: &Connection) -> Result<Base, ErrorAlmacen> {
    let folios = folios_de(con, EN_RANGOS)?;
    let en_documentos = folios_de(con, EN_DOCUMENTOS)?;
    Ok(
        con.query_row("SELECT numero, marca, pausa FROM base", [], |f| {
            Ok(Base {
                numero: f.get(0)?,
                marca: f.get(1)?,
                pausa: f.get(2)?,
                folios,
                en_documentos,
            })
        })?,
    )
}

/// La base recién hecha queda conocida. `nueva` es el archivo que va a ser `ruta`. Si había un
/// testigo con folios, no se toca: son de una base que ya no está, y la nueva parte en pausa.
/// También si quedó la llave: con ella hubo documentos, o pudo haber.
pub(crate) fn empezar(
    con: &Connection,
    nueva: &Path,
    ruta: &Path,
    quedo_la_llave: bool,
) -> Result<(), ErrorAlmacen> {
    match leer(ruta) {
        _ if quedo_la_llave => return Ok(()),
        Leido::Falta => {}
        Leido::Esta { testigo, .. } if testigo.folios.is_empty() => {}
        _ => return Ok(()),
    }
    escribir(ruta, &testigo_de(con, nueva, None)?)
}

pub(crate) fn mirar(con: &Connection, ruta: &Path) -> Result<Situacion, ErrorAlmacen> {
    let base = leer_base(con)?;
    if base.pausa {
        return Ok(Situacion::Pausa(Motivo::Respaldo));
    }
    let Leido::Esta { testigo, propio } = leer(ruta) else {
        return Ok(Situacion::Pausa(Motivo::SinTestigo));
    };
    let aqui = Aqui {
        propio,
        archivo: inodo(ruta)?,
        equipo: equipo(),
    };
    Ok(comparar(&testigo, &base, aqui))
}

/// Dónde están de verdad la base y el testigo.
#[derive(Clone, Copy)]
struct Aqui {
    propio: Propio,
    archivo: u64,
    equipo: Option<[u8; 32]>,
}

fn comparar(testigo: &Testigo, base: &Base, aqui: Aqui) -> Situacion {
    let calzan = testigo.folios == base.folios;
    if testigo.equipo != aqui.equipo {
        Situacion::Pausa(Motivo::OtroEquipo)
    } else if testigo.archivo != aqui.archivo || testigo.propio != aqui.propio {
        Situacion::Pausa(Motivo::OtroArchivo)
    } else if testigo.numero != base.numero || base.folios != base.en_documentos {
        Situacion::Pausa(Motivo::BaseVieja)
    } else if testigo.marca == base.marca && testigo.prepara.is_none() && calzan {
        Situacion::Sigue
    } else if testigo.marca == base.marca
        && testigo.prepara.is_some()
        && if testigo.envio {
            calzan
        } else {
            falta_solo_uno(&testigo.folios, &base.folios)
        }
    {
        // Se cortó antes de confirmar: ese folio sigue libre, o el documento no salió.
        Situacion::Sigue
    } else if testigo.prepara == Some(base.marca) && calzan {
        Situacion::PorTerminar {
            envio: testigo.envio,
        }
    } else {
        Situacion::Pausa(Motivo::BaseVieja)
    }
}

/// Si a la base le falta justo el folio que se estaba por confirmar, y nada más.
fn falta_solo_uno(testigo: &[UltimoFolio], base: &[UltimoFolio]) -> bool {
    let en_base = |uno: &UltimoFolio| {
        let suyo = base
            .iter()
            .find(|otro| (&otro.rut, otro.tipo) == (&uno.rut, uno.tipo));
        suyo.map_or(0, |otro| otro.folio)
    };
    let distintos: Vec<_> = testigo
        .iter()
        .filter(|uno| en_base(uno) != uno.folio)
        .collect();
    let nuevos = testigo.iter().filter(|uno| en_base(uno) == 0).count();
    // Tampoco sobra ninguno en la base.
    base.len() + nuevos == testigo.len()
        && matches!(distintos[..], [uno] if en_base(uno) + 1 == uno.folio)
}

/// Antes de confirmar: «preparando A → B». `con` ya ve lo que se va a confirmar.
pub(crate) fn preparar(con: &Connection, ruta: &Path, antes: Marca) -> Result<(), ErrorAlmacen> {
    escribir_antes(con, ruta, antes, false)
}

/// Lo mismo antes de que salga un documento, que no toma folio.
pub(crate) fn preparar_envio(
    con: &Connection,
    ruta: &Path,
    antes: Marca,
) -> Result<(), ErrorAlmacen> {
    escribir_antes(con, ruta, antes, true)
}

fn escribir_antes(
    con: &Connection,
    ruta: &Path,
    antes: Marca,
    envio: bool,
) -> Result<(), ErrorAlmacen> {
    paso(Paso::Preparar)?;
    let testigo = Testigo {
        envio,
        ..testigo_de(con, ruta, Some(antes))?
    };
    escribir(ruta, &testigo).map_err(|error| match error {
        // El disco lleno o que no responde ya se explica solo.
        ErrorAlmacen::Interno(detalle) => ErrorAlmacen::TestigoNoSeEscribe(detalle),
        otro => otro,
    })?;
    paso(Paso::Confirmar)
}

/// Después de confirmar: «listo B».
pub(crate) fn terminar(con: &Connection, ruta: &Path) -> Result<(), ErrorAlmacen> {
    paso(Paso::Terminar)?;
    escribir(ruta, &testigo_de(con, ruta, None)?)?;
    paso(Paso::Entregar)
}

/// Escribe «listo» si era lo único que faltaba.
pub(crate) fn completar(con: &Connection, ruta: &Path) -> Result<(), ErrorAlmacen> {
    match mirar(con, ruta)? {
        Situacion::PorTerminar { .. } => terminar(con, ruta),
        _ => Ok(()),
    }
}

/// Como está la base que ve `con`. Con `antes`, falta confirmarla.
fn testigo_de(
    con: &Connection,
    archivo: &Path,
    antes: Option<Marca>,
) -> Result<Testigo, ErrorAlmacen> {
    let base = leer_base(con)?;
    Ok(Testigo {
        // Lo pone `escribir`.
        propio: Propio {
            inodo: 0,
            creado: None,
        },
        numero: base.numero,
        marca: antes.unwrap_or(base.marca),
        prepara: antes.map(|_| base.marca),
        envio: false,
        archivo: inodo(archivo)?,
        equipo: equipo(),
        folios: base.folios,
    })
}

const EN_RANGOS: &str =
    "SELECT rut, tipo, siguiente - 1 AS folio FROM cafs WHERE siguiente > desde";

const EN_DOCUMENTOS: &str = "SELECT rut, tipo, (SELECT max(folio) FROM documentos
         WHERE rut_emisor = c.rut AND tipo = c.tipo) AS folio
     FROM (SELECT DISTINCT rut, tipo FROM cafs) c";

/// Lo que la base sabe usado o saltado, por RUT y tipo. `usados` es de dónde salen los usados.
fn folios_de(con: &Connection, usados: &str) -> Result<Vec<UltimoFolio>, ErrorAlmacen> {
    let filas: Vec<(String, u32, u32)> = con
        .prepare(&format!(
            "SELECT rut, tipo, max(folio) FROM ({usados}
                 UNION ALL SELECT rut, tipo, hasta FROM folios_perdidos)
             WHERE folio IS NOT NULL GROUP BY rut, tipo ORDER BY rut, tipo"
        ))?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<Result<_, _>>()?;
    filas
        .into_iter()
        .map(|(rut, tipo, folio)| {
            Ok(UltimoFolio {
                rut,
                tipo: leer_tipo(tipo)?,
                folio,
            })
        })
        .collect()
}

/// El mayor de cada RUT y tipo entre lo que sabe la base y lo que dice el testigo, sea de quien sea.
pub(crate) fn conocidos(con: &Connection, ruta: &Path) -> Result<Vec<UltimoFolio>, ErrorAlmacen> {
    let mut todos = folios_de(con, EN_RANGOS)?;
    juntar(&mut todos, folios_de(con, EN_DOCUMENTOS)?);
    if let Leido::Esta { testigo, .. } = leer(ruta) {
        juntar(&mut todos, testigo.folios);
    }
    Ok(todos)
}

/// Los RUT que nombra el testigo, si es de otra base: ahí pudieron ser de otra empresa.
pub(crate) fn ruts_de_otra_base(
    con: &Connection,
    ruta: &Path,
) -> Result<Vec<String>, ErrorAlmacen> {
    let numero: Marca = con.query_row("SELECT numero FROM base", [], |f| f.get(0))?;
    Ok(match leer(ruta) {
        Leido::Esta { testigo, .. } if testigo.numero != numero => {
            testigo.folios.into_iter().map(|u| u.rut).collect()
        }
        _ => Vec::new(),
    })
}

fn juntar(todos: &mut Vec<UltimoFolio>, otros: Vec<UltimoFolio>) {
    for otro in otros {
        match todos
            .iter_mut()
            .find(|uno| uno.rut == otro.rut && uno.tipo == otro.tipo)
        {
            Some(uno) => uno.folio = uno.folio.max(otro.folio),
            None => todos.push(otro),
        }
    }
    todos.sort_by(|a, b| (&a.rut, a.tipo.codigo()).cmp(&(&b.rut, b.tipo.codigo())));
}

/// El testigo que hay que dejar antes de reemplazar la base que ve `con`: con lo suyo completo y los
/// folios que ella conoce, para cuando no se pueda leer. `None` si el que está ya lo dice.
pub(crate) fn al_despedir(
    con: &Connection,
    ruta: &Path,
) -> Result<Option<Despedida>, ErrorAlmacen> {
    let folios = conocidos(con, ruta)?;
    let por_terminar = matches!(mirar(con, ruta)?, Situacion::PorTerminar { .. });
    let de_ella = testigo_de(con, ruta, None)?;
    let testigo = match leer(ruta) {
        _ if por_terminar => Testigo { folios, ..de_ella },
        Leido::NoDeja => return Ok(Some(Despedida(None))),
        Leido::Esta { testigo, .. } if testigo.folios == folios => return Ok(None),
        // Si no era de este archivo, tampoco lo es ahora.
        Leido::Esta { testigo, propio } if testigo.propio == propio => {
            Testigo { folios, ..testigo }
        }
        _ if folios.is_empty() => return Ok(None),
        // Una marca que no es de nadie: solo sirve por sus folios.
        _ => Testigo {
            marca: al_azar()?,
            folios,
            ..de_ella
        },
    };
    Ok(Some(Despedida(Some(testigo))))
}

/// `None` si el que está no se deja leer: sus folios se perderían.
pub(crate) struct Despedida(Option<Testigo>);

impl Despedida {
    pub(crate) fn escribir(&self, ruta: &Path) -> Result<(), ErrorAlmacen> {
        paso(Paso::Terminar)?;
        match &self.0 {
            Some(testigo) => escribir(ruta, testigo),
            None => Err(ErrorAlmacen::Interno("el testigo no se deja leer".into())),
        }
    }
}

/// Si esta copia trae un documento que todavía no se podía entregar. `copia` se hizo recién de la
/// base de `ruta`, que puede seguir en uso.
pub(crate) fn trae_uno_sin_terminar(copia: &Connection, ruta: &Path) -> Result<bool, ErrorAlmacen> {
    let base = leer_base(copia)?;
    let Leido::Esta { testigo, propio } = leer(ruta) else {
        return Ok(false);
    };
    let aqui = Aqui {
        propio,
        archivo: inodo(ruta)?,
        equipo: equipo(),
    };
    Ok(!base.pausa
        && matches!(
            comparar(&testigo, &base, aqui),
            Situacion::PorTerminar { .. }
        ))
}

/// El último que se guardó: es el que espera a que el testigo diga «listo».
pub(crate) fn ultimo_documento(con: &Connection) -> Result<Option<String>, ErrorAlmacen> {
    Ok(con
        .query_row(
            "SELECT id FROM documentos ORDER BY rowid DESC LIMIT 1",
            [],
            |f| f.get(0),
        )
        .optional()?)
}

// Se lee uno por vez, y se suelta.
#[allow(clippy::large_enum_variant)]
enum Leido {
    Falta,
    /// No es un testigo, o está dañado.
    NoSeLee,
    /// El equipo no deja leerlo.
    NoDeja,
    /// Lo que dice, y qué archivo es de verdad.
    Esta {
        testigo: Testigo,
        propio: Propio,
    },
}

fn carpeta(ruta: &Path) -> PathBuf {
    con_sufijo(ruta, TESTIGO)
}

fn leer(ruta: &Path) -> Leido {
    let leido = File::open(carpeta(ruta).join("testigo")).and_then(|mut archivo| {
        let mut bytes = Vec::new();
        archivo.read_to_end(&mut bytes)?;
        Ok((bytes, archivo.metadata()?))
    });
    let (bytes, datos) = match leido {
        Ok(leido) => leido,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Leido::Falta,
        Err(_) => return Leido::NoDeja,
    };
    let testigo = String::from_utf8(bytes).ok().and_then(|t| entender(&t));
    match (testigo, propio(&datos)) {
        (Some(testigo), Ok(propio)) => Leido::Esta { testigo, propio },
        _ => Leido::NoSeLee,
    }
}

/// Si el testigo está y el equipo no deja leerlo: lo que sabe no se puede dar por perdido.
pub(crate) fn no_deja_leer(ruta: &Path) -> bool {
    matches!(leer(ruta), Leido::NoDeja)
}

fn propio(datos: &Metadata) -> Result<Propio, ErrorAlmacen> {
    let creado = datos.created().ok();
    Ok(Propio {
        inodo: su_inodo(datos)?,
        creado: creado
            .and_then(|hora| hora.duration_since(UNIX_EPOCH).ok())
            .map(|tiempo| tiempo.as_nanos()),
    })
}

/// Uno nuevo por el anterior: un corte deja uno de los dos, entero.
fn escribir(ruta: &Path, testigo: &Testigo) -> Result<(), ErrorAlmacen> {
    let carpeta = carpeta(ruta);
    if !carpeta.try_exists()? {
        crear_carpeta(&carpeta)?;
        sincronizar_carpeta(&carpeta)?;
    }
    let (nuevo, lugar) = (carpeta.join("nuevo"), carpeta.join("testigo"));
    borrar(&nuevo)?;
    let mut archivo = crear_archivo(&nuevo)?;
    let testigo = Testigo {
        propio: propio(&archivo.metadata()?)?,
        ..testigo.clone()
    };
    archivo.write_all(redactar(&testigo).as_bytes())?;
    archivo.sync_all()?;
    drop(archivo);
    fs::rename(&nuevo, &lugar)?;
    sincronizar_carpeta(&lugar)
}

fn redactar(testigo: &Testigo) -> String {
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let si_hay = |bytes: Option<&[u8]>| bytes.map_or("-".to_string(), hex);
    let mut texto = format!(
        "{TITULO}\npropio {} {}\nbase {}\nmarca {}\nprepara {}{}\narchivo {}\nequipo {}\n",
        testigo.propio.inodo,
        testigo
            .propio
            .creado
            .map_or("-".to_string(), |creado| creado.to_string()),
        hex(&testigo.numero),
        hex(&testigo.marca),
        si_hay(testigo.prepara.as_ref().map(|m| &m[..])),
        if testigo.envio { " envio" } else { "" },
        testigo.archivo,
        si_hay(testigo.equipo.as_ref().map(|e| &e[..])),
    );
    for UltimoFolio { rut, tipo, folio } in &testigo.folios {
        texto += &format!("folio {rut} {} {folio}\n", tipo.codigo());
    }
    let suma = hex(&Sha256::digest(&texto));
    texto + "suma " + &suma + "\n"
}

/// `None` si le falta o le sobra algo.
fn entender(texto: &str) -> Option<Testigo> {
    fn bytes<const N: usize>(hex: &str) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        if hex.len() != 2 * N || !hex.is_ascii() {
            return None;
        }
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(bytes)
    }
    fn si_hay<const N: usize>(hex: &str) -> Option<Option<[u8; N]>> {
        if hex == "-" {
            Some(None)
        } else {
            bytes(hex).map(Some)
        }
    }
    let mut lineas = texto.lines();
    if lineas.next()? != TITULO {
        return None;
    }
    let mut dato = |nombre: &str| lineas.next()?.strip_prefix(nombre)?.strip_prefix(' ');
    let (inodo, creado) = dato("propio")?.split_once(' ')?;
    let creado = match creado {
        "-" => None,
        creado => Some(creado.parse().ok()?),
    };
    let (numero, marca) = (dato("base")?, dato("marca")?);
    let prepara = dato("prepara")?;
    let sin_envio = prepara.strip_suffix(" envio");
    let mut testigo = Testigo {
        propio: Propio {
            inodo: inodo.parse().ok()?,
            creado,
        },
        numero: bytes(numero)?,
        marca: bytes(marca)?,
        prepara: si_hay(sin_envio.unwrap_or(prepara))?,
        envio: sin_envio.is_some(),
        archivo: dato("archivo")?.parse().ok()?,
        equipo: si_hay(dato("equipo")?)?,
        folios: Vec::new(),
    };
    for linea in lineas {
        let Some(folio) = linea.strip_prefix("folio ") else {
            break;
        };
        let mut partes = folio.split(' ');
        testigo.folios.push(UltimoFolio {
            rut: partes.next()?.to_string(),
            tipo: Tipo::desde_codigo(partes.next()?.parse().ok()?)?,
            folio: partes.next()?.parse().ok()?,
        });
    }
    // Se escribe de una sola forma: así cuenta cada letra, y la suma.
    (redactar(&testigo) == texto).then_some(testigo)
}

fn inodo(ruta: &Path) -> Result<u64, ErrorAlmacen> {
    su_inodo(&fs::metadata(ruta)?)
}

#[cfg(unix)]
fn su_inodo(datos: &Metadata) -> Result<u64, ErrorAlmacen> {
    Ok(std::os::unix::fs::MetadataExt::ino(datos))
}

/// Donde no se puede saber qué archivo es, no se emite nada que después no se note.
#[cfg(not(unix))]
fn su_inodo(_: &Metadata) -> Result<u64, ErrorAlmacen> {
    Err(ErrorAlmacen::Interno(
        "no se sabe qué archivo es la base".into(),
    ))
}

/// La huella de este equipo. `/etc/machine-id` no se muestra tal cual, como pide su manual.
fn equipo() -> Option<[u8; 32]> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let id = fs::read_to_string("/etc/machine-id").ok()?;
    let id = id.trim();
    (!id.is_empty()).then(|| Sha256::digest(format!("getfactura testigo {id}")).into())
}

/// Los momentos de una emisión donde puede cortarse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Paso {
    Preparar,
    Confirmar,
    Terminar,
    Entregar,
}

#[cfg(not(test))]
fn paso(_: Paso) -> Result<(), ErrorAlmacen> {
    Ok(())
}

#[cfg(test)]
fn paso(paso: Paso) -> Result<(), ErrorAlmacen> {
    pruebas::en_el_paso(paso)
}

#[cfg(test)]
#[path = "pruebas_testigo.rs"]
pub(crate) mod pruebas;
