//! Lo que se le manda al servidor, en la forma de los manuales. Contrato, sección 3.
use std::time::Duration;

use getfactura_fiscal::rand_core::CryptoRng;
use getfactura_fiscal::{Certificado, Enviable, ErrorFiscal, Zeroizing, firmar_semilla};
use time::macros::format_description;

use crate::respuestas::{self, Dicho, Envio, EstadoDocumento, EstadoEnvio, NoCuenta, Token};
use crate::{Destino, Falla, Motivo, Pedido, pedir};

/// Con quién se conversa, y cuánto se espera cada respuesta.
#[derive(Debug, Clone, Copy)]
pub struct Servidor {
    pub destino: Destino,
    pub plazo: Duration,
}

/// Qué pasó al enviar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Enviado {
    /// El servidor dio un número.
    Recibido { track_id: u64, dicho: Dicho },
    /// El servidor dijo que no lo recibió.
    NoRecibido { status: u32, dicho: Dicho },
    /// No salió ningún byte del sobre: se puede volver a mandar.
    NoSalio(Motivo),
    /// Pudo haber llegado: solo queda preguntar.
    SinSaber(SinSaber),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinSaber {
    /// Se cortó, no contestó o contestó algo que no es una respuesta.
    Conexion(Motivo),
    /// Contestó otra cosa, o sobre otro envío.
    NoCuenta(NoCuenta),
    /// Contestó con un código que no lo aclara.
    Dijo { status: u32, dicho: Dicho },
}

/// Por qué no se supo nada al pedir el token o al preguntar. No cambia ningún estado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinRespuesta {
    Conexion(Motivo),
    NoCuenta(NoCuenta),
    /// No se pudo firmar la semilla.
    Firma(ErrorFiscal),
}

impl From<Falla> for SinRespuesta {
    fn from(falla: Falla) -> Self {
        SinRespuesta::Conexion(falla.motivo)
    }
}

impl From<NoCuenta> for SinRespuesta {
    fn from(no_cuenta: NoCuenta) -> Self {
        SinRespuesta::NoCuenta(no_cuenta)
    }
}

impl Servidor {
    /// Pide una semilla, la firma y la cambia por un token. Se pide justo antes de usarlo.
    pub fn pedir_token(
        &self,
        certificado: &Certificado,
        azar: &mut impl CryptoRng,
    ) -> Result<Token, SinRespuesta> {
        let semilla = respuestas::semilla(&self.servicio("CrSeed", "getSeed", &[])?)?;
        let firmada =
            firmar_semilla(semilla.secreto(), certificado, azar).map_err(SinRespuesta::Firma)?;
        let datos = [("pszXml", firmada.as_str())];
        let respuesta = self.servicio("GetTokenFromSeed", "getToken", &datos)?;
        Ok(respuestas::token(&respuesta, semilla)?)
    }

    pub fn enviar(&self, sobre: &Enviable, token: &Token) -> Enviado {
        let borde = borde(sobre.xml());
        let tipo = format!("multipart/form-data; boundary={borde}");
        let cookie = Zeroizing::new(["TOKEN=", token.secreto()].concat());
        let pedido = Pedido {
            ruta: "/cgi_dte/UPL/DTEUpload",
            encabezados: &[
                // Con `PROG 1.0` responde en XML.
                (
                    "User-Agent",
                    "Mozilla/4.0 (compatible; PROG 1.0; getfactura)",
                ),
                ("Content-Type", &tipo),
                ("Cookie", &cookie),
            ],
            cuerpo: &formulario(sobre, &borde),
        };
        let respuesta = match pedir(self.destino, &pedido, self.plazo) {
            Ok(respuesta) => respuesta,
            Err(Falla {
                salio: false,
                motivo,
            }) => return Enviado::NoSalio(motivo),
            Err(Falla { motivo, .. }) => return Enviado::SinSaber(SinSaber::Conexion(motivo)),
        };
        match respuestas::envio(&respuesta, &sobre.rut_envia, &sobre.rut_emisor, token) {
            Ok((Envio::Recibido { track_id }, dicho)) => Enviado::Recibido { track_id, dicho },
            Ok((Envio::NoRecibido { status }, dicho)) => Enviado::NoRecibido { status, dicho },
            Ok((Envio::SinSaber { status }, dicho)) => {
                Enviado::SinSaber(SinSaber::Dijo { status, dicho })
            }
            Err(no_cuenta) => Enviado::SinSaber(SinSaber::NoCuenta(no_cuenta)),
        }
    }

    /// Por el envío que el servidor recibió con ese número.
    pub fn estado_envio(
        &self,
        sobre: &Enviable,
        track_id: u64,
        token: &Token,
    ) -> Result<(EstadoEnvio, Dicho), SinRespuesta> {
        let (rut, digito) = partir(&sobre.rut_emisor);
        let datos = [
            ("Rut", rut),
            ("Dv", digito),
            ("TrackId", &track_id.to_string()),
            ("Token", token.secreto()),
        ];
        let respuesta = self.servicio("QueryEstUp", "getEstUp", &datos)?;
        let tipo = sobre.tipo.codigo();
        Ok(respuestas::estado_envio(&respuesta, track_id, tipo, token)?)
    }

    /// Por el documento, tenga o no número de envío.
    pub fn estado_documento(
        &self,
        sobre: &Enviable,
        token: &Token,
    ) -> Result<(EstadoDocumento, Dicho), SinRespuesta> {
        let (consulta, digito_consulta) = partir(&sobre.rut_envia);
        let (emisor, digito_emisor) = partir(&sobre.rut_emisor);
        let (receptor, digito_receptor) = partir(&sobre.rut_receptor);
        let dia = format_description!("[day][month][year]");
        let fecha = sobre.fecha.format(dia).unwrap_or_default();
        let datos = [
            ("RutConsultante", consulta),
            ("DvConsultante", digito_consulta),
            ("RutCompania", emisor),
            ("DvCompania", digito_emisor),
            ("RutReceptor", receptor),
            ("DvReceptor", digito_receptor),
            ("TipoDte", &sobre.tipo.codigo().to_string()),
            ("FolioDte", &sobre.folio.to_string()),
            ("FechaEmisionDte", &fecha),
            ("MontoDte", &sobre.total.to_string()),
            ("Token", token.secreto()),
        ];
        let respuesta = self.servicio("QueryEstDte", "getEstDte", &datos)?;
        Ok(respuestas::estado_documento(&respuesta, token)?)
    }

    fn servicio(
        &self,
        servicio: &str,
        operacion: &str,
        datos: &[(&str, &str)],
    ) -> Result<Zeroizing<Vec<u8>>, Falla> {
        let ruta = format!("/DTEWS/{servicio}.jws");
        let inicio = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <SOAP-ENV:Envelope xmlns:SOAP-ENV=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             xmlns:SOAP-ENC=\"http://schemas.xmlsoap.org/soap/encoding/\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" \
             SOAP-ENV:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\">\
             <SOAP-ENV:Body><m:{operacion} xmlns:m=\"http://{}{ruta}\">",
            self.destino
        );
        let fin = format!("</m:{operacion}></SOAP-ENV:Body></SOAP-ENV:Envelope>\n");
        let valores: Vec<_> = datos.iter().map(|(_, valor)| escapar(valor)).collect();
        let mut partes = vec![&*inicio];
        for ((nombre, _), valor) in datos.iter().zip(&valores) {
            partes.extend([
                "<",
                nombre,
                " xsi:type=\"xsd:string\">",
                valor,
                "</",
                nombre,
                ">",
            ]);
        }
        partes.push(&fin);
        let cuerpo = Zeroizing::new(partes.concat());
        let pedido = Pedido {
            ruta: &ruta,
            encabezados: &[
                ("Content-Type", "text/xml; charset=utf-8"),
                ("SOAPAction", "\"\""),
            ],
            cuerpo: cuerpo.as_bytes(),
        };
        pedir(self.destino, &pedido, self.plazo)
    }
}

/// El ejemplo del manual escribe `multipart/form-data:`, con dos puntos; RFC 1867 pide punto y
/// coma. Cuál espera el servidor de verdad: SIN CONFIRMAR.
fn formulario(sobre: &Enviable, borde: &str) -> Vec<u8> {
    let (envia, digito_envia) = partir(&sobre.rut_envia);
    let (empresa, digito_empresa) = partir(&sobre.rut_emisor);
    let mut cuerpo = String::new();
    for (nombre, valor) in [
        ("rutSender", envia),
        ("dvSender", digito_envia),
        ("rutCompany", empresa),
        ("dvCompany", digito_empresa),
    ] {
        cuerpo += &format!(
            "--{borde}\r\nContent-Disposition: form-data; name=\"{nombre}\"\r\n\r\n{valor}\r\n"
        );
    }
    cuerpo += &format!(
        "--{borde}\r\nContent-Disposition: form-data; name=\"archivo\"; \
         filename=\"envio.xml\"\r\nContent-Type: text/xml\r\n\r\n"
    );
    let fin = format!("\r\n--{borde}--\r\n");
    [cuerpo.as_bytes(), sobre.xml(), fin.as_bytes()].concat()
}

/// Uno que no esté en el sobre. Siempre el mismo para el mismo sobre.
fn borde(xml: &[u8]) -> String {
    let mut borde = String::from("getfactura");
    while xml.windows(borde.len()).any(|v| v == borde.as_bytes()) {
        borde.push('x');
    }
    borde
}

fn partir(rut: &str) -> (&str, &str) {
    rut.split_once('-').unwrap_or((rut, ""))
}

fn escapar(texto: &str) -> Zeroizing<String> {
    // Una letra pasa a ser cinco, a lo más: así no se copia al crecer.
    let mut salida = Zeroizing::new(String::with_capacity(texto.len() * 5));
    for letra in texto.chars() {
        match letra {
            '&' => salida.push_str("&amp;"),
            '<' => salida.push_str("&lt;"),
            '>' => salida.push_str("&gt;"),
            _ => salida.push(letra),
        }
    }
    salida
}
