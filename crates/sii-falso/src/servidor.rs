use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime};

use crate::respuestas::{self, Respuesta, entre};
use crate::{Estado, Falla, Paso, Recibido, tomar};

const TOPE: usize = 8 * 1024 * 1024;

pub fn atender(
    mut conexion: TcpStream,
    lugar: SocketAddr,
    estado: &Mutex<Estado>,
) -> io::Result<()> {
    // Quien se conecta y no habla no puede dejar un hilo para siempre.
    conexion.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut leido = Vec::new();
    let fin = loop {
        if let Some(fin) = leido.windows(4).position(|v| v == b"\r\n\r\n") {
            break fin;
        }
        leer(&mut conexion, &mut leido, TOPE)?;
    };
    let inicio = String::from_utf8_lossy(&leido[..fin]).into_owned();
    let mut cuerpo = leido.split_off(fin + 4);
    let encabezado = |nombre: &str| {
        inicio.lines().skip(1).find_map(|linea| {
            let (suyo, valor) = linea.split_once(':')?;
            suyo.eq_ignore_ascii_case(nombre)
                .then(|| valor.trim().to_string())
        })
    };
    let ruta = inicio.split(' ').nth(1).unwrap_or_default();
    let paso = match ruta {
        _ if !inicio.starts_with("POST ") => None,
        "/DTEWS/CrSeed.jws" => Some(Paso::Semilla),
        "/DTEWS/GetTokenFromSeed.jws" => Some(Paso::Token),
        "/cgi_dte/UPL/DTEUpload" => Some(Paso::Envio),
        "/DTEWS/QueryEstUp.jws" => Some(Paso::EstadoEnvio),
        "/DTEWS/QueryEstDte.jws" => Some(Paso::EstadoDocumento),
        _ => None,
    };
    let largo = encabezado("content-length").and_then(|largo| largo.parse::<usize>().ok());
    let (Some(paso), Some(largo)) = (paso, largo.filter(|largo| *largo <= TOPE)) else {
        return conexion.write_all(b"HTTP/1.0 404 No esta\r\n\r\n");
    };
    let falla = {
        let mut estado = tomar(estado);
        estado.pedidos.push(paso);
        let proxima = estado
            .proximas
            .get_mut(&paso)
            .and_then(|cola| cola.pop_front());
        proxima.unwrap_or_else(|| estado.siempre.get(&paso).cloned())
    };
    let hasta = match falla {
        Some(Falla::CortaAntes) => return Ok(()),
        Some(Falla::CortaDurante) => largo / 2,
        _ => largo,
    };
    while cuerpo.len() < hasta {
        leer(&mut conexion, &mut cuerpo, hasta)?;
    }
    if falla == Some(Falla::CortaDurante) {
        return Ok(());
    }

    let respuesta = {
        let mut estado = tomar(estado);
        let lugar = lugar.to_string();
        let pedido = String::from_utf8_lossy(&cuerpo);
        match paso {
            Paso::Semilla => respuestas::semilla(&mut estado, &lugar),
            Paso::Token => respuestas::token(&mut estado, &lugar, &pedido),
            Paso::EstadoEnvio => respuestas::estado_envio(&estado, &lugar, &pedido),
            Paso::EstadoDocumento => {
                let otro = falla == Some(Falla::DeOtro);
                respuestas::estado_documento(&mut estado, &lugar, &pedido, otro)
            }
            Paso::Envio => {
                let cookie = encabezado("cookie");
                let token = cookie.as_deref().and_then(|c| c.strip_prefix("TOKEN="));
                let agente = encabezado("user-agent").unwrap_or_default();
                let tipo = encabezado("content-type").unwrap_or_default();
                recibir(&mut estado, token, &agente, &tipo, &cuerpo)
            }
        }
    };
    responder(conexion, respuesta, falla, estado)
}

fn leer(conexion: &mut TcpStream, leido: &mut Vec<u8>, tope: usize) -> io::Result<()> {
    let mut parte = [0; 8192];
    let quedan = tope.saturating_sub(leido.len()).min(parte.len());
    let cuantos = conexion.read(&mut parte[..quedan])?;
    if cuantos == 0 {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    leido.extend_from_slice(&parte[..cuantos]);
    Ok(())
}

/// Anota lo que llegó entero, también si lo va a rechazar.
fn recibir(
    estado: &mut Estado,
    token: Option<&str>,
    agente: &str,
    tipo: &str,
    cuerpo: &[u8],
) -> Respuesta {
    // Letra por byte: el sobre viene en ISO-8859-1.
    let texto: String = cuerpo.iter().copied().map(char::from).collect();
    let borde = tipo
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap_or_default();
    let parte = |nombre: &str| {
        let abre = format!("--{borde}\r\nContent-Disposition: form-data; name=\"{nombre}\"");
        let resto = entre(&texto, &abre, &format!("\r\n--{borde}"))?;
        Some(resto.split_once("\r\n\r\n")?.1)
    };
    let cierra = !borde.is_empty() && texto.ends_with(&format!("\r\n--{borde}--\r\n"));
    let rut = |cuerpo, digito| Some(format!("{}-{}", parte(cuerpo)?, parte(digito)?));
    let (rut_envia, rut_empresa) = (rut("rutSender", "dvSender"), rut("rutCompany", "dvCompany"));
    let sobre = parte("archivo").filter(|_| cierra);
    let (Some(rut_envia), Some(rut_empresa), Some(sobre)) = (rut_envia, rut_empresa, sobre) else {
        return respuestas::envio("0-0", "0-0", 3, None, "");
    };
    let dato = |nombre: &str| {
        let encabezado = entre(sobre, "<Encabezado>", "</Encabezado>").unwrap_or_default();
        let dato = entre(encabezado, &format!("<{nombre}>"), &format!("</{nombre}>"));
        dato.unwrap_or_default().to_string()
    };
    let status = match estado.status.pop_front() {
        Some(status) => status,
        None if !respuestas::token_vigente(estado, token) => 5,
        None => 0,
    };
    let track_id = (status == 0).then(|| {
        estado.cuenta += 1;
        estado.cuenta
    });
    let veredicto = estado.veredicto;
    estado.recibidos.push(Recibido {
        emisor: dato("RUTEmisor"),
        receptor: dato("RUTRecep"),
        tipo: dato("TipoDTE").parse().unwrap_or(0),
        folio: dato("Folio").parse().unwrap_or(0),
        fecha: dato("FchEmis"),
        total: dato("MntTotal"),
        rut_envia: rut_envia.clone(),
        sobre: sobre
            .chars()
            .filter_map(|c| u8::try_from(u32::from(c)).ok())
            .collect(),
        status,
        track_id,
        veredicto,
        cuando: SystemTime::now(),
    });
    let respuesta = respuestas::envio(
        &rut_envia,
        &rut_empresa,
        status,
        track_id,
        token.unwrap_or_default(),
    );
    if agente.contains("PROG 1.0") {
        respuesta
    } else {
        let pagina = format!("<html><body>Recibido {track_id:?}<br></body></html>");
        Respuesta {
            de_otro: pagina.clone(),
            buena: pagina,
        }
    }
}

fn responder(
    mut conexion: TcpStream,
    respuesta: Respuesta,
    falla: Option<Falla>,
    estado: &Mutex<Estado>,
) -> io::Result<()> {
    let texto = match falla {
        Some(Falla::DeOtro) => respuesta.de_otro,
        _ => respuesta.buena,
    };
    let mut cuerpo = texto.into_bytes();
    let (mut codigo, mut anunciado, mut extra) = (200, None, String::new());
    match falla {
        None | Some(Falla::DeOtro | Falla::CortaAntes | Falla::CortaDurante) => {}
        Some(Falla::CortaDespues) => return Ok(()),
        Some(Falla::NoContesta) => {
            let mut estado = tomar(estado);
            if !estado.cerrado {
                estado.esperando.push(conexion);
            }
            return Ok(());
        }
        Some(Falla::Tarde(cuanto)) => thread::sleep(cuanto),
        Some(Falla::Cortada) => {
            anunciado = Some(cuerpo.len());
            cuerpo.truncate(cuerpo.len() / 2);
        }
        Some(Falla::Trunca) => cuerpo.truncate(cuerpo.len() / 2),
        Some(Falla::Vacia) => cuerpo.clear(),
        Some(Falla::Enorme) => {
            conexion.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/xml\r\n\r\n")?;
            loop {
                conexion.write_all(&cuerpo)?;
            }
        }
        Some(Falla::OtraCodificacion) => {
            let texto = String::from_utf8_lossy(&cuerpo).into_owned();
            cuerpo = [0xFF, 0xFE]
                .into_iter()
                .chain(texto.encode_utf16().flat_map(u16::to_le_bytes))
                .collect();
        }
        Some(Falla::MandaA(lugar)) => {
            codigo = 302;
            extra = format!("Location: {lugar}\r\n");
            cuerpo.clear();
        }
        Some(Falla::Codigo(otro)) => codigo = otro,
    }
    let largo = anunciado.unwrap_or(cuerpo.len());
    let inicio = format!(
        "HTTP/1.0 {codigo} Falso\r\nServer: SII FALSO DE GETFACTURA\r\n\
         Content-Type: text/xml\r\nContent-Length: {largo}\r\n{extra}\r\n"
    );
    conexion.write_all(inicio.as_bytes())?;
    conexion.write_all(&cuerpo)?;
    conexion.shutdown(Shutdown::Write)
}
