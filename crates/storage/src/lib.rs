//! Datos locales en SQLite. Contrato: docs/contrato.md

mod archivo;
mod borradores;
mod clientes;
mod documentos;
mod empresas;
mod envios;
mod folios;
mod inicial;
mod llaves;
mod pausa;
mod planillas;
mod reloj;
mod repeticiones;
mod testigo;
mod usuarios;

use std::collections::HashMap;
use std::fmt;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use getfactura_domain::envio::Hecho;
use getfactura_domain::{ErrorValidacion, Ficha};
use getfactura_fiscal::{ErrorFiscal, Tipo};
use rusqlite::{Connection, ErrorCode, Row, Transaction, TransactionBehavior, ffi};
use time::OffsetDateTime;

pub use archivo::{EmpresaRespaldada, Restaurado, Resumen};
pub use borradores::Borrador;
pub use clientes::Cliente;
pub use documentos::{AnuladoPor, Corrige, Documento, Emision};
pub use empresas::Empresa;
pub use envios::{Anotado, Momento, Tarea};
pub use folios::Rango;
pub use inicial::Inicial;
pub use llaves::{ArchivoDeLlave, Llave, Llavero};
pub use pausa::{Conocido, Pausa};
pub use planillas::{
    Carga, CargaAnterior, Descartados, PlanillaCreada, PorCrear, Revision, Situacion,
};
pub use reloj::ahora_local;
pub use repeticiones::{Creado, Repeticion};
pub use testigo::UltimoFolio;
pub use usuarios::{Sesion, TipoSesion, Usuario};

use archivo::Candado;
use testigo::Motivo;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ErrorAlmacen {
    #[error("No se encontró.")]
    NoEncontrado,
    #[error("getfactura ya tiene una cuenta.")]
    YaConfigurado,
    #[error("Ese usuario ya está ocupado.")]
    UsuarioOcupado,
    #[error("Ese usuario no existe.")]
    UsuarioNoExiste,
    #[error("Ya hay un cliente con ese identificador.")]
    ClienteRepetido,
    #[error("Ese cliente no existe.")]
    ClienteInvalido,
    #[error("La empresa no puede quedar sin dueño.")]
    UltimoDueno,
    #[error("Alguien cambió este dato antes. Vuelve a abrirlo.")]
    VersionDesactualizada,
    #[error("Esa clave de repetición ya se usó con otros datos.")]
    ClaveConOtroCuerpo,
    #[error("Tu primer borrador es de otro país. Elige ese mismo país para la empresa.")]
    OtroPais,
    #[error("Este borrador no se puede editar en su estado actual.")]
    NoEditable,
    #[error(
        "Los datos son de una versión más nueva de getfactura (datos {base}, programa {programa}). Actualiza el programa."
    )]
    BaseMasNueva { base: u32, programa: u32 },
    #[error("El archivo no es de getfactura.")]
    NoEsGetfactura,
    #[error("Otro getfactura está usando estos datos. Ciérralo primero.")]
    EnUso,
    #[error("El archivo de destino ya existe.")]
    DestinoExiste,
    #[error("El respaldo está dañado.")]
    RespaldoDanado,
    /// La planilla trae errores: el primero.
    #[error("{0}")]
    PlanillaInvalida(String),
    #[error("Lo que se iba a crear cambió. Revisa la planilla otra vez.")]
    PlanillaCambio,
    #[error("Todo lo de esta planilla ya se cargó antes.")]
    PlanillaRepetida,
    /// Un dato del documento que la persona puede corregir. El código es el campo.
    #[error("{0}")]
    Invalido(ErrorValidacion),
    /// No se emite hasta `reanudar`: `Almacen::pausa` dice por qué y qué hace falta.
    #[error("Falta decir el último folio que usaste antes de hacer documentos.")]
    EnPausa,
    /// Quedó guardado, pero nadie lo ve hasta terminarlo: basta repetir con la misma clave. Trae
    /// el detalle, solo para el registro.
    #[error(
        "No se pudo terminar. Revisa que quede espacio en el disco y vuelve a intentarlo: no se \
         hará dos veces."
    )]
    SinTerminar(String),
    /// Un envío que no se puede pedir o hacer así como está.
    #[error("{0}")]
    NoSeEnvia(&'static str),
    #[error("Los documentos se prueban aparte: estos son los datos de tu negocio.")]
    BaseNormal,
    #[error("No quedan folios de {}. Pide más.", .0.nombre().to_lowercase())]
    SinFolios(Tipo),
    #[error(
        "Otra empresa de esta base ya tiene folios con ese RUT. Los folios son del RUT: haz los \
         documentos desde esa empresa."
    )]
    FoliosDeOtraEmpresa,
    #[error("El RUT ya no se puede cambiar: esta empresa tiene folios con él.")]
    IdentificadorConFolios,
    /// El testigo está y el equipo no deja leerlo: sin él, el mínimo para reanudar no se sabe.
    #[error(
        "No se pudo leer el último folio anotado en este equipo, y sin él podrían repetirse. \
         Revisa los permisos de la carpeta de datos y vuelve a intentarlo."
    )]
    TestigoNoSeLee,
    /// No se hizo nada y el folio sigue libre. Trae el detalle, solo para el registro.
    #[error(
        "No se pudo anotar el folio en este equipo, y sin eso el documento no se hace. Revisa los \
         permisos y el espacio de la carpeta de datos y vuelve a intentarlo."
    )]
    TestigoNoSeEscribe(String),
    /// Falta la llave maestra, está dañada o no es la de esta base. El texto es fijo: así no puede
    /// traer una ruta ni nada de la llave.
    #[error("{0}")]
    LlaveNoSirve(&'static str),
    /// Una nota no calza con lo que corrige: es del total, no de un ítem.
    #[error("{0}")]
    MontoNoCalza(String),
    /// Texto para la persona: qué pasa y cómo arreglarlo. Puede traer una ruta.
    #[error("{0}")]
    NoSePuede(String),
    /// El disco se llenó. Trae el detalle, solo para el registro.
    #[error("No queda espacio en el disco. Libera espacio y vuelve a intentarlo.")]
    SinEspacio(String),
    /// No se pudo leer o escribir. Trae el detalle, solo para el registro.
    #[error("No se pudo usar el disco. Revisa que esté bien y que le quede espacio.")]
    DiscoNoResponde(String),
    /// Solo para el registro: nunca se muestra a la persona.
    #[error("Falla interna de los datos: {0}")]
    Interno(String),
}

impl ErrorAlmacen {
    /// Para el registro: lo que se sabe de la falla.
    fn detalle(self) -> String {
        match self {
            ErrorAlmacen::SinEspacio(detalle)
            | ErrorAlmacen::DiscoNoResponde(detalle)
            | ErrorAlmacen::SinTerminar(detalle)
            | ErrorAlmacen::TestigoNoSeEscribe(detalle)
            | ErrorAlmacen::Interno(detalle) => detalle,
            otro => otro.to_string(),
        }
    }
}

impl From<rusqlite::Error> for ErrorAlmacen {
    fn from(error: rusqlite::Error) -> Self {
        let detalle = error.to_string();
        let sin_memoria = error
            .sqlite_error()
            .is_some_and(|e| e.extended_code.get() == ffi::SQLITE_IOERR_NOMEM);
        match error.sqlite_error_code() {
            Some(ErrorCode::DiskFull) => ErrorAlmacen::SinEspacio(detalle),
            // SQLite cuenta esta como falla del disco, y no lo es.
            Some(ErrorCode::SystemIoFailure) if !sin_memoria => {
                ErrorAlmacen::DiscoNoResponde(detalle)
            }
            _ => ErrorAlmacen::Interno(detalle),
        }
    }
}

impl From<ErrorFiscal> for ErrorAlmacen {
    fn from(error: ErrorFiscal) -> Self {
        let campo = |codigo| {
            ErrorAlmacen::Invalido(ErrorValidacion {
                codigo,
                mensaje: error.to_string(),
            })
        };
        match error {
            ErrorFiscal::Fecha(_) => campo("fecha"),
            ErrorFiscal::Letras => campo("texto"),
            _ => ErrorAlmacen::Interno(error.to_string()),
        }
    }
}

impl From<std::io::Error> for ErrorAlmacen {
    fn from(error: std::io::Error) -> Self {
        let detalle = error.to_string();
        // EIO: la biblioteca no le pone nombre. Es 5 en Linux y en Mac.
        let no_responde = cfg!(unix) && error.raw_os_error() == Some(5);
        match error.kind() {
            ErrorKind::StorageFull => ErrorAlmacen::SinEspacio(detalle),
            // Un cupo agotado se dice igual que cuando lo nota SQLite.
            ErrorKind::QuotaExceeded => ErrorAlmacen::DiscoNoResponde(detalle),
            _ if no_responde => ErrorAlmacen::DiscoNoResponde(detalle),
            _ => ErrorAlmacen::Interno(detalle),
        }
    }
}

/// La base abierta. Mientras existe, nadie más puede abrirla.
#[derive(Debug)]
pub struct Almacen {
    // El orden importa: la conexión se cierra antes de soltar el candado.
    con: Mutex<Connection>,
    _candado: Candado,
    /// Solo en una base de prueba.
    prueba: Option<Prueba>,
}

/// Lo que una base de prueba tiene fuera de su archivo.
struct Prueba {
    llavero: Box<dyn Llavero>,
    /// La ruta real de la base: de ella sale el lugar del testigo.
    ruta: PathBuf,
    /// Se toma siempre después de la conexión.
    estado: Mutex<EstadoDePrueba>,
}

#[derive(Default)]
struct EstadoDePrueba {
    pausa: Option<Motivo>,
    /// Ya está en la base, y falta que el testigo diga «listo».
    sin_terminar: Option<Pendiente>,
    /// Los documentos con una conexión abierta por este programa, y su salida.
    en_curso: HashMap<String, [u8; 16]>,
    /// El que quedó en `enviando` sin que se abriera la conexión.
    no_salio: Option<String>,
    /// Lo que marcaba el reloj la última vez que se guardó. `None`: no se ha mirado.
    andando: Option<Duration>,
    /// El disco o la base fallan: hasta entonces no toca nada.
    quieto_hasta: Duration,
    /// Los que fallaron. Va aparte de la base, que puede ser justo lo que no se deja escribir.
    esperan: HashMap<String, Espera>,
    /// Lo que contestaron al enviar y no se pudo guardar. Se guarda apenas se pueda.
    sin_guardar: Vec<SinGuardar>,
}

struct Espera {
    /// Los intentos seguidos que lleva.
    van: u32,
    hasta: Duration,
}

struct SinGuardar {
    documento_id: String,
    empresa_id: String,
    hecho: Hecho,
    dicho: String,
    hora: OffsetDateTime,
}

enum Pendiente {
    /// Nadie ve este documento hasta entonces.
    Documento(String),
    /// La salida de uno que ya se veía.
    Envio,
}

impl Prueba {
    fn estado(&self) -> MutexGuard<'_, EstadoDePrueba> {
        self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Escribe el «listo» que haya quedado pendiente. Sin él no sale nada nuevo.
    fn terminar(&self, con: &Connection, estado: &mut EstadoDePrueba) -> Result<(), ErrorAlmacen> {
        if estado.sin_terminar.is_some() {
            testigo::terminar(con, &self.ruta)
                .map_err(|error| ErrorAlmacen::SinTerminar(error.detalle()))?;
            estado.sin_terminar = None;
        }
        Ok(())
    }
}

impl fmt::Debug for Prueba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Prueba(..)")
    }
}

impl Almacen {
    fn con(&self) -> MutexGuard<'_, Connection> {
        // Si un hilo cayó a medias, su transacción ya se deshizo: la conexión sigue sana.
        self.con.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn prueba(&self) -> Result<&Prueba, ErrorAlmacen> {
        self.prueba.as_ref().ok_or(ErrorAlmacen::BaseNormal)
    }

    /// La conexión, y el documento que todavía no se puede mostrar, si hay.
    fn con_y_oculto(&self) -> (MutexGuard<'_, Connection>, Option<String>) {
        let con = self.con();
        let oculto = self.prueba.as_ref().and_then(|prueba| {
            let mut estado = prueba.estado();
            // Si no se puede terminar, lo demás se ve igual.
            let _ = prueba.terminar(&con, &mut estado);
            match &estado.sin_terminar {
                Some(Pendiente::Documento(id)) => Some(id.clone()),
                _ => None,
            }
        });
        (con, oculto)
    }

    fn escribir<T>(
        &self,
        tarea: impl FnOnce(&Transaction) -> Result<T, ErrorAlmacen>,
    ) -> Result<T, ErrorAlmacen> {
        escribir_en(&mut self.con(), tarea)
    }
}

fn escribir_en<T>(
    con: &mut Connection,
    tarea: impl FnOnce(&Transaction) -> Result<T, ErrorAlmacen>,
) -> Result<T, ErrorAlmacen> {
    let tx = con.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let valor = tarea(&tx)?;
    tx.commit()?;
    Ok(valor)
}

/// Una página de una lista.
#[derive(Debug, Clone, PartialEq)]
pub struct Pagina<T> {
    pub datos: Vec<T>,
    pub hay_mas: bool,
}

const POR_PAGINA: usize = 50;

/// Para `LIMIT`: uno de más, que dice si hay otra página.
const LIMITE: i64 = POR_PAGINA as i64 + 1;

fn desde_fila(pagina: u32) -> i64 {
    i64::from(pagina.saturating_sub(1)) * POR_PAGINA as i64
}

impl<T> Pagina<T> {
    fn cortar(mut datos: Vec<T>) -> Pagina<T> {
        let hay_mas = datos.len() > POR_PAGINA;
        datos.truncate(POR_PAGINA);
        Pagina { datos, hay_mas }
    }
}

fn leer_ficha(fila: &Row) -> rusqlite::Result<Ficha> {
    Ok(Ficha {
        identificador: fila.get("identificador")?,
        nombre: fila.get("nombre")?,
        actividad: fila.get("actividad")?,
        direccion: fila.get("direccion")?,
        localidad: fila.get("localidad")?,
        correo: fila.get("correo")?,
        telefono: fila.get("telefono")?,
    })
}

/// La base trae algo que este programa nunca escribe.
fn no_se_entiende(que: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("la base trae un dato que no se entiende: {que}"))
}

/// Cambia la falla de una restricción por el error que le corresponde.
fn si_repetido(error: ErrorAlmacen) -> impl FnOnce(rusqlite::Error) -> ErrorAlmacen {
    si_restriccion(ffi::SQLITE_CONSTRAINT_UNIQUE, error)
}

fn si_falta_referencia(error: ErrorAlmacen) -> impl FnOnce(rusqlite::Error) -> ErrorAlmacen {
    si_restriccion(ffi::SQLITE_CONSTRAINT_FOREIGNKEY, error)
}

fn si_restriccion(
    codigo: i32,
    error: ErrorAlmacen,
) -> impl FnOnce(rusqlite::Error) -> ErrorAlmacen {
    move |falla| match falla.sqlite_error() {
        Some(e) if e.code == ErrorCode::ConstraintViolation && e.extended_code.get() == codigo => {
            error
        }
        _ => falla.into(),
    }
}

/// Minúsculas, sin tildes y ñ como n, venga la letra en una pieza o en dos (`n` + U+0303).
fn para_buscar(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ý' | 'ÿ' => 'y',
            'ñ' => 'n',
            'ç' => 'c',
            otra => otra,
        })
        .collect()
}

/// Lo que se busca: por nombre, y por identificador sin puntos.
struct Busqueda {
    nombre: String,
    identificador: String,
}

impl Busqueda {
    fn nueva(texto: &str) -> Busqueda {
        let nombre = para_buscar(texto.trim());
        Busqueda {
            identificador: nombre.replace('.', ""),
            nombre,
        }
    }
}

/// Dice si un texto trae lo que se busca, con las reglas de las listas. Con nada que buscar, todos.
pub fn calza(buscar: &str) -> impl Fn(&str) -> bool {
    let buscado = Busqueda::nueva(buscar).nombre;
    move |texto| para_buscar(texto).contains(&buscado)
}

/// Condición para la tabla `clientes c`, con `:nombre` e `:identificador`.
/// `instr` compara tal cual: `%` y `_` no tienen nada de especial.
const COINCIDE: &str = "(instr(c.nombre_busqueda, :nombre) > 0
     OR (:identificador <> '' AND instr(lower(c.identificador), :identificador) > 0))";

#[cfg(test)]
mod pruebas_comun;

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io;

    /// Solo se habla del espacio o del disco cuando de verdad son ellos.
    #[test]
    fn cada_falla_del_disco_se_reconoce_y_ninguna_otra() {
        let de_sqlite = |codigo| {
            let falla = ffi::Error::new(codigo);
            ErrorAlmacen::from(rusqlite::Error::SqliteFailure(falla, None))
        };
        let lleno = |error| matches!(error, ErrorAlmacen::SinEspacio(_));
        let no_responde = |error| matches!(error, ErrorAlmacen::DiscoNoResponde(_));
        let otra = |error| matches!(error, ErrorAlmacen::Interno(_));
        assert!(lleno(de_sqlite(ffi::SQLITE_FULL)));
        assert!(lleno(io::Error::from(ErrorKind::StorageFull).into()));
        for codigo in [
            ffi::SQLITE_IOERR,
            ffi::SQLITE_IOERR_READ,
            ffi::SQLITE_IOERR_WRITE,
        ] {
            assert!(no_responde(de_sqlite(codigo)), "{codigo}");
        }
        assert!(no_responde(
            io::Error::from(ErrorKind::QuotaExceeded).into()
        ));
        #[cfg(unix)]
        assert!(no_responde(io::Error::from_raw_os_error(5).into()));
        for codigo in [
            ffi::SQLITE_IOERR_NOMEM,
            ffi::SQLITE_NOMEM,
            ffi::SQLITE_CANTOPEN,
            ffi::SQLITE_READONLY,
            ffi::SQLITE_CORRUPT,
            ffi::SQLITE_BUSY,
        ] {
            assert!(otra(de_sqlite(codigo)), "{codigo}");
        }
        for tipo in [
            ErrorKind::PermissionDenied,
            ErrorKind::NotFound,
            ErrorKind::OutOfMemory,
        ] {
            assert!(otra(io::Error::from(tipo).into()), "{tipo}");
        }
    }
}
