//! La hora del equipo. La biblioteca de fechas no lee el huso con varios hilos, y lanzar `date` en
//! iPhone no se puede: se le pregunta a SQLite, que lo lee del sistema.
use rusqlite::Connection;
use time::{OffsetDateTime, UtcOffset};

use crate::ErrorAlmacen;

/// Con el huso de este equipo: de ahí sale qué día es hoy. Sin huso es error, no se supone uno.
pub fn ahora_local() -> Result<OffsetDateTime, ErrorAlmacen> {
    let ahora = OffsetDateTime::now_utc();
    let segundos: i32 = Connection::open_in_memory()?.query_row(
        "SELECT strftime('%s', ?1, 'unixepoch', 'localtime') - ?1",
        [ahora.unix_timestamp()],
        |f| f.get(0),
    )?;
    let huso = UtcOffset::from_whole_seconds(segundos)
        .map_err(|error| ErrorAlmacen::Interno(error.to_string()))?;
    Ok(ahora.to_offset(huso))
}
