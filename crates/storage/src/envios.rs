//! El envío de los documentos de prueba: qué toca hacer, qué se guarda antes de salir y qué queda
//! de cada respuesta. Aquí no hay red. Contrato del envío, secciones 4 y 5.

use std::time::Duration;

use getfactura_domain::envio::{AlEnviar, Estado, Hecho, Motivo, NoVa, Seguimiento, Toca, espera};
use getfactura_fiscal::{Enviable, ErrorFiscal, sobre};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, named_params, params};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, PrimitiveDateTime};

use crate::archivo::al_azar;
use crate::documentos::abrir_certificado;
use crate::empresas::buscar_empresa;
use crate::folios::{asegurar_certificado, azar, la_llave_no_abre};
use crate::testigo::{self, Situacion};
use crate::{
    Almacen, ErrorAlmacen, Espera, EstadoDePrueba, Pendiente, Prueba, SinGuardar, escribir_en,
    no_se_entiende,
};

/// Cada cuánto se guarda lo que ha andado el programa, si no pasa nada más.
const CADA: i64 = 60_000;

/// Lo que se espera si falla el disco o la base.
const QUIETO: Duration = Duration::from_secs(60);

/// Lo más que se guarda de cada respuesta, en letras.
const LARGO: usize = 16_000;

const SOBRE_DANADO: &str = "El envío guardado de este documento está dañado: no puede salir.";
const DOCUMENTO_DANADO: &str = "Este documento está dañado en la base: no puede salir.";

/// Cuándo pasa algo.
#[derive(Debug, Clone, Copy)]
pub struct Momento {
    /// La hora, para la historia. Nada se decide con ella.
    pub hora: OffsetDateTime,
    /// Lo que marca un reloj que no salta, desde cualquier punto: `Instant`, por ejemplo.
    pub andando: Duration,
}

/// Algo que hacer con un documento. Vale solo para la salida en que estaba.
#[derive(Debug, Clone, PartialEq)]
pub struct Tarea {
    pub empresa_id: String,
    pub documento_id: String,
    pub toca: Toca,
    salida: Option<[u8; 16]>,
}

/// Una línea de la historia de un documento.
#[derive(Debug, Clone, PartialEq)]
pub struct Anotado {
    /// `pedido`, `sale`, `respuesta`, `contradice`, `tarde`, `corte`, `copia`, `demora`, `no_sale`,
    /// `pide_otro` u `otro_sobre`.
    pub hecho: String,
    /// Cómo quedó.
    pub estado: Estado,
    pub track_id: Option<u64>,
    /// Lo que contestaron, sin secretos.
    pub dicho: String,
    /// Si esa salida la pidió la persona después de la primera.
    pub a_mano: bool,
    pub creado_en: i64,
}

impl Almacen {
    /// Cómo va un documento, y todo lo que le ha pasado.
    pub fn envio(
        &self,
        empresa_id: &str,
        documento_id: &str,
    ) -> Result<(Seguimiento, Vec<Anotado>), ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        // Si no se puede, se ve igual lo que hay.
        let _ = poner_al_dia(con, estado, None);
        let ahora = leer(con, empresa_id, documento_id, andado(con)?)?.seguimiento;
        let historia = con
            .prepare("SELECT * FROM envio_historia WHERE documento_id = ?1 ORDER BY id")?
            .query_map([documento_id], |f| Ok(leer_anotado(f)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok((ahora, historia.into_iter().collect::<Result<_, _>>()?))
    }

    /// Los documentos de la empresa con un envío que no se puede leer. No salen ni se pregunta por
    /// ellos, y no frenan a los demás. La salida es recuperar un respaldo bueno.
    pub fn envios_ilegibles(&self, empresa_id: &str) -> Result<Vec<String>, ErrorAlmacen> {
        self.prueba()?;
        let con = &self.con();
        let reloj = andado(con)?;
        let todos: Vec<String> = con
            .prepare("SELECT documento_id FROM envios WHERE empresa_id = ?1 ORDER BY rowid")?
            .query_map([empresa_id], |f| f.get(0))?
            .collect::<Result<_, _>>()?;
        let mut ilegibles = Vec::new();
        for id in todos {
            if leer_o_ilegible(con, empresa_id, &id, reloj)?.is_err() {
                ilegibles.push(id);
            }
        }
        Ok(ilegibles)
    }

    /// La persona pide enviarlo, o reintentar. No sale todavía: para reintentar, antes se pregunta.
    pub fn pedir_envio(
        &self,
        empresa_id: &str,
        documento_id: &str,
        momento: Momento,
    ) -> Result<Seguimiento, ErrorAlmacen> {
        self.pedir(empresa_id, documento_id, false, momento)
    }

    /// Reintentar con un sobre nuevo, armado a la hora en que salga. Solo si rechazaron el último.
    pub fn pedir_otro_sobre(
        &self,
        empresa_id: &str,
        documento_id: &str,
        momento: Momento,
    ) -> Result<Seguimiento, ErrorAlmacen> {
        self.pedir(empresa_id, documento_id, true, momento)
    }

    fn pedir(
        &self,
        empresa_id: &str,
        documento_id: &str,
        otro_sobre: bool,
        momento: Momento,
    ) -> Result<Seguimiento, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        prueba.preparar_envio(con, estado, momento)?;
        if estado.pausa.is_some() {
            return Err(ErrorAlmacen::EnPausa);
        }
        let ahora = guardando(con, estado, momento, |tx, reloj| {
            let fila = leer(tx, empresa_id, documento_id, reloj)?;
            if fila.es_boleta {
                return Err(ErrorAlmacen::NoSeEnvia(
                    "Las boletas todavía no se pueden enviar.",
                ));
            }
            if otro_sobre && fila.seguimiento.estado != Estado::EnvioRechazado {
                return Err(ErrorAlmacen::NoSeEnvia(
                    "Se arma otro sobre solo si rechazaron el anterior.",
                ));
            }
            let ahora = fila
                .seguimiento
                .siguiente(Hecho::Pidio)
                .map_err(|_| ErrorAlmacen::NoSeEnvia("Así como está, no se puede enviar."))?;
            if ahora != fila.seguimiento {
                guardar(tx, &fila, ahora, reloj, momento.hora)?;
                anotar(tx, &fila, "pedido", ahora, "", momento.hora)?;
            }
            if otro_sobre && !fila.otro_sobre {
                tx.execute(
                    "UPDATE envios SET otro_sobre = 1 WHERE documento_id = ?1",
                    [documento_id],
                )?;
                anotar(tx, &fila, "pide_otro", ahora, "", momento.hora)?;
            }
            Ok((ahora, ahora != fila.seguimiento))
        })?;
        if ahora.1 {
            estado.esperan.remove(documento_id);
        }
        Ok(ahora.0)
    }

    /// Lo próximo que hay que hacer, si ya es hora: enviar uno o preguntar por él. En pausa, solo
    /// preguntar.
    pub fn que_toca(&self, momento: Momento) -> Result<Option<Tarea>, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        if momento.andando < estado.quieto_hasta {
            return Ok(None);
        }
        let toca = prueba.que_toca(con, estado, momento);
        if toca.is_err() {
            estado.quieto_hasta = momento.andando + QUIETO;
        }
        toca
    }

    /// «Preguntar ahora», sin esperar. También por lo que no sigue solo.
    pub fn preguntar_ahora(
        &self,
        empresa_id: &str,
        documento_id: &str,
        momento: Momento,
    ) -> Result<Tarea, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        prueba.preparar_envio(con, estado, momento)?;
        let reloj = estado.reloj(con, momento)?;
        let fila = leer(con, empresa_id, documento_id, reloj)?;
        match fila.seguimiento.pregunta() {
            Toca::Nada => Err(ErrorAlmacen::NoSeEnvia(
                "Este documento no ha salido: no hay por qué preguntar.",
            )),
            toca => Ok(fila.tarea(toca)),
        }
    }

    /// Lo que se necesita para preguntar por un documento. No sale.
    pub fn sobre(&self, tarea: &Tarea, momento: Momento) -> Result<Enviable, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        prueba.preparar_envio(con, estado, momento)?;
        guardando(con, estado, momento, |tx, reloj| {
            let fila = leer(tx, &tarea.empresa_id, &tarea.documento_id, reloj)?;
            match leer_sobre(tx, &fila) {
                Ok(Some(enviable)) => Ok(enviable),
                // Para preguntar bastan los datos del documento: no hacen falta los mismos bytes.
                Err(ErrorAlmacen::NoSeEnvia(_)) => armar_sobre(tx, prueba, &fila, momento.hora),
                Ok(None) => asegurar_sobre(tx, prueba, &fila, momento.hora),
                Err(error) => Err(error),
            }
        })
        .inspect_err(|error| no_pudo(con, estado, tarea, error, momento))
    }

    /// Guarda la intención de enviarlo: el sobre exacto, su huella, `enviando` y una marca nueva,
    /// que también va al testigo. Solo si todo quedó, devuelve los bytes: recién ahí se abre la
    /// conexión. La tarea que devuelve es la que hay que contestar.
    ///
    /// Si lo guardado está dañado, ese documento queda `detenido`. Si falla otra cosa, espera cada
    /// vez más. En los dos casos `que_toca` sigue con los demás.
    pub fn salir(
        &self,
        tarea: &Tarea,
        momento: Momento,
    ) -> Result<(Tarea, Enviable), ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        prueba
            .salir(con, estado, tarea, momento)
            .inspect_err(|error| no_pudo(con, estado, tarea, error, momento))
    }

    /// Guarda lo que contestaron a una tarea: `AlEnviar`, `DelEnvio`, `DelDocumento` o
    /// `NoSeEntendio`. También en pausa.
    ///
    /// `dicho` va sin la semilla, el token ni la cookie; si trae un `TOKEN=`, lo que sigue se tapa.
    ///
    /// Si no se puede guardar, ese documento espera cada vez más. Lo que contestaron al enviar no
    /// se pierde: se guarda apenas se pueda, sin llamar otra vez.
    pub fn contestaron(
        &self,
        tarea: &Tarea,
        hecho: Hecho,
        dicho: &str,
        momento: Momento,
    ) -> Result<Seguimiento, ErrorAlmacen> {
        let prueba = self.prueba()?;
        let con = &mut self.con();
        let estado = &mut prueba.estado();
        let dicho: String = tapar_token(dicho).chars().take(LARGO).collect();
        let id = &tarea.documento_id;
        let calza = matches!(
            (tarea.toca, hecho),
            (Toca::Enviar, Hecho::AlEnviar(_))
                | (Toca::PreguntarPorEnvio(_), Hecho::DelEnvio(_))
                | (Toca::PreguntarPorDocumento, Hecho::DelDocumento(_))
                | (
                    Toca::PreguntarPorEnvio(_) | Toca::PreguntarPorDocumento,
                    Hecho::NoSeEntendio
                )
        );
        let guardado = if calza {
            prueba.contestaron(con, estado, tarea, hecho, &dicho, momento)
        } else {
            Err(ErrorAlmacen::Interno(
                "esa respuesta no es de esa pregunta".into(),
            ))
        };
        guardado.inspect_err(|error| {
            if tarea.toca == Toca::Enviar
                && tarea.salida.is_some()
                && estado.en_curso.get(id) == tarea.salida.as_ref()
            {
                if calza {
                    estado.sin_guardar.retain(|sin| sin.documento_id != *id);
                    estado.sin_guardar.push(SinGuardar {
                        documento_id: id.clone(),
                        empresa_id: tarea.empresa_id.clone(),
                        hecho,
                        dicho,
                        hora: momento.hora,
                    });
                } else {
                    // Queda como si se hubiera cortado.
                    estado.en_curso.remove(id);
                }
            }
            no_pudo(con, estado, tarea, error, momento);
        })
    }
}

/// Tapa lo que sigue a cada `TOKEN=`, con o sin espacios o comillas, hasta donde puede llegar un valor.
fn tapar_token(dicho: &str) -> String {
    let blanco = |c: char| c.is_whitespace() || matches!(c, '"' | '\'');
    // Del mismo largo que `dicho`, byte por byte.
    let mayusculas = dicho.to_ascii_uppercase();
    let mut tapado = String::with_capacity(dicho.len());
    let mut desde = 0;
    while let Some(lugar) = mayusculas[desde..].find("TOKEN") {
        let sigue = desde + lugar + "TOKEN".len();
        let resto = dicho[sigue..].trim_start_matches(blanco);
        let Some(resto) = resto.strip_prefix('=') else {
            tapado.push_str(&dicho[desde..sigue]);
            desde = sigue;
            continue;
        };
        let valor = resto.trim_start_matches(blanco);
        let fin = |c: char| blanco(c) || matches!(c, ';' | '<' | '>' | '&');
        let largo = valor.find(fin).unwrap_or(valor.len());
        let empieza = dicho.len() - valor.len();
        tapado.push_str(&dicho[desde..empieza]);
        if largo > 0 {
            tapado.push_str("[tapado]");
        }
        desde = empieza + largo;
    }
    tapado.push_str(&dicho[desde..]);
    tapado
}

/// El azar de una espera.
#[cfg(not(test))]
fn azar_de_espera() -> Result<u32, ErrorAlmacen> {
    Ok(u32::from_le_bytes(al_azar()?))
}

#[cfg(test)]
use pruebas::azar_de_espera;

impl Prueba {
    fn que_toca(
        &self,
        con: &mut Connection,
        estado: &mut EstadoDePrueba,
        momento: Momento,
    ) -> Result<Option<Tarea>, ErrorAlmacen> {
        self.preparar_envio(con, estado, momento)?;
        let en_pausa = estado.pausa.is_some();
        loop {
            let reloj = estado.reloj(con, momento)?;
            let uno: Option<(String, String)> = con
                .prepare(
                    "SELECT empresa_id, documento_id FROM envios AS e
                     WHERE (estado IN ('por_enviar', 'sin_saber', 'recibido') OR reintento = 1)
                         AND sigue <= :reloj AND NOT (estado = 'por_enviar' AND (:pausa
                             OR EXISTS (SELECT 1 FROM envios
                                 WHERE empresa_id = e.empresa_id AND estado = 'enviando')))
                     ORDER BY sigue, rowid",
                )?
                .query_map(named_params! {":reloj": reloj, ":pausa": en_pausa}, |f| {
                    Ok((f.get(0)?, f.get(1)?))
                })?
                .find(
                    |uno: &Result<(String, String), rusqlite::Error>| match uno {
                        Ok((_, id)) => !estado.espera(id.as_str(), momento),
                        Err(_) => true,
                    },
                )
                .transpose()?;
            let Some((empresa_id, documento_id)) = uno else {
                return Ok(None);
            };
            let Ok(fila) = leer(con, &empresa_id, &documento_id, reloj) else {
                // Está dañada, y no se sabe ni qué toca: que sigan los demás.
                estado.esperar(con, &documento_id, momento);
                continue;
            };
            let toca = fila.seguimiento.toca();
            if toca != Toca::Nada {
                return Ok(Some(fila.tarea(toca)));
            }
            // Se le acabó el tiempo esperando un resultado.
            let anotado = guardando(con, estado, momento, |tx, reloj| {
                guardar(tx, &fila, fila.seguimiento, reloj, momento.hora)
            });
            if anotado.is_err() {
                estado.esperar(con, &documento_id, momento);
            }
        }
    }

    fn contestaron(
        &self,
        con: &mut Connection,
        estado: &mut EstadoDePrueba,
        tarea: &Tarea,
        hecho: Hecho,
        dicho: &str,
        momento: Momento,
    ) -> Result<Seguimiento, ErrorAlmacen> {
        let id = &tarea.documento_id;
        // Lo que se supo se guarda aunque falte un «listo».
        let _ = self.terminar(con, estado);
        let _ = self.mirar_si_es_copia(con, estado);
        poner_al_dia(con, estado, Some(momento.hora))?;
        // Vale aunque la base se haya cambiado por una anterior a esa salida.
        let en_curso = estado.en_curso.get(id).copied();
        let van = estado.van(con, id);
        let (ahora, vigente) = guardando(con, estado, momento, |tx, reloj| {
            let mut fila = leer(tx, &tarea.empresa_id, id, reloj)?;
            fila.intentos = van;
            let antes = fila.seguimiento;
            let vigente = if tarea.toca == Toca::Enviar {
                en_curso.is_some() && en_curso == tarea.salida
            } else {
                fila.salida == tarea.salida && antes.pregunta() == tarea.toca
            };
            if !vigente {
                anotar(tx, &fila, "tarde", antes, dicho, momento.hora)?;
                return Ok((antes, false));
            }
            match antes.siguiente(hecho) {
                Ok(ahora) => {
                    guardar(tx, &fila, ahora, reloj, momento.hora)?;
                    if ahora != antes {
                        anotar(tx, &fila, "respuesta", ahora, dicho, momento.hora)?;
                    }
                    Ok((ahora, true))
                }
                Err(NoVa::Contradice) => {
                    anotar(tx, &fila, "contradice", antes, dicho, momento.hora)?;
                    Ok((antes, true))
                }
                Err(NoVa::NoSeEnvia) => Err(ErrorAlmacen::Interno("no era una respuesta".into())),
            }
        })?;
        if vigente {
            estado.esperan.remove(id);
        }
        if tarea.toca == Toca::Enviar && en_curso == tarea.salida {
            estado.en_curso.remove(id);
        }
        Ok(ahora)
    }

    fn salir(
        &self,
        con: &mut Connection,
        estado: &mut EstadoDePrueba,
        tarea: &Tarea,
        momento: Momento,
    ) -> Result<(Tarea, Enviable), ErrorAlmacen> {
        self.preparar_envio(con, estado, momento)?;
        if estado.pausa.is_some() {
            return Err(ErrorAlmacen::EnPausa);
        }
        if tarea.toca != Toca::Enviar {
            return Err(ErrorAlmacen::NoSeEnvia(
                "Así como está, no se puede enviar.",
            ));
        }
        let salida: [u8; 16] = al_azar()?;
        let van = estado.van(con, &tarea.documento_id);
        let enviable = guardando(con, estado, momento, |tx, reloj| {
            let fila = leer(tx, &tarea.empresa_id, &tarea.documento_id, reloj)?;
            let otro = tx
                .prepare("SELECT 1 FROM envios WHERE empresa_id = ?1 AND estado = 'enviando'")?
                .exists([&tarea.empresa_id])?;
            if otro {
                return Err(ErrorAlmacen::NoSeEnvia(
                    "Ya se está enviando un documento de esta empresa.",
                ));
            }
            let ahora = fila
                .seguimiento
                .siguiente(Hecho::Sale)
                .map_err(|_| ErrorAlmacen::NoSeEnvia("Así como está, no se puede enviar."))?;
            if fila.otro_sobre {
                cambiar_sobre(tx, self, &fila, momento.hora)?;
            }
            let enviable = asegurar_sobre(tx, self, &fila, momento.hora)?;
            let fila = Fila {
                salida: Some(salida),
                intentos: van,
                ..fila
            };
            guardar(tx, &fila, ahora, reloj, momento.hora)?;
            anotar(tx, &fila, "sale", ahora, "", momento.hora)?;
            let antes: [u8; 16] = tx.query_row("SELECT marca FROM base", [], |f| f.get(0))?;
            tx.execute("UPDATE base SET marca = ?1", [al_azar::<16>()?])?;
            // El error del testigo habla de folios, y aquí no hay ninguno.
            testigo::preparar_envio(tx, &self.ruta, antes)
                .map_err(|error| ErrorAlmacen::SinTerminar(error.detalle()))?;
            Ok(enviable)
        })?;
        estado.sin_terminar = Some(Pendiente::Envio);
        self.terminar(con, estado).inspect_err(|_| {
            // Nadie abrió la conexión.
            estado.no_salio = Some(tarea.documento_id.clone());
        })?;
        estado.en_curso.insert(tarea.documento_id.clone(), salida);
        estado.esperan.remove(&tarea.documento_id);
        let tarea = Tarea {
            salida: Some(salida),
            ..tarea.clone()
        };
        Ok((tarea, enviable))
    }

    /// Pudieron cambiar la base o el testigo con el programa abierto.
    fn mirar_si_es_copia(
        &self,
        con: &Connection,
        estado: &mut EstadoDePrueba,
    ) -> Result<(), ErrorAlmacen> {
        if !estado.pausa.is_some_and(|motivo| motivo.es_copia())
            && let Situacion::Pausa(motivo) = testigo::mirar(con, &self.ruta)?
        {
            estado.pausa = Some(motivo);
        }
        Ok(())
    }

    /// Antes de mirar o cambiar un envío: nada pendiente y todo al día.
    fn preparar_envio(
        &self,
        con: &mut Connection,
        estado: &mut EstadoDePrueba,
        momento: Momento,
    ) -> Result<(), ErrorAlmacen> {
        self.terminar(con, estado)?;
        self.mirar_si_es_copia(con, estado)?;
        poner_al_dia(con, estado, Some(momento.hora))?;
        if estado.reloj(con, momento)? - andado(con)? >= CADA {
            guardando(con, estado, momento, |_, _| Ok(()))?;
        }
        Ok(())
    }
}

impl EstadoDePrueba {
    /// Lo que ha andado el programa en toda la vida de esta base, en milisegundos.
    fn reloj(&mut self, con: &Connection, momento: Momento) -> Result<i64, ErrorAlmacen> {
        // La primera vez desde que se abrió no se sabe cuánto pasó: no se cuenta.
        let desde = *self.andando.get_or_insert(momento.andando);
        let pasaron = momento.andando.saturating_sub(desde).as_millis();
        Ok(andado(con)?.saturating_add(i64::try_from(pasaron).unwrap_or(i64::MAX)))
    }

    /// Los intentos seguidos de un documento: la base puede no haber podido anotar los últimos.
    fn van(&self, con: &Connection, documento_id: &str) -> u32 {
        let guardados = con.query_row(
            "SELECT intentos FROM envios WHERE documento_id = ?1",
            [documento_id],
            |f| f.get(0),
        );
        let aqui = self.esperan.get(documento_id).map_or(0, |e| e.van);
        aqui.max(guardados.unwrap_or(0))
    }

    /// Falló: hasta que pase un rato, cada vez más largo, no le toca.
    fn esperar(&mut self, con: &Connection, documento_id: &str, momento: Momento) {
        let van = self.van(con, documento_id);
        // Sin azar es la espera más larga, que también vale.
        let azar = azar_de_espera().unwrap_or(0);
        let espera = Espera {
            van: van.saturating_add(1),
            hasta: momento.andando + espera(van, azar),
        };
        self.esperan.insert(documento_id.into(), espera);
    }

    fn espera(&self, documento_id: &str, momento: Momento) -> bool {
        let espera = self.esperan.get(documento_id);
        espera.is_some_and(|e| momento.andando < e.hasta)
    }
}

/// Algo falló con ese documento: que no sea lo primero que toca otra vez.
fn no_pudo(
    con: &mut Connection,
    estado: &mut EstadoDePrueba,
    tarea: &Tarea,
    error: &ErrorAlmacen,
    momento: Momento,
) {
    let danado = match error {
        ErrorAlmacen::NoSeEnvia(por) if [SOBRE_DANADO, DOCUMENTO_DANADO].contains(por) => Some(por),
        ErrorAlmacen::NoEncontrado => return,
        // No era su turno: `que_toca` no lo vuelve a dar. Una pregunta sí la da.
        ErrorAlmacen::NoSeEnvia(_) | ErrorAlmacen::EnPausa if tarea.toca == Toca::Enviar => return,
        _ => None,
    };
    let id = &tarea.documento_id;
    let van = estado.van(con, id);
    estado.esperar(con, id, momento);
    if estado.sin_terminar.is_some() {
        // Ya está en `enviando`: al terminar vuelve a la fila.
        return;
    }
    // En la base, para que cerrar el programa no la pierda. Si no se puede, ya espera igual.
    let _ = guardando(con, estado, momento, |tx, reloj| {
        let mut fila = leer(tx, &tarea.empresa_id, id, reloj)?;
        fila.intentos = van;
        let antes = fila.seguimiento;
        let Some(por) = danado else {
            return guardar(tx, &fila, antes, reloj, momento.hora);
        };
        let ahora = antes
            .siguiente(Hecho::NoPuedeSalir)
            .map_err(|_| no_se_entiende("envío"))?;
        guardar(tx, &fila, ahora, reloj, momento.hora)?;
        if ahora != antes {
            anotar(tx, &fila, "no_sale", ahora, por, momento.hora)?;
        }
        Ok(())
    });
}

/// Una transacción que deja guardado también cuánto ha andado el programa.
fn guardando<T>(
    con: &mut Connection,
    estado: &mut EstadoDePrueba,
    momento: Momento,
    tarea: impl FnOnce(&Transaction, i64) -> Result<T, ErrorAlmacen>,
) -> Result<T, ErrorAlmacen> {
    let reloj = estado.reloj(con, momento)?;
    let hecho = escribir_en(con, |tx| {
        tx.execute("UPDATE base SET andando = ?1", [reloj])?;
        tarea(tx, reloj)
    })?;
    estado.andando = estado.andando.max(Some(momento.andando));
    Ok(hecho)
}

fn andado(con: &Connection) -> Result<i64, ErrorAlmacen> {
    Ok(con.query_row("SELECT andando FROM base", [], |f| f.get(0))?)
}

/// Al notar que la base es una copia se hace el cambio, una sola vez por pausa; y lo que un corte
/// dejó en `enviando` pasa a `sin_saber`; y se guarda la respuesta que había quedado sin guardar.
/// Si con un documento no se puede, los demás siguen. Repetirlo no hace nada.
pub(crate) fn poner_al_dia(
    con: &mut Connection,
    estado: &mut EstadoDePrueba,
    hora: Option<OffsetDateTime>,
) -> Result<(), ErrorAlmacen> {
    let hora = hora.unwrap_or_else(OffsetDateTime::now_utc);
    let es_copia = estado.pausa.is_some_and(|motivo| motivo.es_copia());
    let anotada: bool = con.query_row("SELECT copia_anotada FROM base", [], |f| f.get(0))?;
    if es_copia && !anotada {
        escribir_en(con, |tx| cambiar_por_copia(tx, hora))?;
    } else if anotada && !es_copia {
        // La pausa terminó sin reanudar: volvió el testigo.
        con.execute("UPDATE base SET copia_anotada = 0", [])?;
    }
    for sin in std::mem::take(&mut estado.sin_guardar) {
        let de = (sin.empresa_id.as_str(), sin.documento_id.as_str());
        let guardada = escribir_en(con, |tx| {
            pasar(tx, de, sin.hecho, "respuesta", &sin.dicho, sin.hora)
        });
        // Si ya no está, la base es otra.
        if matches!(guardada, Ok(()) | Err(ErrorAlmacen::NoEncontrado)) {
            estado.en_curso.remove(&sin.documento_id);
            estado.esperan.remove(&sin.documento_id);
        } else {
            estado.sin_guardar.push(sin);
        }
    }
    let enviando: Vec<(String, String)> = con
        .prepare("SELECT empresa_id, documento_id FROM envios WHERE estado = 'enviando'")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<Result<_, _>>()?;
    // Vale para esa vez: si ya no está en `enviando`, tampoco.
    let no_salio = estado.no_salio.take();
    for (empresa_id, documento_id) in enviando {
        if estado.en_curso.contains_key(&documento_id) {
            continue;
        }
        let hecho = if no_salio.as_ref() == Some(&documento_id) {
            Hecho::AlEnviar(AlEnviar::NoSalio)
        } else {
            Hecho::SeCorto
        };
        let pasado = escribir_en(con, |tx| {
            pasar(tx, (&empresa_id, &documento_id), hecho, "corte", "", hora)
        });
        // Mientras siga en `enviando` no sale ni se pregunta: solo frena a su empresa.
        if pasado.is_err() && no_salio.as_ref() == Some(&documento_id) {
            estado.no_salio = Some(documento_id);
        }
    }
    Ok(())
}

/// Esta copia no sabe qué salió desde la otra: nada sigue solo hacia afuera.
pub(crate) fn cambiar_por_copia(
    tx: &Transaction,
    hora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    let todos: Vec<(String, String)> = tx
        .prepare("SELECT empresa_id, id FROM documentos WHERE tipo NOT IN (39, 41) ORDER BY rowid")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (empresa_id, documento_id) in todos {
        pasar(
            tx,
            (&empresa_id, &documento_id),
            Hecho::EsCopia,
            "copia",
            "",
            hora,
        )?;
    }
    tx.execute("UPDATE base SET copia_anotada = 1", [])?;
    Ok(())
}

fn pasar(
    tx: &Transaction,
    (empresa_id, documento_id): (&str, &str),
    hecho: Hecho,
    nombre: &str,
    dicho: &str,
    hora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    let reloj = andado(tx)?;
    let Ok(fila) = leer_o_ilegible(tx, empresa_id, documento_id, reloj)? else {
        return apartar(tx, documento_id, nombre, dicho, hora);
    };
    let ahora = fila
        .seguimiento
        .siguiente(hecho)
        .map_err(|_| no_se_entiende("envío"))?;
    if ahora != fila.seguimiento {
        guardar(tx, &fila, ahora, reloj, hora)?;
        anotar(tx, &fila, nombre, ahora, dicho, hora)?;
    }
    Ok(())
}

/// A uno que no se puede leer se le cambia solo lo que impide que salga: si algún día se repara, no
/// sigue solo hacia afuera, ni se cree que no salió.
fn apartar(
    tx: &Transaction,
    documento_id: &str,
    nombre: &str,
    dicho: &str,
    hora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    tx.execute(
        "UPDATE envios SET sin_reenvio = 1, duda = 1, reintento = 0 WHERE documento_id = ?1",
        [documento_id],
    )?;
    let salia = tx.execute(
        "UPDATE envios SET estado = 'sin_saber'
         WHERE documento_id = ?1 AND estado IN ('por_enviar', 'enviando')",
        [documento_id],
    )?;
    if salia > 0 {
        tx.execute(
            "INSERT INTO envio_historia (documento_id, empresa_id, hecho, estado, dicho, salida,
                 a_mano, creado_en)
             SELECT documento_id, empresa_id, ?2, estado, ?3, salida, a_mano, ?4
             FROM envios WHERE documento_id = ?1",
            params![documento_id, nombre, dicho, hora.unix_timestamp()],
        )?;
    }
    Ok(())
}

/// Un documento y su envío, como está en ese momento del reloj.
struct Fila {
    empresa_id: String,
    documento_id: String,
    es_boleta: bool,
    /// Si ya tiene su fila en `envios`.
    guardada: bool,
    /// Se le acabó el tiempo desde la última vez que se guardó, y falta anotarlo.
    se_demoro: bool,
    seguimiento: Seguimiento,
    intentos: u32,
    sigue: i64,
    salida: Option<[u8; 16]>,
    otro_sobre: bool,
}

impl Fila {
    fn tarea(self, toca: Toca) -> Tarea {
        Tarea {
            empresa_id: self.empresa_id,
            documento_id: self.documento_id,
            toca,
            salida: self.salida,
        }
    }
}

fn leer(
    con: &Connection,
    empresa_id: &str,
    documento_id: &str,
    reloj: i64,
) -> Result<Fila, ErrorAlmacen> {
    leer_o_ilegible(con, empresa_id, documento_id, reloj)?
}

/// Lo de afuera es que la base falla; lo de adentro, que esa fila no se entiende.
fn leer_o_ilegible(
    con: &Connection,
    empresa_id: &str,
    documento_id: &str,
    reloj: i64,
) -> Result<Result<Fila, ErrorAlmacen>, ErrorAlmacen> {
    con.query_row(
        "SELECT d.tipo IN (39, 41) AS es_boleta, e.* FROM documentos d
         LEFT JOIN envios e ON e.documento_id = d.id WHERE d.empresa_id = ?1 AND d.id = ?2",
        [empresa_id, documento_id],
        |f| Ok(leer_fila(f, empresa_id, documento_id, reloj)),
    )
    .optional()?
    .ok_or(ErrorAlmacen::NoEncontrado)
}

fn leer_fila(
    f: &Row,
    empresa_id: &str,
    documento_id: &str,
    reloj: i64,
) -> Result<Fila, ErrorAlmacen> {
    let mut fila = Fila {
        empresa_id: empresa_id.into(),
        documento_id: documento_id.into(),
        es_boleta: f.get("es_boleta")?,
        guardada: f.get::<_, Option<String>>("estado")?.is_some(),
        se_demoro: false,
        seguimiento: Seguimiento::default(),
        intentos: 0,
        sigue: 0,
        salida: None,
        otro_sobre: false,
    };
    if !fila.guardada {
        return Ok(fila);
    }
    let guardado = Seguimiento {
        estado: leer_estado(f)?,
        track_id: leer_track_id(f)?,
        sin_reenvio: f.get("sin_reenvio")?,
        duda: f.get("duda")?,
        a_mano: f.get("a_mano")?,
        reintento: f.get("reintento")?,
        no_llego: f.get("no_llego")?,
        desde_no_llego: milisegundos(f.get("desde_no_llego")?),
        en_revision: milisegundos(f.get("en_revision")?),
    };
    let paso = milisegundos(reloj - f.get::<_, i64>("visto")?);
    fila.seguimiento = guardado
        .siguiente(Hecho::Paso(paso))
        .map_err(|_| no_se_entiende("envío"))?;
    fila.se_demoro = fila.seguimiento.estado != guardado.estado;
    fila.intentos = f.get("intentos")?;
    fila.sigue = f.get("sigue")?;
    fila.salida = f.get("salida")?;
    fila.otro_sobre = f.get("otro_sobre")?;
    Ok(fila)
}

fn milisegundos(cuantos: i64) -> Duration {
    Duration::from_millis(cuantos.try_into().unwrap_or(0))
}

fn en_milisegundos(tiempo: Duration) -> i64 {
    tiempo.as_millis().try_into().unwrap_or(i64::MAX)
}

/// Deja `fila` en `ahora`, y calcula desde cuándo se puede seguir.
fn guardar(
    tx: &Transaction,
    fila: &Fila,
    ahora: Seguimiento,
    reloj: i64,
    hora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    let antes = fila.seguimiento;
    if fila.se_demoro {
        anotar(tx, fila, "demora", antes, "", hora)?;
    }
    let azar = azar_de_espera()?;
    let en = |van| reloj.saturating_add(en_milisegundos(espera(van, azar)));
    let (intentos, sigue) = match (antes.estado, ahora.estado) {
        // La cuenta de intentos sigue mientras no salga.
        (_, Estado::Enviando) => (fila.intentos, reloj),
        (Estado::Enviando, Estado::PorEnviar) => {
            (fila.intentos.saturating_add(1), en(fila.intentos))
        }
        (_, Estado::PorEnviar) if antes.estado != Estado::PorEnviar => (0, reloj),
        _ if ahora.reintento && !antes.reintento => (0, reloj),
        _ if ahora.estado != antes.estado => (0, en(0)),
        _ => {
            let intentos = fila.intentos.saturating_add(1);
            (intentos, en(intentos))
        }
    };
    if !fila.guardada {
        tx.execute(
            "INSERT INTO envios (documento_id, empresa_id, estado, sin_reenvio, duda, a_mano,
                 reintento, no_llego, desde_no_llego, en_revision, visto, sigue, intentos)
             VALUES (?1, ?2, 'por_enviar', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)",
            [&fila.documento_id, &fila.empresa_id],
        )?;
    }
    let (estado, motivo, status) = escribir_estado(ahora.estado);
    tx.execute(
        "UPDATE envios SET estado = :estado, motivo = :motivo, status = :status,
             track_id = :track_id, sin_reenvio = :sin_reenvio, duda = :duda, a_mano = :a_mano,
             reintento = :reintento, no_llego = :no_llego, desde_no_llego = :desde_no_llego,
             en_revision = :en_revision, visto = :visto, sigue = :sigue, intentos = :intentos,
             salida = :salida, otro_sobre = :otro_sobre
         WHERE documento_id = :documento",
        named_params! {
            ":documento": fila.documento_id,
            ":estado": estado,
            ":motivo": motivo,
            ":status": status,
            ":track_id": ahora.track_id.map(|numero| numero.to_string()),
            ":sin_reenvio": ahora.sin_reenvio,
            ":duda": ahora.duda,
            ":a_mano": ahora.a_mano,
            ":reintento": ahora.reintento,
            ":no_llego": ahora.no_llego,
            ":desde_no_llego": en_milisegundos(ahora.desde_no_llego),
            ":en_revision": en_milisegundos(ahora.en_revision),
            ":visto": reloj,
            ":sigue": sigue,
            ":intentos": intentos,
            ":salida": fila.salida,
            // Se olvida si ya salió, o si el reintento terminó de otra forma.
            ":otro_sobre": fila.otro_sobre
                && (ahora.reintento || ahora.estado == Estado::PorEnviar),
        },
    )?;
    Ok(())
}

fn anotar(
    tx: &Transaction,
    fila: &Fila,
    hecho: &str,
    ahora: Seguimiento,
    dicho: &str,
    hora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    let (estado, motivo, status) = escribir_estado(ahora.estado);
    tx.execute(
        "INSERT INTO envio_historia (documento_id, empresa_id, hecho, estado, motivo, status,
             track_id, dicho, salida, a_mano, creado_en)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            fila.documento_id,
            fila.empresa_id,
            hecho,
            estado,
            motivo,
            status,
            ahora.track_id.map(|numero| numero.to_string()),
            dicho,
            fila.salida,
            ahora.a_mano,
            hora.unix_timestamp()
        ],
    )?;
    Ok(())
}

fn leer_anotado(f: &Row) -> Result<Anotado, ErrorAlmacen> {
    Ok(Anotado {
        hecho: f.get("hecho")?,
        estado: leer_estado(f)?,
        track_id: leer_track_id(f)?,
        dicho: f.get("dicho")?,
        a_mano: f.get("a_mano")?,
        creado_en: f.get("creado_en")?,
    })
}

/// El sobre guardado. Se revisa su huella: un reintento manda los mismos bytes o no manda nada.
fn leer_sobre(tx: &Transaction, fila: &Fila) -> Result<Option<Enviable>, ErrorAlmacen> {
    let guardado: Option<(Vec<u8>, [u8; 32])> = tx
        .query_row(
            "SELECT sobre, huella FROM envios WHERE documento_id = ?1 AND sobre IS NOT NULL",
            [&fila.documento_id],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .optional()?;
    let Some((bytes, huella)) = guardado else {
        return Ok(None);
    };
    let danado = ErrorAlmacen::NoSeEnvia(SOBRE_DANADO);
    if Sha256::digest(&bytes)[..] != huella {
        return Err(danado);
    }
    Enviable::leer(bytes).map(Some).map_err(|_| danado)
}

/// El sobre de siempre; si no hay, se arma ahora y queda guardado.
fn asegurar_sobre(
    tx: &Transaction,
    prueba: &Prueba,
    fila: &Fila,
    hora: OffsetDateTime,
) -> Result<Enviable, ErrorAlmacen> {
    if let Some(enviable) = leer_sobre(tx, fila)? {
        return Ok(enviable);
    }
    let enviable = armar_sobre(tx, prueba, fila, hora)?;
    guardar_sobre(tx, fila, &enviable)?;
    Ok(enviable)
}

fn guardar_sobre(tx: &Transaction, fila: &Fila, enviable: &Enviable) -> Result<(), ErrorAlmacen> {
    tx.execute(
        "UPDATE envios SET sobre = ?2, huella = ?3 WHERE documento_id = ?1",
        params![
            fila.documento_id,
            enviable.xml(),
            &Sha256::digest(enviable.xml())[..]
        ],
    )?;
    Ok(())
}

/// Cambia el sobre guardado por uno nuevo. El anterior queda en la historia.
fn cambiar_sobre(
    tx: &Transaction,
    prueba: &Prueba,
    fila: &Fila,
    hora: OffsetDateTime,
) -> Result<(), ErrorAlmacen> {
    let enviable = armar_sobre(tx, prueba, fila, hora)?;
    tx.execute(
        "INSERT INTO envio_historia (documento_id, empresa_id, hecho, estado, dicho, salida, sobre,
             a_mano, creado_en)
         SELECT documento_id, empresa_id, 'otro_sobre', estado, '', salida, sobre, a_mano, ?2
         FROM envios WHERE documento_id = ?1",
        params![fila.documento_id, hora.unix_timestamp()],
    )?;
    guardar_sobre(tx, fila, &enviable)
}

/// Uno nuevo, con la hora de ahora y los bytes del documento.
fn armar_sobre(
    tx: &Transaction,
    prueba: &Prueba,
    fila: &Fila,
    hora: OffsetDateTime,
) -> Result<Enviable, ErrorAlmacen> {
    let llave = prueba.llavero.leer()?.ok_or_else(la_llave_no_abre)?;
    let ficha = buscar_empresa(tx, &fila.empresa_id)?.ficha;
    asegurar_certificado(tx, &llave, &fila.empresa_id, &ficha, hora)?;
    let certificado = abrir_certificado(tx, &fila.empresa_id, &llave)?;
    let xml: Vec<u8> = tx.query_row(
        "SELECT xml FROM documentos WHERE id = ?1",
        [&fila.documento_id],
        |f| f.get(0),
    )?;
    let creada: i64 = tx.query_row("SELECT creada_en FROM base", [], |f| f.get(0))?;
    let creada = OffsetDateTime::from_unix_timestamp(creada).map_err(|_| no_se_entiende("base"))?;
    let hora = PrimitiveDateTime::new(hora.date(), hora.time());
    sobre(&[&xml], &certificado, creada.date(), hora, &mut azar())
        .and_then(Enviable::leer)
        .map_err(|error| match error {
            // Las otras son de la fecha del equipo, de la llave o del certificado.
            ErrorFiscal::Documento(_) => ErrorAlmacen::NoSeEnvia(DOCUMENTO_DANADO),
            otro => otro.into(),
        })
}

fn escribir_estado(estado: Estado) -> (&'static str, Option<&'static str>, Option<u32>) {
    let motivo = match estado {
        Estado::Firmado => return ("firmado", None, None),
        Estado::PorEnviar => return ("por_enviar", None, None),
        Estado::Enviando => return ("enviando", None, None),
        Estado::SinSaber => return ("sin_saber", None, None),
        Estado::Recibido => return ("recibido", None, None),
        Estado::RecibidoSinResultado => return ("recibido_sin_resultado", None, None),
        Estado::EnvioRechazado => return ("envio_rechazado", None, None),
        Estado::Aceptado => return ("aceptado", None, None),
        Estado::ConReparos => return ("con_reparos", None, None),
        Estado::Rechazado => return ("rechazado", None, None),
        Estado::Detenido(motivo) => motivo,
    };
    let (motivo, status) = match motivo {
        Motivo::NoRecibido { status } => ("no_recibido", Some(status)),
        Motivo::NoLlego => ("no_llego", None),
        Motivo::NoCalza => ("no_calza", None),
        Motivo::Anulado => ("anulado", None),
        Motivo::Otro => ("otro", None),
        Motivo::Demora => ("demora", None),
        Motivo::Danado => ("danado", None),
    };
    ("detenido", Some(motivo), status)
}

fn leer_estado(f: &Row) -> Result<Estado, ErrorAlmacen> {
    let estado: String = f.get("estado")?;
    let motivo: Option<String> = f.get("motivo")?;
    let status: Option<u32> = f.get("status")?;
    Ok(match (estado.as_str(), motivo.as_deref(), status) {
        ("firmado", None, None) => Estado::Firmado,
        ("por_enviar", None, None) => Estado::PorEnviar,
        ("enviando", None, None) => Estado::Enviando,
        ("sin_saber", None, None) => Estado::SinSaber,
        ("recibido", None, None) => Estado::Recibido,
        ("recibido_sin_resultado", None, None) => Estado::RecibidoSinResultado,
        ("envio_rechazado", None, None) => Estado::EnvioRechazado,
        ("aceptado", None, None) => Estado::Aceptado,
        ("con_reparos", None, None) => Estado::ConReparos,
        ("rechazado", None, None) => Estado::Rechazado,
        ("detenido", Some("no_recibido"), Some(status)) => {
            Estado::Detenido(Motivo::NoRecibido { status })
        }
        ("detenido", Some("no_llego"), None) => Estado::Detenido(Motivo::NoLlego),
        ("detenido", Some("no_calza"), None) => Estado::Detenido(Motivo::NoCalza),
        ("detenido", Some("anulado"), None) => Estado::Detenido(Motivo::Anulado),
        ("detenido", Some("otro"), None) => Estado::Detenido(Motivo::Otro),
        ("detenido", Some("demora"), None) => Estado::Detenido(Motivo::Demora),
        ("detenido", Some("danado"), None) => Estado::Detenido(Motivo::Danado),
        _ => return Err(no_se_entiende("estado del envío")),
    })
}

fn leer_track_id(f: &Row) -> Result<Option<u64>, ErrorAlmacen> {
    f.get::<_, Option<String>>("track_id")?
        .map(|numero| numero.parse().map_err(|_| no_se_entiende("TRACKID")))
        .transpose()
}

#[cfg(test)]
#[path = "pruebas_envios.rs"]
mod pruebas;
