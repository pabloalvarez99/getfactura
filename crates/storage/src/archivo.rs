//! El archivo de la base: abrir, migrar, revisar, respaldar y restaurar.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, ErrorCode, MAIN_DB, OpenFlags, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::envios::poner_al_dia;
use crate::folios::la_llave_abre;
use crate::inicial::{Inicial, buscar_inicial};
use crate::llaves::{LLAVE, Llavero};
use crate::testigo::{self, Motivo, Situacion, TESTIGO};
use crate::usuarios::SIN_CLAVE;
use crate::{Almacen, ErrorAlmacen, EstadoDePrueba, Pendiente, Prueba, para_buscar};

/// «GFAC» en la cabecera del archivo.
const APLICACION: u32 = 0x4746_4143;

/// La migración N está en la posición N-1. Una ya publicada no se cambia: se agrega otra.
const MIGRACIONES: &[&str] = &[
    include_str!("migraciones/1.sql"),
    include_str!("migraciones/2.sql"),
    include_str!("migraciones/3.sql"),
    include_str!("migraciones/4.sql"),
    include_str!("migraciones/5.sql"),
];

/// Una base de prueba admite documentos inventados; una normal, no. Se decide al crearla.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Clase {
    Normal,
    Prueba,
}

const SIETE_DIAS: i64 = 7 * 24 * 60 * 60;

/// Archivos que SQLite deja junto a la base.
const WAL: &str = "-wal";
const SHM: &str = "-shm";
const DIARIO: &str = "-journal";

/// Aquí se arma una base antes de ponerla en su lugar.
const NUEVA: &str = ".nueva";

/// Aquí se mira lo que trae un respaldo. Puede ser con la base abierta.
const EN_REVISION: &str = ".nueva-revision";

/// Una copia lleva este nombre hasta que está entera en el disco. Si un corte la deja a medias,
/// `integrity_check` puede no notarlo: no mira si falta un pedazo de texto.
const A_MEDIAS: &str = ".a-medias";

/// Un respaldo termina con esta marca y el SHA-256 de todo lo anterior a ella.
const MARCA: &[u8; 16] = b"GETFACTURAHUELLA";
const LARGO_COLA: u64 = 48;

/// Lo que hizo `restaurar`.
#[derive(Debug, Clone, PartialEq)]
pub struct Restaurado {
    /// Dónde quedó la base anterior, si había.
    pub anterior: Option<PathBuf>,
    /// `false`: es una copia sin huella, y no se puede asegurar que sus datos estén iguales.
    pub con_huella: bool,
}

/// Lo que hay en una base, o en un respaldo, de la cuenta local.
#[derive(Debug, Clone, PartialEq)]
pub struct Resumen {
    pub empresas: Vec<EmpresaRespaldada>,
    /// Si trae un borrador que todavía no pasa a una empresa.
    pub primer_borrador: bool,
    /// `None`: no trae nada guardado.
    pub ultimo_cambio: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmpresaRespaldada {
    pub nombre: String,
    pub clientes: i64,
    /// En cualquier estado.
    pub borradores: i64,
}

impl Almacen {
    /// Crea la base si no existe, la migra si es antigua y rechaza lo que no entiende.
    pub fn abrir(ruta: &Path) -> Result<Almacen, ErrorAlmacen> {
        abrir_con(ruta, MIGRACIONES, Clase::Normal, false)
    }

    /// Como `abrir`, con la base donde se prueban documentos inventados. `llavero` guarda la
    /// llave maestra, que nunca queda en la base.
    pub fn abrir_prueba(ruta: &Path, llavero: Box<dyn Llavero>) -> Result<Almacen, ErrorAlmacen> {
        // Una dañada también es una que quedó.
        let quedo_la_llave = !matches!(llavero.leer(), Ok(None));
        let almacen = abrir_con(ruta, MIGRACIONES, Clase::Prueba, quedo_la_llave)?;
        let ruta = preparar_ruta(ruta)?;
        let mut estado = EstadoDePrueba::default();
        {
            let con = &mut almacen.con();
            match testigo::mirar(con, &ruta)? {
                Situacion::Pausa(motivo) => estado.pausa = Some(motivo),
                Situacion::PorTerminar { envio } if testigo::terminar(con, &ruta).is_err() => {
                    // Se abre igual: solo ese documento espera.
                    estado.sin_terminar = if envio {
                        Some(Pendiente::Envio)
                    } else {
                        testigo::ultimo_documento(con)?.map(Pendiente::Documento)
                    };
                }
                _ => {}
            }
            if estado.pausa.is_none() && !matches!(la_llave_abre(con, &*llavero), Ok(true)) {
                estado.pausa = Some(Motivo::SinLlave);
            }
            // Si el disco no deja, se abre igual: se hace antes de mirar o cambiar un envío.
            let _ = poner_al_dia(con, &mut estado, None);
        }
        Ok(Almacen {
            prueba: Some(Prueba {
                llavero,
                ruta,
                estado: Mutex::new(estado),
            }),
            ..almacen
        })
    }

    /// Lee y prueba escribir, sin dejar rastro.
    pub fn revisar(&self) -> Result<(), ErrorAlmacen> {
        let mut con = self.con();
        let tx = con.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.query_row("SELECT count(*) FROM usuarios", [], |_| Ok(()))?;
        tx.execute_batch("CREATE TABLE prueba_de_escritura (x INTEGER) STRICT")?;
        tx.rollback()?;
        Ok(())
    }

    /// Borra sesiones vencidas y repeticiones de más de 7 días.
    pub fn limpiar(&self, ahora: i64) -> Result<(), ErrorAlmacen> {
        self.escribir(|tx| {
            tx.execute("DELETE FROM sesiones WHERE vence_en <= ?1", [ahora])?;
            tx.execute(
                "DELETE FROM repeticiones WHERE creada_en < ?1",
                [ahora - SIETE_DIAS],
            )?;
            Ok(())
        })
    }

    pub fn respaldar(&self, destino: &Path) -> Result<(), ErrorAlmacen> {
        let con = self.con();
        if let Some(prueba) = &self.prueba {
            prueba.terminar(&con, &mut prueba.estado())?;
        }
        copiar_base(&con, destino, MIGRACIONES)
    }

    /// Para la orden `respaldar`: no toma el candado, así que sirve con el programa abierto.
    pub fn respaldar_archivo(origen: &Path, destino: &Path) -> Result<(), ErrorAlmacen> {
        let origen = &ruta_real(origen)?;
        let archivo = File::open(origen)?;
        let revision = revisar_sin_abrir(&archivo, origen, MIGRACIONES);
        // Cerrar este archivo soltaría los candados que SQLite tenga sobre él en este mismo
        // proceso (así funciona POSIX). Se deja abierto hasta que el programa termine.
        std::mem::forget(archivo);
        revision?;
        // El programa puede estar justo entre confirmar un documento y poder entregarlo.
        let plazo = Instant::now() + Duration::from_secs(5);
        loop {
            let hecho = copiar_base_si(&conectar(origen)?, destino, MIGRACIONES, |copia| {
                if leer_clase(copia)? == Clase::Prueba
                    && testigo::trae_uno_sin_terminar(copia, origen)?
                {
                    return Err(ErrorAlmacen::SinTerminar("falta el «listo»".into()));
                }
                Ok(())
            });
            if !matches!(hecho, Err(ErrorAlmacen::SinTerminar(_))) || Instant::now() > plazo {
                return hecho;
            }
            match tomar_candado(origen) {
                // Está cerrado: se cortó ahí, y se completa como al abrir.
                Ok(_candado) => testigo::completar(&conectar(origen)?, origen)?,
                Err(ErrorAlmacen::EnUso) => std::thread::sleep(Duration::from_millis(50)),
                Err(error) => return Err(error),
            }
        }
    }

    /// Cambia la base por el respaldo, sin sus sesiones: hay que entrar de nuevo.
    /// Nunca cambia ni borra `respaldo`.
    pub fn restaurar(respaldo: &Path, ruta: &Path, ahora: i64) -> Result<Restaurado, ErrorAlmacen> {
        restaurar_si(respaldo, ruta, ahora, Clase::Normal, |_| Ok(()))
    }

    /// Como `restaurar`, con la base de prueba.
    pub fn restaurar_prueba(
        respaldo: &Path,
        ruta: &Path,
        ahora: i64,
    ) -> Result<Restaurado, ErrorAlmacen> {
        restaurar_si(respaldo, ruta, ahora, Clase::Prueba, |_| Ok(()))
    }

    /// Como `restaurar`, para una app: solo si después lo puede abrir. La base queda en la versión
    /// de este programa. `leer` dice si se entiende el primer borrador.
    pub fn recuperar(
        respaldo: &Path,
        ruta: &Path,
        ahora: i64,
        leer: impl Fn(&Inicial) -> Result<(), ErrorAlmacen>,
    ) -> Result<Restaurado, ErrorAlmacen> {
        restaurar_si(respaldo, ruta, ahora, Clase::Normal, |con| {
            exigir_de_app(con, leer)
        })
    }

    /// Qué hay en esta base: lo mismo que diría `resumir_respaldo` de su respaldo.
    pub fn resumir(&self) -> Result<Resumen, ErrorAlmacen> {
        Ok(resumir(&self.con())?)
    }

    /// Dice qué traería `recuperar`, y si trae su huella, con sus mismas revisiones y sobre una copia que se borra.
    /// Sirve con la base de `ruta` abierta. No la cambia, ni cambia el respaldo.
    pub fn resumir_respaldo(
        respaldo: &Path,
        ruta: &Path,
        leer: impl Fn(&Inicial) -> Result<(), ErrorAlmacen>,
    ) -> Result<(Resumen, bool), ErrorAlmacen> {
        let respaldo = &elegir_respaldo(respaldo, ruta)?;
        let ruta = &preparar_ruta(ruta)?;
        let mut copia = con_sufijo(ruta, EN_REVISION);
        // De a una: la copia tiene siempre el mismo nombre, y así la que deje un corte la borra
        // la siguiente.
        let turno = abrir_candado(&con_sufijo(&copia, ".candado"), ruta)?;
        turno.0.lock()?;
        if *respaldo == copia {
            copia = nombre_libre(ruta, EN_REVISION)?;
        }
        despejar(&copia)?;
        let resumen = preparar_respaldo(respaldo, &copia).and_then(|(mut con, con_huella)| {
            exigir_clase(&con, Clase::Normal)?;
            exigir_de_app(&mut con, leer)?;
            Ok((resumir(&con)?, con_huella))
        });
        let borrada = borrar_base(&copia);
        resumen.and_then(|resumen| borrada.map(|()| resumen))
    }
}

/// `admitir` mira la copia ya revisada, antes de cambiar nada.
fn restaurar_si(
    respaldo: &Path,
    ruta: &Path,
    ahora: i64,
    clase: Clase,
    admitir: impl FnOnce(&mut Connection) -> Result<(), ErrorAlmacen>,
) -> Result<Restaurado, ErrorAlmacen> {
    let fecha = OffsetDateTime::from_unix_timestamp(ahora)
        .map_err(|e| ErrorAlmacen::Interno(e.to_string()))?
        .date();
    let respaldo = &elegir_respaldo(respaldo, ruta)?;
    let ruta = &preparar_ruta(ruta)?;
    let _candado = tomar_candado(ruta)?;
    exigir_clase_sin_abrir(ruta, clase)?;

    let mut nueva = con_sufijo(ruta, NUEVA);
    if *respaldo == nueva {
        // Lo que dejó un corte anterior es justo lo que piden restaurar.
        nueva = nombre_libre(ruta, NUEVA)?;
    }
    despejar(&nueva)?;
    let resultado = preparar_respaldo(respaldo, &nueva).and_then(|(mut con, con_huella)| {
        exigir_clase(&con, clase)?;
        admitir(&mut con)?;
        if clase == Clase::Prueba {
            // Puede faltarle lo último que se hizo.
            con.execute("UPDATE base SET pausa = 1", [])?;
            if version(&con)? >= 4 {
                // Es una copia nueva, aunque el respaldo se hiciera en una pausa.
                con.execute("UPDATE base SET copia_anotada = 0", [])?;
            }
        }
        drop(con);
        if clase == Clase::Prueba {
            despedir_anterior(ruta)?;
        }
        let habia = ruta.try_exists()?;
        let anterior = guardar_anterior(ruta, &format!(".antes-de-restaurar-{fecha}"))?;
        // Si quedaran, SQLite los aplicaría sobre la base restaurada.
        let puesta = quitar_lo_de_al_lado(ruta).and_then(|()| poner(&nueva, ruta));
        if let Err(error) = puesta {
            match nueva.try_exists() {
                Ok(true) => return Err(dejar_como_estaba(ruta, &anterior, error)),
                // Ya no está aparte: el cambio de nombre se hizo, aunque el disco dijo que falló.
                // Devolverle lo de antes la dañaría. Falta que quede asentado, como siempre.
                Ok(false) => {}
                Err(_) => return Err(no_se_sabe_si_quedo(habia.then_some(&anterior))),
            }
        }
        let anterior = habia.then_some(anterior);
        confirmar_restauracion(ruta, anterior.as_deref())?;
        Ok(Restaurado {
            anterior,
            con_huella,
        })
    });
    if resultado.is_err() {
        let _ = borrar_base(&nueva);
    }
    resultado
}

/// Lo que hay que sacar de la base de prueba que se va a reemplazar, si todavía se puede leer.
fn despedir_anterior(ruta: &Path) -> Result<(), ErrorAlmacen> {
    if !ruta.try_exists()? || revisar_sin_abrir(&File::open(ruta)?, ruta, MIGRACIONES).is_err() {
        return Ok(());
    }
    let leer = || {
        let con = conectar(ruta)?;
        exigir_clase(&con, Clase::Prueba)?;
        testigo::al_despedir(&con, ruta)
    };
    let despedida = match leer() {
        Ok(Some(despedida)) => despedida,
        Err(error @ (ErrorAlmacen::SinEspacio(_) | ErrorAlmacen::DiscoNoResponde(_))) => {
            return Err(error);
        }
        // Ya lo dice el testigo; o la base está dañada, y queda lo que él diga.
        _ => return Ok(()),
    };
    despedida.escribir(ruta).map_err(|error| match error {
        ErrorAlmacen::Interno(_) => ErrorAlmacen::NoSePuede(format!(
            "No se pudieron anotar los últimos folios que usaste, y sin eso podrían repetirse. \
             No se cambió nada. Revisa los permisos de la carpeta '{}'.",
            carpeta_de(ruta).display()
        )),
        otro => otro,
    })
}

/// La ruta real del respaldo, si por fuera parece uno. No abre la base ni cambia nada.
fn elegir_respaldo(respaldo: &Path, ruta: &Path) -> Result<PathBuf, ErrorAlmacen> {
    let real = ruta_real(respaldo)?;
    if [respaldo, &real].iter().any(|r| esta_a_medias(r)) {
        return Err(ErrorAlmacen::NoSePuede(format!(
            "'{}' es un respaldo que quedó a medias: está incompleto. Usa otro respaldo.",
            respaldo.display()
        )));
    }
    // Antes de abrirlo: si este proceso tiene la base abierta, cerrar el archivo soltaría los
    // candados que SQLite tiene sobre él (así funciona POSIX).
    if es_la_base(&real, ruta)? {
        return Err(ErrorAlmacen::NoSePuede(
            "Ese archivo es la base que ya estás usando. Elige un respaldo.".into(),
        ));
    }
    if !fs::metadata(&real)?.is_file() {
        return Err(ErrorAlmacen::NoEsGetfactura);
    }
    let archivo = File::open(&real)?;
    if let Err(error) = revisar_archivo(&archivo, MIGRACIONES) {
        // Puede ser un respaldo de getfactura con el comienzo dañado.
        return Err(match revisar_cola(&archivo) {
            Ok(Cola::NoCalza) if trae_marca(&archivo)? => ErrorAlmacen::RespaldoDanado,
            _ => error,
        });
    }
    Ok(real)
}

/// Si es la base o uno de los archivos que SQLite abre con ella, con cualquier nombre.
fn es_la_base(archivo: &Path, ruta: &Path) -> Result<bool, ErrorAlmacen> {
    let Some(ruta) = si_el_disco_responde(ruta.canonicalize())? else {
        return Ok(false);
    };
    for sufijo in ["", WAL, SHM] {
        let suyo = con_sufijo(&ruta, sufijo);
        if suyo.try_exists()? && mismo_archivo(archivo, &suyo)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(unix)]
fn mismo_archivo(uno: &Path, otro: &Path) -> Result<bool, ErrorAlmacen> {
    use std::os::unix::fs::MetadataExt;
    let (uno, otro) = (fs::metadata(uno)?, fs::metadata(otro)?);
    Ok((uno.dev(), uno.ino()) == (otro.dev(), otro.ino()))
}

#[cfg(not(unix))]
fn mismo_archivo(uno: &Path, otro: &Path) -> Result<bool, ErrorAlmacen> {
    Ok(uno.canonicalize()? == otro.canonicalize()?)
}

/// Lo que hace falta para que una app abra esta copia. La deja en la versión de este programa.
fn exigir_de_app(
    con: &mut Connection,
    leer: impl Fn(&Inicial) -> Result<(), ErrorAlmacen>,
) -> Result<(), ErrorAlmacen> {
    // Con otras cuentas quedaría sin poder entrar.
    let con_clave = con
        .prepare("SELECT 1 FROM usuarios WHERE clave_hash <> ?1")?
        .exists([SIN_CLAVE])?;
    if con_clave {
        return Err(ErrorAlmacen::NoSePuede(
            "Este respaldo tiene cuentas con clave, como las de la pantalla web de getfactura, y \
             esta app no las usa. Elige un respaldo hecho con la app."
                .into(),
        ));
    }
    let version = version_admitida(aplicacion(con)?, version(con)?, MIGRACIONES)?;
    if version < MIGRACIONES.len() {
        migrar(con, version, MIGRACIONES, Clase::Normal)?;
    }
    let usuarios: Vec<String> = con
        .prepare("SELECT id FROM usuarios")?
        .query_map([], |f| f.get(0))?
        .collect::<Result<_, _>>()?;
    for usuario in usuarios {
        if let Some(inicial) = buscar_inicial(con, &usuario)? {
            leer(&inicial)?;
        }
    }
    Ok(())
}

fn resumir(con: &Connection) -> Result<Resumen, rusqlite::Error> {
    let mut empresas = con
        .prepare(
            "SELECT e.nombre,
                    (SELECT count(*) FROM clientes c WHERE c.empresa_id = e.id),
                    (SELECT count(*) FROM borradores b WHERE b.empresa_id = e.id)
             FROM empresas e WHERE EXISTS (
                 SELECT 1 FROM miembros m JOIN usuarios u ON u.id = m.usuario_id
                 WHERE m.empresa_id = e.id AND u.clave_hash = ?1)
             ORDER BY e.id",
        )?
        .query_map([SIN_CLAVE], |f| {
            Ok(EmpresaRespaldada {
                nombre: f.get(0)?,
                clientes: f.get(1)?,
                borradores: f.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // En el orden en que las muestra la app.
    empresas.sort_by_cached_key(|empresa| para_buscar(&empresa.nombre));
    let (primer_borrador, ultimo_cambio) = con.query_row(
        "SELECT EXISTS (SELECT 1 FROM borrador_inicial WHERE contenido IS NOT NULL),
                (SELECT max(actualizado_en) FROM (
                     SELECT actualizado_en FROM empresas
                     UNION ALL SELECT actualizado_en FROM clientes
                     UNION ALL SELECT actualizado_en FROM borradores
                     UNION ALL SELECT actualizado_en FROM borrador_inicial))",
        [],
        |f| Ok((f.get(0)?, f.get(1)?)),
    )?;
    Ok(Resumen {
        empresas,
        primer_borrador,
        ultimo_cambio,
    })
}

fn abrir_con(
    ruta: &Path,
    migraciones: &[&str],
    clase: Clase,
    quedo_la_llave: bool,
) -> Result<Almacen, ErrorAlmacen> {
    let ruta = &preparar_ruta(ruta)?;
    // Primero el candado: nadie más puede estar mirando ni cambiando la base.
    let candado = tomar_candado(ruta)?;
    if !ruta.try_exists()? {
        crear_base(ruta, migraciones, clase, quedo_la_llave)?;
    }
    revisar_sin_abrir(&File::open(ruta)?, ruta, migraciones)?;
    exigir_clase_sin_abrir(ruta, clase)?;
    for sufijo in ["", WAL, SHM] {
        solo_del_dueno(&con_sufijo(ruta, sufijo))?;
    }

    let mut con = conectar(ruta)?;
    if clase == Clase::Prueba {
        // Si el -wal no es de esta base, SQLite los junta igual. Al cerrar no hay que dejarlos así.
        con.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        exigir_sana(&con)?;
        con.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
    }
    exigir_clase(&con, clase)?;
    cambiar_diario(&con, "wal")?;
    con.pragma_update(None, "synchronous", "FULL")?;
    // En Mac, sin esto el disco puede confirmar antes de guardar. En Linux no cambian nada.
    con.pragma_update(None, "fullfsync", true)?;
    con.pragma_update(None, "checkpoint_fullfsync", true)?;
    let version = version_admitida(aplicacion(&con)?, version(&con)?, migraciones)?;
    if version < migraciones.len() {
        if clase == Clase::Prueba {
            // La copia no puede llevar un documento sin terminar.
            testigo::completar(&con, ruta)?;
        }
        let copia = nombre_libre(ruta, &format!(".antes-de-v{}", migraciones.len()))?;
        copiar_base(&con, &copia, migraciones).map_err(|e| match e {
            ErrorAlmacen::RespaldoDanado => {
                ErrorAlmacen::Interno("la base está dañada: no se migró".into())
            }
            otro => otro,
        })?;
        if let Err(error) = migrar(&mut con, version, migraciones, Clase::Normal) {
            borrar_base(&copia)?;
            return Err(error);
        }
        // Deja la versión nueva en la cabecera del archivo, no solo en el -wal.
        con.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    }
    con.pragma_update(None, "foreign_keys", true)?;
    Ok(Almacen {
        con: Mutex::new(con),
        prueba: None,
        _candado: candado,
    })
}

/// Antes de emitir o reanudar con una base que pudo quedar mezclada con otra.
pub(crate) fn exigir_sana(con: &Connection) -> Result<(), ErrorAlmacen> {
    match contenido_sano(con) {
        Ok(true) => Ok(()),
        Err(error) if error.sqlite_error_code() != Some(ErrorCode::DatabaseCorrupt) => {
            Err(error.into())
        }
        _ => Err(ErrorAlmacen::NoSePuede(
            "Los datos de prueba están dañados: puede que alguien haya copiado una base sobre \
             otra. No se cambió nada. Recupera un respaldo."
                .into(),
        )),
    }
}

/// La arma aparte y la pone en su lugar ya completa: un corte no deja una base a medias.
fn crear_base(
    ruta: &Path,
    migraciones: &[&str],
    clase: Clase,
    quedo_la_llave: bool,
) -> Result<(), ErrorAlmacen> {
    for sufijo in [WAL, DIARIO] {
        if con_sufijo(ruta, sufijo).try_exists()? {
            return Err(ErrorAlmacen::Interno(format!(
                "falta la base, pero está su archivo {sufijo}: no se crea una encima"
            )));
        }
    }
    let nueva = con_sufijo(ruta, NUEVA);
    borrar_base(&nueva)?;
    crear_archivo(&nueva)?;
    let mut con = conectar(&nueva)?;
    migrar(&mut con, 0, migraciones, clase)?;
    if clase == Clase::Prueba {
        testigo::empezar(&con, &nueva, ruta, quedo_la_llave)?;
    }
    drop(con);
    colocar(&nueva, ruta)
}

/// Todo o nada: aplica las migraciones que faltan en una sola transacción. `clase` es para una
/// base que todavía no la tiene: las de antes de la migración 3 son normales.
fn migrar(
    con: &mut Connection,
    desde: usize,
    migraciones: &[&str],
    clase: Clase,
) -> Result<(), ErrorAlmacen> {
    // Rehacer una tabla exige apagar las claves foráneas; se revisan antes de confirmar.
    con.pragma_update(None, "foreign_keys", false)?;
    let tx = con.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for sql in &migraciones[desde..] {
        tx.execute_batch(sql)?;
    }
    if tiene_clase(&tx)? && !tx.prepare("SELECT 1 FROM base")?.exists([])? {
        tx.execute(
            "INSERT INTO base (una, prueba, numero, marca, pausa, creada_en)
             VALUES (1, ?1, ?2, ?3, 0, unixepoch())",
            params![clase == Clase::Prueba, al_azar::<16>()?, al_azar::<16>()?],
        )?;
    }
    tx.pragma_update(None, "application_id", APLICACION)?;
    tx.pragma_update(None, "user_version", numero_de_version(migraciones))?;
    if !contenido_sano(&tx)? {
        return Err(ErrorAlmacen::Interno(
            "la migración dejó datos que no calzan".into(),
        ));
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn al_azar<const N: usize>() -> Result<[u8; N], ErrorAlmacen> {
    let mut bytes = [0; N];
    llenar_al_azar(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn llenar_al_azar(bytes: &mut [u8]) -> Result<(), ErrorAlmacen> {
    getrandom::fill(bytes).map_err(|e| ErrorAlmacen::Interno(e.to_string()))
}

fn tiene_clase(con: &Connection) -> Result<bool, rusqlite::Error> {
    con.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'base'")?
        .exists([])
}

fn leer_clase(con: &Connection) -> Result<Clase, rusqlite::Error> {
    let prueba = tiene_clase(con)? && con.query_row("SELECT prueba FROM base", [], |f| f.get(0))?;
    Ok(if prueba { Clase::Prueba } else { Clase::Normal })
}

fn exigir_clase(con: &Connection, pedida: Clase) -> Result<(), ErrorAlmacen> {
    comparar_clase(leer_clase(con)?, pedida)
}

fn comparar_clase(es: Clase, pedida: Clase) -> Result<(), ErrorAlmacen> {
    if es == pedida {
        return Ok(());
    }
    Err(ErrorAlmacen::NoSePuede(
        match es {
            Clase::Prueba => {
                "Estos datos son de prueba y no se mezclan con los de tu negocio. No se cambió \
                 nada: ábrelos donde pruebas documentos."
            }
            Clase::Normal => {
                "Estos datos son los de tu negocio, no de prueba, y no se mezclan. No se cambió \
                 nada: ábrelos como siempre."
            }
        }
        .into(),
    ))
}

/// Como `exigir_clase`, sin cambiar un byte: SQLite, al cerrar, pasaría el -wal al archivo. Basta
/// el archivo, porque la clase queda ahí desde que se crea. Si no se entiende, no dice nada: se
/// vuelve a mirar con la base abierta.
fn exigir_clase_sin_abrir(ruta: &Path, pedida: Clase) -> Result<(), ErrorAlmacen> {
    let mut uri = String::from("file:");
    for &byte in ruta.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.push_str("?immutable=1");
    let opciones = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    match Connection::open_with_flags(uri, opciones).and_then(|con| leer_clase(&con)) {
        Ok(es) => comparar_clase(es, pedida),
        Err(_) => Ok(()),
    }
}

/// Copia completa y revisada, en un solo archivo. No pisa nada.
fn copiar_base(
    origen: &Connection,
    destino: &Path,
    migraciones: &[&str],
) -> Result<(), ErrorAlmacen> {
    copiar_base_si(origen, destino, migraciones, |_| Ok(()))
}

/// `admitir` mira la copia ya revisada, antes de que reciba su nombre.
fn copiar_base_si(
    origen: &Connection,
    destino: &Path,
    migraciones: &[&str],
    admitir: impl Fn(&Connection) -> Result<(), ErrorAlmacen>,
) -> Result<(), ErrorAlmacen> {
    if esta_a_medias(destino) {
        return Err(ErrorAlmacen::NoSePuede(format!(
            "El nombre '{}' no sirve: los que terminan en {A_MEDIAS} son respaldos sin \
             terminar, y no se pueden restaurar. Elige otro nombre, sin ese final.",
            destino.display()
        )));
    }
    if es_de_la_base(destino, origen)? {
        return Err(ErrorAlmacen::NoSePuede(format!(
            "El nombre '{}' no sirve: getfactura lo usa para sus propios archivos y el respaldo \
             se perdería. Elige otro nombre.",
            destino.display()
        )));
    }
    sin_ocupar(destino)?;
    let mut copia = con_sufijo(destino, A_MEDIAS);
    let mut n = 2;
    while copia.try_exists()? {
        copia = con_sufijo(destino, &format!("-{n}{A_MEDIAS}"));
        n += 1;
    }
    let copia = &copia;
    crear_archivo(copia)?;
    let copiar = || {
        let mut con = conectar(copia)?;
        // Todas las páginas de una vez: así la copia es de un solo instante.
        let paso = Backup::new(origen, &mut con)?.step(-1);
        if paso.map_err(danado_o_interno)? != StepResult::Done {
            return Err(ErrorAlmacen::EnUso);
        }
        // Es lo primero que lee la copia: si los datos están muy dañados, falla aquí.
        con.pragma_update_and_check(None, "journal_mode", "delete", |_| Ok(()))
            .map_err(danado_o_interno)?;
        revisar_respaldo(&con, migraciones)?;
        admitir(&con)?;
        drop(con);
        poner_huella(copia)?;
        poner_nuevo(copia, destino)
    };
    let resultado = copiar();
    if resultado.is_err() {
        let _ = borrar_base(copia);
        return resultado;
    }
    sincronizar_carpeta(destino).inspect_err(|_| {
        let _ = borrar(destino);
    })
}

/// Copia el respaldo sin abrir el original y revisa la copia. Devuelve la copia abierta y si
/// traía su huella.
fn preparar_respaldo(respaldo: &Path, nueva: &Path) -> Result<(Connection, bool), ErrorAlmacen> {
    copiar_archivo(respaldo, nueva)?;
    let wal = con_sufijo(respaldo, WAL);
    let copia = opciones_privadas().open(nueva)?;
    let con_huella = match revisar_cola(&copia)? {
        // Está entero en su archivo: un -wal al lado es de otra cosa, y ni se mira.
        Cola::Calza { base } => {
            copia.set_len(base)?;
            true
        }
        Cola::NoTrae { justo } => {
            if wal.try_exists()? {
                copiar_archivo(&wal, &con_sufijo(nueva, WAL))?;
                revisar_sin_abrir(&copia, nueva, MIGRACIONES)?;
            } else if !justo {
                return Err(ErrorAlmacen::RespaldoDanado);
            }
            false
        }
        Cola::NoCalza => return Err(ErrorAlmacen::RespaldoDanado),
    };
    drop(copia);
    let con = conectar(nueva)?;
    con.pragma_update_and_check(None, "journal_mode", "delete", |_| Ok(()))
        .map_err(danado_o_interno)?;
    revisar_respaldo(&con, MIGRACIONES)?;
    // Una sesión cerrada después de hacer el respaldo no puede volver a servir.
    con.execute("DELETE FROM sesiones", [])?;
    Ok((con, con_huella))
}

/// Si `destino` es uno de los archivos que getfactura borra o pisa junto a su base.
fn es_de_la_base(destino: &Path, base: &Connection) -> Result<bool, ErrorAlmacen> {
    let Some(base) = base.path().map(Path::new) else {
        return Ok(false);
    };
    let carpeta = |ruta| si_el_disco_responde(carpeta_de(ruta).canonicalize());
    // En un Mac las mayúsculas no distinguen un archivo de otro.
    let nombre = |ruta: &Path| {
        let nombre = ruta.file_name().unwrap_or_default();
        nombre.to_string_lossy().to_lowercase()
    };
    let nombre_destino = nombre(destino);
    let resto = nombre_destino.strip_prefix(&nombre(base));
    let reservados = [WAL, SHM, DIARIO, NUEVA, LLAVE, TESTIGO, ".puerto"];
    Ok(
        resto.is_some_and(|resto| reservados.iter().any(|r| resto.starts_with(r)))
            && carpeta(destino)? == carpeta(base)?,
    )
}

fn esta_a_medias(ruta: &Path) -> bool {
    let nombre = ruta.file_name().unwrap_or_default();
    nombre.as_encoded_bytes().ends_with(A_MEDIAS.as_bytes())
}

/// Agrega la cola a una copia ya cerrada. SQLite no la mira: usa el tamaño de su encabezado.
fn poner_huella(copia: &Path) -> Result<(), ErrorAlmacen> {
    let mut archivo = opciones_privadas().open(copia)?;
    let largo = archivo.metadata()?.len();
    let huella = calcular_huella(&archivo, largo)?;
    archivo.seek(SeekFrom::End(0))?;
    archivo.write_all(&[&MARCA[..], &huella].concat())?;
    Ok(())
}

/// SHA-256 de los primeros `largo` bytes, leyendo por partes.
fn calcular_huella(mut archivo: &File, largo: u64) -> Result<[u8; 32], ErrorAlmacen> {
    archivo.seek(SeekFrom::Start(0))?;
    let mut resto = archivo.take(largo);
    let mut suma = Sha256::new();
    let mut parte = vec![0; 64 * 1024];
    loop {
        match resto.read(&mut parte)? {
            0 => return Ok(suma.finalize().into()),
            leidos => suma.update(&parte[..leidos]),
        }
    }
}

enum Cola {
    /// `base` es el largo sin la cola.
    Calza {
        base: u64,
    },
    /// Una copia de antes de la huella, o de la base misma, con páginas enteras. `justo`: son
    /// las que dice el encabezado. Si no, las que faltan solo pueden estar en un -wal.
    NoTrae {
        justo: bool,
    },
    NoCalza,
}

fn trae_marca(mut archivo: &File) -> Result<bool, ErrorAlmacen> {
    let Some(inicio) = archivo.metadata()?.len().checked_sub(LARGO_COLA) else {
        return Ok(false);
    };
    archivo.seek(SeekFrom::Start(inicio))?;
    let mut marca = [0; 16];
    Ok(leer_completo(&mut archivo, &mut marca)? && marca == *MARCA)
}

/// Sin marca, el largo dice si a la cola le falta un pedazo o está dañada.
fn revisar_cola(mut archivo: &File) -> Result<Cola, ErrorAlmacen> {
    let largo = archivo.metadata()?.len();
    let mut cabecera = [0; 100];
    archivo.seek(SeekFrom::Start(0))?;
    if !leer_completo(&mut archivo, &mut cabecera)? {
        return Ok(Cola::NoCalza);
    }
    let pagina = match u64::from(u16::from_be_bytes([cabecera[16], cabecera[17]])) {
        1 => 65536,
        otra => otra.max(1),
    };
    let segun_cabecera = pagina * u64::from(numero(&cabecera, 28));
    if !trae_marca(archivo)? {
        let justo = largo == segun_cabecera;
        return Ok(if justo || largo.is_multiple_of(pagina) {
            Cola::NoTrae { justo }
        } else {
            Cola::NoCalza
        });
    }
    let base = largo - LARGO_COLA;
    let mut anotada = [0; 32];
    archivo.seek(SeekFrom::Start(base + 16))?;
    archivo.read_exact(&mut anotada)?;
    if base == segun_cabecera && calcular_huella(archivo, base)? == anotada {
        Ok(Cola::Calza { base })
    } else {
        Ok(Cola::NoCalza)
    }
}

/// Lo que el contrato llama «revisar un respaldo» (sección 10).
fn revisar_respaldo(con: &Connection, migraciones: &[&str]) -> Result<(), ErrorAlmacen> {
    let revisar =
        || -> Result<bool, rusqlite::Error> {
            let (aplicacion, version) = (aplicacion(con)?, version(con)?);
            let Ok(version) = version_admitida(aplicacion, version, migraciones) else {
                return Ok(false);
            };
            let modelo = Connection::open_in_memory()?;
            for sql in &migraciones[..version] {
                modelo.execute_batch(sql)?;
            }
            // El esquema va primero: `integrity_check` ejecuta los CHECK que traiga el archivo.
            Ok(!con.is_readonly(MAIN_DB)?
                && esquema(con)? == esquema(&modelo)?
                && contenido_sano(con)?)
        };
    match revisar() {
        Ok(true) => Ok(()),
        Ok(false) => Err(ErrorAlmacen::RespaldoDanado),
        Err(error) => Err(danado_o_interno(error)),
    }
}

fn contenido_sano(con: &Connection) -> Result<bool, rusqlite::Error> {
    let integridad: String = con.query_row("PRAGMA integrity_check", [], |f| f.get(0))?;
    let referencias_rotas = con.prepare("PRAGMA foreign_key_check")?.exists([])?;
    // Una normal no tiene nada fiscal, aunque alguien le haya sacado y puesto sus disparadores.
    let calza_su_clase = !tiene_clase(con)?
        || con.query_row(
            "SELECT count(*) = 1 AND (max(prueba) = 1 OR NOT (
                 EXISTS (SELECT 1 FROM autoridades_prueba) OR EXISTS (SELECT 1 FROM certificados)
                 OR EXISTS (SELECT 1 FROM cafs) OR EXISTS (SELECT 1 FROM documentos)
                 OR EXISTS (SELECT 1 FROM folios_perdidos)))
             FROM base",
            [],
            |f| f.get(0),
        )?;
    Ok(integridad == "ok" && !referencias_rotas && calza_su_clase)
}

type Objeto = (String, String, String, Option<String>);

fn esquema(con: &Connection) -> Result<Vec<Objeto>, rusqlite::Error> {
    con.prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)))?
        .collect()
}

fn danado_o_interno(error: rusqlite::Error) -> ErrorAlmacen {
    match error.sqlite_error_code() {
        // La copia es nuestra: si no se puede escribir, es porque su cabecera lo dice.
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase | ErrorCode::ReadOnly) => {
            ErrorAlmacen::RespaldoDanado
        }
        _ => error.into(),
    }
}

/// Deja una copia de la base actual con otro nombre, aunque esté dañada. No le quita nada: si el
/// disco falla, se para aquí y la base sigue igual.
fn guardar_anterior(ruta: &Path, sufijo: &str) -> Result<PathBuf, ErrorAlmacen> {
    let anterior = nombre_libre(ruta, sufijo)?;
    if ruta.try_exists()? {
        match revisar_sin_abrir(&File::open(ruta)?, ruta, MIGRACIONES) {
            Ok(()) => juntar_wal(ruta)?,
            // Dañada o de otro programa: se guarda tal como está.
            Err(ErrorAlmacen::NoEsGetfactura | ErrorAlmacen::BaseMasNueva { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    // El -wal y el diario quedan si no se pudieron juntar: se guardan con ella.
    for extra in ["", WAL, DIARIO] {
        let archivo = con_sufijo(ruta, extra);
        if archivo.try_exists()? {
            let copia = con_sufijo(ruta, A_MEDIAS);
            borrar(&copia)?;
            copiar_archivo(&archivo, &copia)?;
            poner_nuevo(&copia, &con_sufijo(&anterior, extra)).inspect_err(|_| {
                let _ = borrar(&copia);
            })?;
        }
    }
    sincronizar_carpeta(&anterior)?;
    Ok(anterior)
}

/// Pasa el -wal al archivo principal. Si otro programa lee la base, o el disco falla, avisa.
fn juntar_wal(ruta: &Path) -> Result<(), ErrorAlmacen> {
    match conectar(ruta).and_then(|con| cambiar_diario(&con, "delete")) {
        Err(
            error @ (ErrorAlmacen::EnUso
            | ErrorAlmacen::SinEspacio(_)
            | ErrorAlmacen::DiscoNoResponde(_)),
        ) => Err(error),
        // Dañada: se guarda tal como está. SQLite también dice eso de algunas fallas del disco.
        _ => Ok(()),
    }
}

fn quitar_lo_de_al_lado(ruta: &Path) -> Result<(), ErrorAlmacen> {
    for extra in [WAL, DIARIO, SHM] {
        borrar(&con_sufijo(ruta, extra))?;
    }
    // Antes de poner la nueva: tras un corte de luz, el disco puede haber guardado un nombre y no
    // el otro.
    sincronizar_carpeta(ruta)
}

/// No se pudo poner la base nueva: le devuelve a la de antes lo que se le quitó. Si tampoco se
/// puede, el error dice dónde está todo.
fn dejar_como_estaba(ruta: &Path, anterior: &Path, error: ErrorAlmacen) -> ErrorAlmacen {
    let devolver = || -> Result<(), ErrorAlmacen> {
        let mut devueltos = false;
        for extra in [WAL, DIARIO] {
            let (guardado, lugar) = (con_sufijo(anterior, extra), con_sufijo(ruta, extra));
            if !guardado.try_exists()? || lugar.try_exists()? {
                continue;
            }
            let copia = con_sufijo(ruta, A_MEDIAS);
            copiar_archivo(&guardado, &copia)?;
            poner(&copia, &lugar)?;
            devueltos = true;
        }
        if devueltos {
            sincronizar_carpeta(ruta)?;
        }
        Ok(())
    };
    match devolver() {
        Ok(()) => error,
        Err(_) => ErrorAlmacen::NoSePuede(format!(
            "No se pudo recuperar el respaldo: el disco falló y tus datos pueden haber quedado \
             incompletos. Todo lo que había está en '{}'. Revisa el disco y recupera ese archivo.",
            anterior.display()
        )),
    }
}

/// Sin `anterior` si no había base.
fn no_se_sabe_si_quedo(anterior: Option<&PathBuf>) -> ErrorAlmacen {
    let anterior = anterior.map_or(String::new(), |anterior| {
        format!(
            " Todo lo que había está en '{}': si te falta algo, recupera ese archivo.",
            anterior.display()
        )
    });
    ErrorAlmacen::NoSePuede(format!(
        "El disco falló y no se sabe si el respaldo quedó puesto. Revisa el disco, abre \
         getfactura y mira qué datos hay.{anterior}"
    ))
}

fn cambiar_diario(con: &Connection, modo: &str) -> Result<(), ErrorAlmacen> {
    let quedo = con.pragma_update_and_check(None, "journal_mode", modo, |f| f.get::<_, String>(0));
    match quedo {
        Ok(quedo) if quedo == modo => Ok(()),
        Ok(quedo) => Err(ErrorAlmacen::Interno(format!(
            "journal_mode quedó en {quedo}"
        ))),
        Err(e) if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => {
            Err(ErrorAlmacen::EnUso)
        }
        Err(e) => Err(e.into()),
    }
}

fn conectar(ruta: &Path) -> Result<Connection, ErrorAlmacen> {
    let con = Connection::open_with_flags(
        ruta,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    con.busy_timeout(Duration::from_millis(5000))?;
    // Sin esto, `INSERT OR REPLACE` borraría un documento sin pasar por su disparador.
    con.pragma_update(None, "recursive_triggers", true)?;
    // Para buscar dentro de una consulta con las mismas reglas que en `nombre_busqueda`.
    let opciones = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_DIRECTONLY;
    con.create_scalar_function("para_buscar", 1, opciones, |datos| {
        Ok(para_buscar(datos.get_raw(0).as_str()?))
    })?;
    Ok(con)
}

fn aplicacion(con: &Connection) -> Result<u32, rusqlite::Error> {
    con.pragma_query_value(None, "application_id", |f| f.get(0))
}

fn version(con: &Connection) -> Result<u32, rusqlite::Error> {
    con.pragma_query_value(None, "user_version", |f| f.get(0))
}

/// Revisa de quién es la base y su versión sin usar SQLite: al abrir y cerrar, SQLite pasa el
/// -wal al archivo y lo borra. Tras un corte, lo último puede estar solo en el -wal.
fn revisar_sin_abrir(
    archivo: &File,
    ruta: &Path,
    migraciones: &[&str],
) -> Result<(), ErrorAlmacen> {
    revisar_archivo(archivo, migraciones)?;
    match File::open(con_sufijo(ruta, WAL)) {
        Ok(wal) => match primera_pagina_del_wal(BufReader::new(wal))? {
            Some(pagina) => revisar_cabecera(&pagina, migraciones),
            None => Ok(()),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Como `revisar_sin_abrir`, sin mirar el -wal.
fn revisar_archivo(mut archivo: &File, migraciones: &[&str]) -> Result<(), ErrorAlmacen> {
    let mut cabecera = [0; 100];
    archivo.seek(SeekFrom::Start(0))?;
    if !leer_completo(&mut archivo, &mut cabecera)? {
        return Err(ErrorAlmacen::NoEsGetfactura);
    }
    revisar_cabecera(&cabecera, migraciones)
}

/// `pagina` es el comienzo de la página 1 de la base.
fn revisar_cabecera(pagina: &[u8], migraciones: &[&str]) -> Result<(), ErrorAlmacen> {
    if !pagina.starts_with(b"SQLite format 3\0") {
        return Err(ErrorAlmacen::NoEsGetfactura);
    }
    version_admitida(numero(pagina, 68), numero(pagina, 60), migraciones)?;
    Ok(())
}

/// La última página 1 confirmada en el -wal, si hay. Sigue las reglas de SQLite
/// (sqlite.org/fileformat2.html, sección 4): un cuadro vale si calzan su sal y su suma,
/// que se arrastra desde el comienzo, y cuenta solo si después hay una confirmación.
fn primera_pagina_del_wal(mut wal: impl Read) -> Result<Option<Vec<u8>>, ErrorAlmacen> {
    let mut inicio = [0; 32];
    if !leer_completo(&mut wal, &mut inicio)? {
        return Ok(None);
    }
    let leer_palabra = match numero(&inicio, 0) {
        0x377f_0682 => u32::from_le_bytes,
        0x377f_0683 => u32::from_be_bytes,
        _ => return Ok(None),
    };
    let sumar = |suma: (u32, u32), datos: &[u8]| {
        datos.chunks_exact(8).fold(suma, |(a, b), par| {
            let a = a
                .wrapping_add(leer_palabra([par[0], par[1], par[2], par[3]]))
                .wrapping_add(b);
            let b = b
                .wrapping_add(leer_palabra([par[4], par[5], par[6], par[7]]))
                .wrapping_add(a);
            (a, b)
        })
    };
    let largo = numero(&inicio, 8);
    let mut suma = sumar((0, 0), &inicio[..24]);
    if !largo.is_power_of_two()
        || !(512..=65536).contains(&largo)
        || suma != (numero(&inicio, 24), numero(&inicio, 28))
    {
        return Ok(None);
    }

    let mut cuadro = [0; 24];
    let mut pagina = vec![0; largo as usize];
    let (mut pendiente, mut confirmada) = (None, None);
    while leer_completo(&mut wal, &mut cuadro)? && leer_completo(&mut wal, &mut pagina)? {
        suma = sumar(sumar(suma, &cuadro[..8]), &pagina);
        if cuadro[8..16] != inicio[16..24] || suma != (numero(&cuadro, 16), numero(&cuadro, 20)) {
            break;
        }
        if numero(&cuadro, 0) == 1 {
            pendiente = Some(pagina.clone());
        }
        if numero(&cuadro, 4) != 0 && pendiente.is_some() {
            confirmada = pendiente.take();
        }
    }
    Ok(confirmada)
}

/// `false` si se acaba antes de llenar `destino`.
fn leer_completo(origen: &mut impl Read, destino: &mut [u8]) -> Result<bool, ErrorAlmacen> {
    match origen.read_exact(destino) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn numero(bytes: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]])
}

fn version_admitida(
    aplicacion: u32,
    version: u32,
    migraciones: &[&str],
) -> Result<usize, ErrorAlmacen> {
    if aplicacion != APLICACION || version == 0 {
        return Err(ErrorAlmacen::NoEsGetfactura);
    }
    match usize::try_from(version) {
        Ok(v) if v <= migraciones.len() => Ok(v),
        _ => Err(ErrorAlmacen::BaseMasNueva {
            base: version,
            programa: numero_de_version(migraciones),
        }),
    }
}

fn numero_de_version(migraciones: &[&str]) -> u32 {
    u32::try_from(migraciones.len()).unwrap_or(u32::MAX)
}

/// Se suelta a propósito. No basta cerrar el archivo: un programa recién lanzado tiene, hasta que
/// parte, una copia de todo lo abierto, y con ella el candado seguiría tomado.
#[derive(Debug)]
pub(crate) struct Candado(File);

impl Drop for Candado {
    fn drop(&mut self) {
        // Si falla, queda lo de siempre: se suelta al cerrar el archivo.
        let _ = self.0.unlock();
    }
}

fn tomar_candado(ruta: &Path) -> Result<Candado, ErrorAlmacen> {
    let candado = abrir_candado(&con_sufijo(ruta, ".candado"), ruta)?;
    match candado.0.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(ErrorAlmacen::EnUso),
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    Ok(candado)
}

fn abrir_candado(nombre: &Path, ruta: &Path) -> Result<Candado, ErrorAlmacen> {
    let candado = opciones_privadas()
        .create(true)
        .truncate(false)
        .open(nombre)
        .map_err(|e| sin_permiso(e, carpeta_de(ruta)))?;
    solo_del_dueno(nombre)?;
    Ok(Candado(candado))
}

/// Sigue los enlaces de un archivo que tiene que existir.
fn ruta_real(ruta: &Path) -> Result<PathBuf, ErrorAlmacen> {
    ruta.canonicalize().map_err(|e| match e.kind() {
        ErrorKind::NotFound => ErrorAlmacen::NoEncontrado,
        _ => e.into(),
    })
}

/// La ruta verdadera de la base, exista o no, en una carpeta donde solo escribe su dueño.
/// Sin seguir los enlaces, la misma base tendría un candado por cada nombre.
pub(crate) fn preparar_ruta(ruta: &Path) -> Result<PathBuf, ErrorAlmacen> {
    for parte in ruta.ancestors() {
        if es_enlace(parte)? {
            revisar_enlace(parte, parte == ruta)?;
        }
    }
    let real = if es_enlace(ruta)? {
        ruta.canonicalize()?
    } else {
        let nombre = ruta
            .file_name()
            .ok_or_else(|| ErrorAlmacen::Interno("la ruta de la base no trae nombre".into()))?;
        crear_carpeta(carpeta_de(ruta)).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists | ErrorKind::NotADirectory => {
                ErrorAlmacen::NoSePuede(format!(
                    "'{}' no sirve como carpeta de datos: en esa ruta hay un archivo. \
                     Elige otra carpeta.",
                    carpeta_de(ruta).display()
                ))
            }
            _ => sin_permiso(e, carpeta_de(ruta)),
        })?;
        carpeta_de(ruta).canonicalize()?.join(nombre)
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let carpeta = carpeta_de(&real);
        if fs::metadata(carpeta)?.permissions().mode() & 0o022 != 0 {
            return Err(ErrorAlmacen::NoSePuede(format!(
                "Otras personas de este equipo pueden escribir en la carpeta de datos. \
                 Para arreglarlo: chmod 700 '{}'",
                carpeta.display()
            )));
        }
    }
    Ok(real)
}

/// Un enlace en círculo tampoco lleva a ninguna parte.
fn revisar_enlace(enlace: &Path, es_la_base: bool) -> Result<(), ErrorAlmacen> {
    match fs::metadata(enlace) {
        Ok(_) => Ok(()),
        // Puede estar sano: solo no se deja seguir. Si es la base, la carpeta es la de su destino.
        Err(e) if e.kind() == ErrorKind::PermissionDenied && es_la_base => {
            let destino = carpeta_de(enlace).join(fs::read_link(enlace)?);
            Err(sin_permiso(e, carpeta_de(&destino)))
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err(sin_permiso(e, enlace)),
        Err(_) => Err(ErrorAlmacen::NoSePuede(format!(
            "'{}' es un enlace que no lleva a ninguna parte. Tus datos pueden estar en un disco \
             sin conectar: revísalo antes de elegir otra carpeta.",
            enlace.display()
        ))),
    }
}

fn sin_permiso(error: io::Error, carpeta: &Path) -> ErrorAlmacen {
    match error.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            ErrorAlmacen::NoSePuede(format!(
                "No hay permiso para escribir en la carpeta de datos '{}'. \
                 Revisa sus permisos y con qué usuario abres getfactura.",
                carpeta.display()
            ))
        }
        _ => error.into(),
    }
}

/// Pone un archivo ya terminado en su lugar, de una sola vez.
fn colocar(nueva: &Path, ruta: &Path) -> Result<(), ErrorAlmacen> {
    poner(nueva, ruta)?;
    sincronizar_carpeta(ruta)
}

/// Como `colocar`, sin esperar que el disco confirme el nombre nuevo.
fn poner(nueva: &Path, ruta: &Path) -> Result<(), ErrorAlmacen> {
    File::open(nueva)?.sync_all()?;
    Ok(fs::rename(nueva, ruta)?)
}

/// Como `poner`, pero nunca pisa lo que haya aparecido con ese nombre.
pub(crate) fn poner_nuevo(copia: &Path, destino: &Path) -> Result<(), ErrorAlmacen> {
    poner_nuevo_con(copia, destino, |de, a| fs::hard_link(de, a))
}

fn poner_nuevo_con(
    copia: &Path,
    destino: &Path,
    enlazar: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), ErrorAlmacen> {
    File::open(copia)?.sync_all()?;
    match enlazar(copia, destino) {
        Ok(()) => {
            // Ya está listo con su nombre: si el otro no se puede borrar, solo sobra.
            let _ = borrar(copia);
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(ErrorAlmacen::DestinoExiste),
        // Este disco no admite enlaces, como el de muchos pendrives.
        Err(_) => {
            sin_ocupar(destino)?;
            Ok(fs::rename(copia, destino)?)
        }
    }
}

/// Un enlace roto también ocupa el nombre.
fn sin_ocupar(destino: &Path) -> Result<(), ErrorAlmacen> {
    match fs::symlink_metadata(destino) {
        Ok(_) => Err(ErrorAlmacen::DestinoExiste),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        // No se sabe si está libre: no se escribe.
        Err(e) => Err(e.into()),
    }
}

/// Lo que se averiguó de un nombre, o `None` si no se pudo por algo que se explica más adelante,
/// como que no exista. Una falla del disco no es una respuesta.
fn si_el_disco_responde<T>(averiguado: io::Result<T>) -> Result<Option<T>, ErrorAlmacen> {
    match averiguado.map_err(ErrorAlmacen::from) {
        Ok(valor) => Ok(Some(valor)),
        Err(e @ (ErrorAlmacen::SinEspacio(_) | ErrorAlmacen::DiscoNoResponde(_))) => Err(e),
        Err(_) => Ok(None),
    }
}

fn es_enlace(ruta: &Path) -> Result<bool, ErrorAlmacen> {
    let datos = si_el_disco_responde(fs::symlink_metadata(ruta))?;
    Ok(datos.is_some_and(|datos| datos.is_symlink()))
}

/// El último paso de restaurar. Si falla, la base ya cambió: hay que decirlo así.
fn confirmar_restauracion(ruta: &Path, anterior: Option<&Path>) -> Result<(), ErrorAlmacen> {
    sincronizar_carpeta(ruta).map_err(|_| {
        let anterior = anterior.map_or(String::new(), |anterior| {
            format!(" Los datos que había quedaron en '{}'.", anterior.display())
        });
        ErrorAlmacen::NoSePuede(format!(
            "El respaldo ya está puesto, pero el disco no confirmó el cambio y un corte de luz \
             podría deshacerlo. Revisa el disco, abre getfactura y mira que estén tus \
             datos.{anterior}"
        ))
    })
}

fn copiar_archivo(origen: &Path, destino: &Path) -> Result<(), ErrorAlmacen> {
    let mut entrada = File::open(origen)?;
    let mut salida = crear_archivo(destino)?;
    let copia = io::copy(&mut entrada, &mut salida).and_then(|_| salida.sync_all());
    if copia.is_err() {
        let _ = borrar(destino);
    }
    Ok(copia?)
}

/// Archivo nuevo, vacío y solo del dueño.
pub(crate) fn crear_archivo(ruta: &Path) -> Result<File, ErrorAlmacen> {
    opciones_privadas()
        .create_new(true)
        .open(ruta)
        .map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => ErrorAlmacen::DestinoExiste,
            _ => e.into(),
        })
}

fn borrar_base(ruta: &Path) -> Result<(), ErrorAlmacen> {
    for sufijo in ["", WAL, SHM, DIARIO] {
        borrar(&con_sufijo(ruta, sufijo))?;
    }
    Ok(())
}

/// Deja libre el nombre de una copia y comprueba que se pueda crear ahí.
fn despejar(copia: &Path) -> Result<(), ErrorAlmacen> {
    borrar_base(copia)?;
    let probar = opciones_privadas().create_new(true).open(copia);
    probar.map_err(|e| sin_permiso(e, carpeta_de(copia)))?;
    borrar(copia)
}

pub(crate) fn borrar(ruta: &Path) -> Result<(), ErrorAlmacen> {
    match fs::remove_file(ruta) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// `<ruta><sufijo>`, o con `-2`, `-3`… si ya está ocupado. Lo ocupa también un -wal, -shm o
/// diario que haya quedado solo: SQLite lo aplicaría sobre la copia.
fn nombre_libre(ruta: &Path, sufijo: &str) -> Result<PathBuf, ErrorAlmacen> {
    let primero = con_sufijo(ruta, sufijo);
    let mut libre = primero.clone();
    let mut n = 2;
    let ocupado = |libre: &Path| {
        for sufijo in ["", WAL, SHM, DIARIO] {
            match sin_ocupar(&con_sufijo(libre, sufijo)) {
                Err(ErrorAlmacen::DestinoExiste) => return Ok(true),
                otro => otro?,
            }
        }
        Ok::<_, ErrorAlmacen>(false)
    };
    while ocupado(&libre)? {
        libre = con_sufijo(&primero, &format!("-{n}"));
        n += 1;
    }
    Ok(libre)
}

pub(crate) fn con_sufijo(ruta: &Path, sufijo: &str) -> PathBuf {
    let mut nombre = OsString::from(ruta);
    nombre.push(sufijo);
    nombre.into()
}

fn carpeta_de(ruta: &Path) -> &Path {
    match ruta.parent() {
        Some(carpeta) if !carpeta.as_os_str().is_empty() => carpeta,
        _ => Path::new("."),
    }
}

/// Una carpeta que ya existía no se cambia: puede ser de la persona y tener otras cosas.
pub(crate) fn crear_carpeta(carpeta: &Path) -> io::Result<()> {
    let mut constructor = fs::DirBuilder::new();
    constructor.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut constructor, 0o700);
    constructor.create(carpeta)
}

fn opciones_privadas() -> OpenOptions {
    let mut opciones = OpenOptions::new();
    opciones.read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opciones, 0o600);
    opciones
}

pub(crate) fn solo_del_dueno(ruta: &Path) -> Result<(), ErrorAlmacen> {
    #[cfg(unix)]
    if ruta.try_exists()? {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(ruta, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = ruta;
    Ok(())
}

/// Sin esto, tras un corte de luz el nombre nuevo podría no estar en el disco.
pub(crate) fn sincronizar_carpeta(ruta: &Path) -> Result<(), ErrorAlmacen> {
    #[cfg(unix)]
    File::open(carpeta_de(ruta))?.sync_all()?;
    #[cfg(not(unix))]
    let _ = ruta;
    Ok(())
}

#[cfg(test)]
#[path = "pruebas_migracion.rs"]
mod pruebas;
