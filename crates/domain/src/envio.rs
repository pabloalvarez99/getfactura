//! Los estados de un documento que se envía: qué pasa con cada cosa que ocurre, y qué toca hacer.
//! Sin base, red ni reloj. Contrato del envío, secciones 4 y 5.

use std::time::Duration;

/// Las veces seguidas que tienen que decir que no llegó, y lo que tienen que cubrir.
const VECES: u32 = 3;
const HORA: Duration = Duration::from_secs(60 * 60);
/// Lo que se espera un resultado antes de decir que no termina.
const REVISION: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Estado {
    /// Nunca se pidió enviarlo.
    #[default]
    Firmado,
    PorEnviar,
    /// La intención ya está guardada.
    Enviando,
    /// Pudo haber llegado.
    SinSaber,
    Recibido,
    /// Lo tienen, y no podemos saber si lo aceptaron.
    RecibidoSinResultado,
    Detenido(Motivo),
    /// Rechazaron el sobre, no el documento.
    EnvioRechazado,
    Aceptado,
    ConReparos,
    Rechazado,
}

impl Estado {
    /// Con una respuesta sobre el documento, que ya no cambia.
    pub fn es_final(self) -> bool {
        matches!(
            self,
            Estado::Aceptado | Estado::ConReparos | Estado::Rechazado
        )
    }
}

/// Por qué no sigue solo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// Dijo claramente que no lo recibió: `STATUS` 1, 2, 6, 7 u 8.
    NoRecibido { status: u32 },
    /// Tres veces dijo que no llegó, y ya no le queda un reenvío.
    NoLlego,
    /// `DNK`: tiene uno con ese folio, y no es igual.
    NoCalza,
    /// `FAN`.
    Anulado,
    /// `FNA` o `EMP`.
    Otro,
    /// Lo recibió y no termina de revisarlo.
    Demora,
    /// Lo guardado está dañado: no puede salir.
    Danado,
}

/// Algo que pasó con el documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hecho {
    /// La persona pidió enviarlo, o reintentar.
    Pidio,
    /// Se guardó la intención de enviarlo, antes de abrir la conexión.
    Sale,
    AlEnviar(AlEnviar),
    /// El programa murió mientras enviaba.
    SeCorto,
    /// Lo que contestaron por su `TRACKID`.
    DelEnvio(DelEnvio),
    DelDocumento(DelDocumento),
    /// Lo guardado está dañado: ni sale ni se puede preguntar.
    NoPuedeSalir,
    /// Rota, ajena, con error o con el token malo: no cuenta como respuesta.
    NoSeEntendio,
    /// Tiempo con el programa andando, por un reloj que no salta.
    Paso(Duration),
    /// Se notó que la base es una copia: no sabe qué salió desde la otra.
    EsCopia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlEnviar {
    Recibido {
        track_id: u64,
    },
    NoRecibido {
        status: u32,
    },
    /// Se cortó antes del primer byte del cuerpo.
    NoSalio,
    /// Se cortó después, o contestó algo que no lo aclara.
    SinSaber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelEnvio {
    /// En proceso, o con cuentas que no dicen qué pasó con el documento.
    SinResultado,
    SobreRechazado,
    Aceptado,
    ConReparos,
    Rechazado,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelDocumento {
    /// `DOK` y sus notas.
    Llego,
    /// `FAU`: no llegó, por ahora.
    NoLlego,
    /// `DNK`.
    NoCalza,
    /// `FAN`.
    Anulado,
    /// `FNA` o `EMP`.
    Otro,
}

/// Lo que hay que hacer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toca {
    Nada,
    Enviar,
    PreguntarPorEnvio(u64),
    PreguntarPorDocumento,
}

/// Lo que no cambia el estado, y hay que decir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoVa {
    /// Así como está, no se puede enviar.
    NoSeEnvia,
    /// Contradice un resultado final: se guarda y se avisa.
    Contradice,
}

/// Lo que se sabe de un documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Seguimiento {
    pub estado: Estado,
    /// El de la última salida. Al volver a salir, o si rechazan el sobre, deja de contar.
    pub track_id: Option<u64>,
    /// Ya usó su único reenvío automático, o está en una copia, que no sabe si se usó.
    pub sin_reenvio: bool,
    /// Alguna vez estuvo en `SinSaber`, o viene de una copia.
    pub duda: bool,
    /// Esta salida la pidió la persona después de la primera.
    pub a_mano: bool,
    /// La persona pidió reintentar, y falta preguntar.
    pub reintento: bool,
    /// Cuántas veces seguidas dijeron que no llegó, y el tiempo desde la primera.
    pub no_llego: u32,
    pub desde_no_llego: Duration,
    /// Lo que lleva en `Recibido`.
    pub en_revision: Duration,
}

impl Seguimiento {
    /// Una respuesta que no viene al caso deja todo igual.
    pub fn siguiente(self, hecho: Hecho) -> Result<Seguimiento, NoVa> {
        match hecho {
            Hecho::Pidio => self.pedir(),
            Hecho::Sale if self.estado == Estado::PorEnviar => Ok(Seguimiento {
                estado: Estado::Enviando,
                track_id: None,
                ..self
            }),
            Hecho::Sale => Err(NoVa::NoSeEnvia),
            Hecho::AlEnviar(respuesta) => Ok(self.al_enviar(respuesta)),
            Hecho::SeCorto if self.estado == Estado::Enviando => Ok(self.sin_saber()),
            Hecho::DelEnvio(respuesta) => self.del_envio(respuesta),
            Hecho::DelDocumento(respuesta) => self.del_documento(respuesta),
            Hecho::Paso(tiempo) => Ok(self.pasar(tiempo)),
            Hecho::NoPuedeSalir => Ok(self.no_puede_salir()),
            Hecho::EsCopia => Ok(self.en_una_copia()),
            Hecho::SeCorto | Hecho::NoSeEntendio => Ok(self),
        }
    }

    /// Lo que el programa hace solo.
    pub fn toca(self) -> Toca {
        match self.estado {
            Estado::PorEnviar => Toca::Enviar,
            Estado::SinSaber | Estado::Recibido => self.pregunta(),
            _ if self.reintento => Toca::PreguntarPorDocumento,
            _ => Toca::Nada,
        }
    }

    /// Lo que se pregunta si la persona pide «Preguntar ahora».
    pub fn pregunta(self) -> Toca {
        match (self.estado, self.track_id) {
            (Estado::Firmado | Estado::PorEnviar | Estado::Enviando, _) => Toca::Nada,
            (_, Some(track_id)) => Toca::PreguntarPorEnvio(track_id),
            (_, None) => Toca::PreguntarPorDocumento,
        }
    }

    fn en(self, estado: Estado) -> Seguimiento {
        Seguimiento {
            estado,
            reintento: false,
            no_llego: 0,
            desde_no_llego: Duration::ZERO,
            en_revision: Duration::ZERO,
            ..self
        }
    }

    fn sin_saber(self) -> Seguimiento {
        Seguimiento {
            duda: true,
            track_id: None,
            ..self.en(Estado::SinSaber)
        }
    }

    fn pedir(self) -> Result<Seguimiento, NoVa> {
        match self.estado {
            Estado::Firmado => Ok(self.en(Estado::PorEnviar)),
            // Pedirlo dos veces no empieza de nuevo la cuenta.
            _ if self.reintento => Ok(self),
            Estado::EnvioRechazado
            | Estado::Detenido(
                Motivo::NoRecibido { .. } | Motivo::NoLlego | Motivo::Otro | Motivo::Danado,
            ) => Ok(Seguimiento {
                reintento: true,
                ..self.en(self.estado)
            }),
            _ => Err(NoVa::NoSeEnvia),
        }
    }

    fn no_puede_salir(self) -> Seguimiento {
        match self.estado {
            Estado::PorEnviar | Estado::SinSaber => self.en(Estado::Detenido(Motivo::Danado)),
            // Falla la pregunta de un reintento: queda como estaba antes de pedirlo.
            _ if self.reintento => self.en(self.estado),
            // Lo recibido termina a las 24 horas, y se puede preguntar a mano.
            _ => self,
        }
    }

    fn al_enviar(self, respuesta: AlEnviar) -> Seguimiento {
        match (self.estado, respuesta) {
            // También tarde, si entre medio se notó que la base es una copia.
            (Estado::Enviando | Estado::SinSaber, AlEnviar::Recibido { track_id }) => Seguimiento {
                track_id: Some(track_id),
                ..self.en(Estado::Recibido)
            },
            (Estado::Enviando, AlEnviar::NoRecibido { status }) => {
                self.en(Estado::Detenido(Motivo::NoRecibido { status }))
            }
            (Estado::Enviando, AlEnviar::NoSalio) => self.en(Estado::PorEnviar),
            (Estado::Enviando, AlEnviar::SinSaber) => self.sin_saber(),
            _ => self,
        }
    }

    fn del_envio(self, respuesta: DelEnvio) -> Result<Seguimiento, NoVa> {
        let estado = match respuesta {
            DelEnvio::SinResultado => return Ok(self),
            DelEnvio::SobreRechazado => Estado::EnvioRechazado,
            DelEnvio::Aceptado => Estado::Aceptado,
            DelEnvio::ConReparos => Estado::ConReparos,
            DelEnvio::Rechazado => Estado::Rechazado,
        };
        match self.estado {
            Estado::Recibido | Estado::Detenido(Motivo::Demora) => Ok(Seguimiento {
                track_id: self.track_id.filter(|_| estado != Estado::EnvioRechazado),
                ..self.en(estado)
            }),
            actual if actual.es_final() && actual != estado => Err(NoVa::Contradice),
            _ => Ok(self),
        }
    }

    fn del_documento(self, respuesta: DelDocumento) -> Result<Seguimiento, NoVa> {
        if self.estado.es_final() {
            return match respuesta {
                DelDocumento::Llego => Ok(self),
                _ => Err(NoVa::Contradice),
            };
        }
        // Con `TRACKID` se pregunta por el envío; antes de salir no hay por qué preguntar.
        let sirve = matches!(
            self.estado,
            Estado::SinSaber | Estado::Detenido(_) | Estado::EnvioRechazado
        );
        if !sirve || self.track_id.is_some() {
            return Ok(self);
        }
        let para_siempre = matches!(
            self.estado,
            Estado::Detenido(Motivo::NoCalza | Motivo::Anulado)
        );
        Ok(match respuesta {
            DelDocumento::Llego => self.en(Estado::RecibidoSinResultado),
            DelDocumento::NoLlego => self.no_llego(),
            _ if para_siempre => self,
            DelDocumento::NoCalza => self.en(Estado::Detenido(Motivo::NoCalza)),
            DelDocumento::Anulado => self.en(Estado::Detenido(Motivo::Anulado)),
            DelDocumento::Otro => self.en(Estado::Detenido(Motivo::Otro)),
        })
    }

    fn no_llego(self) -> Seguimiento {
        if self.estado != Estado::SinSaber && !self.reintento {
            return self;
        }
        let ahora = Seguimiento {
            no_llego: self.no_llego.saturating_add(1),
            ..self
        };
        let claro = matches!(
            self.estado,
            Estado::EnvioRechazado | Estado::Detenido(Motivo::NoRecibido { .. })
        );
        let basta =
            (claro && !self.duda) || (ahora.no_llego >= VECES && ahora.desde_no_llego >= HORA);
        if !basta {
            return ahora;
        }
        if !self.reintento && self.sin_reenvio {
            return self.en(Estado::Detenido(Motivo::NoLlego));
        }
        Seguimiento {
            a_mano: self.reintento,
            sin_reenvio: self.sin_reenvio || !self.reintento,
            ..self.en(Estado::PorEnviar)
        }
    }

    fn pasar(self, tiempo: Duration) -> Seguimiento {
        let mut ahora = self;
        if self.no_llego > 0 {
            ahora.desde_no_llego = self.desde_no_llego.saturating_add(tiempo);
        }
        if self.estado == Estado::Recibido {
            ahora.en_revision = self.en_revision.saturating_add(tiempo);
            if ahora.en_revision >= REVISION {
                return self.en(Estado::Detenido(Motivo::Demora));
            }
        }
        ahora
    }

    fn en_una_copia(self) -> Seguimiento {
        if self.estado.es_final() {
            return self;
        }
        let queda = self.track_id.is_some()
            || matches!(
                self.estado,
                Estado::RecibidoSinResultado
                    | Estado::EnvioRechazado
                    | Estado::Detenido(Motivo::NoCalza | Motivo::Anulado)
            );
        let ahora = Seguimiento {
            sin_reenvio: true,
            duda: true,
            ..self
        };
        if queda {
            Seguimiento {
                en_revision: self.en_revision,
                ..ahora.en(self.estado)
            }
        } else {
            Seguimiento {
                a_mano: false,
                ..ahora.sin_saber()
            }
        }
    }
}

/// Lo que se espera para la próxima pregunta o el próximo intento, después de `van` seguidos:
/// 1, 2, 4… minutos, hasta una hora. `azar` le quita hasta un quinto, para que no salgan todos
/// juntos.
pub fn espera(van: u32, azar: u32) -> Duration {
    let entera = 60_000 * 2_u64.pow(van.min(6)).min(60);
    Duration::from_millis(entera - entera / 5 * u64::from(azar % 1000) / 1000)
}

#[cfg(test)]
#[path = "pruebas_envio.rs"]
mod pruebas;
