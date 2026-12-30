//! Lo que respondió el servidor, dicho como lo que pasó con el documento.
use getfactura_domain::envio::{AlEnviar, DelDocumento, DelEnvio, Hecho};

use crate::respuestas::{Dicho, EstadoDocumento, EstadoEnvio};
use crate::{Enviado, SinRespuesta};

impl From<&Enviado> for Hecho {
    fn from(enviado: &Enviado) -> Hecho {
        Hecho::AlEnviar(match *enviado {
            Enviado::Recibido { track_id, .. } => AlEnviar::Recibido { track_id },
            Enviado::NoRecibido { status, .. } => AlEnviar::NoRecibido { status },
            Enviado::NoSalio(_) => AlEnviar::NoSalio,
            // También lo que no cuenta como respuesta: el sobre ya había salido.
            Enviado::SinSaber(_) => AlEnviar::SinSaber,
        })
    }
}

impl From<EstadoEnvio> for Hecho {
    fn from(estado: EstadoEnvio) -> Hecho {
        Hecho::DelEnvio(match estado {
            EstadoEnvio::EnProceso | EstadoEnvio::CuentasRaras => DelEnvio::SinResultado,
            EstadoEnvio::SobreRechazado => DelEnvio::SobreRechazado,
            EstadoEnvio::Aceptado => DelEnvio::Aceptado,
            EstadoEnvio::ConReparos => DelEnvio::ConReparos,
            EstadoEnvio::Rechazado => DelEnvio::Rechazado,
        })
    }
}

impl From<EstadoDocumento> for Hecho {
    fn from(estado: EstadoDocumento) -> Hecho {
        Hecho::DelDocumento(match estado {
            EstadoDocumento::Llego => DelDocumento::Llego,
            EstadoDocumento::NoLlego => DelDocumento::NoLlego,
            EstadoDocumento::NoCalza => DelDocumento::NoCalza,
            EstadoDocumento::Anulado => DelDocumento::Anulado,
            EstadoDocumento::Detenido => DelDocumento::Otro,
        })
    }
}

/// Lo que pasó al preguntar, por el envío o por el documento.
pub fn al_preguntar<T: Copy + Into<Hecho>>(respuesta: &Result<(T, Dicho), SinRespuesta>) -> Hecho {
    match respuesta {
        Ok((estado, _)) => (*estado).into(),
        Err(_) => Hecho::NoSeEntendio,
    }
}
