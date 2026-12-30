//! Un servidor de mentira para las pruebas. No va en el programa que se entrega.
//! Manda `docs/contrato-envio.md`.
//!
//! Contesta con la forma de los manuales y, a pedido, falla de todas las maneras de la sección 6.
//! Lleva la cuenta de lo que recibió. No revisa firmas ni esquemas: dice lo que se le pida.

mod respuestas;
mod servidor;

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

/// Cada cosa que se le puede pedir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Paso {
    Semilla,
    Token,
    Envio,
    EstadoEnvio,
    EstadoDocumento,
}

/// Cómo falla una respuesta. Lo recibido entero cuenta igual, salvo en los dos primeros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Falla {
    /// Lee los encabezados y corta sin leer el cuerpo.
    CortaAntes,
    /// Corta a la mitad del cuerpo.
    CortaDurante,
    /// Recibe todo, lo anota y corta sin responder.
    CortaDespues,
    /// Recibe todo, lo anota y deja esperando para siempre.
    NoContesta,
    /// Responde bien, después de esperar.
    Tarde(Duration),
    /// Anuncia la respuesta entera y manda la mitad.
    Cortada,
    /// La mitad de la respuesta, como si fuera entera.
    Trunca,
    Vacia,
    /// No termina nunca de responder.
    Enorme,
    /// En UTF-16.
    OtraCodificacion,
    /// La respuesta buena, de otro envío, otro documento u otra empresa.
    DeOtro,
    /// Redirige ahí.
    MandaA(String),
    /// Un error de HTTP, con la respuesta buena adentro.
    Codigo(u16),
}

/// Qué dice de un envío que recibió bien.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Veredicto {
    Aceptado,
    ConReparos,
    Rechazado,
    MalEsquema,
    MalaFirma,
    MalaCaratula,
    NuncaTermina,
    /// Procesado, con estas cuentas: informados, aceptados, rechazados y reparos.
    Cuentas([u32; 4]),
    Codigo(&'static str),
}

/// Un documento que llegó, haya sido aceptado o no.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recibido {
    pub emisor: String,
    pub receptor: String,
    pub tipo: u32,
    pub folio: u32,
    /// `AAAA-MM-DD`.
    pub fecha: String,
    pub total: String,
    pub rut_envia: String,
    pub sobre: Vec<u8>,
    /// Lo que se le respondió, o se le iba a responder.
    pub status: u32,
    /// Solo con `status` 0.
    pub track_id: Option<u64>,
    pub veredicto: Veredicto,
    pub cuando: SystemTime,
}

/// Lo que se le dijo a quien preguntó por un documento, le haya llegado o no.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preguntado {
    pub emisor: String,
    pub tipo: u32,
    pub folio: u32,
    pub codigo: &'static str,
    pub cuando: SystemTime,
}

struct Estado {
    cerrado: bool,
    vida_semilla: Duration,
    vida_token: Duration,
    cuenta: u64,
    semillas: HashMap<String, Instant>,
    tokens: HashMap<String, Instant>,
    recibidos: Vec<Recibido>,
    preguntados: Vec<Preguntado>,
    pedidos: Vec<Paso>,
    proximas: HashMap<Paso, VecDeque<Option<Falla>>>,
    siempre: HashMap<Paso, Falla>,
    status: VecDeque<u32>,
    veredicto: Veredicto,
    atraso: u32,
    documento: Option<&'static str>,
    /// Las que quedan esperando: se cortan al cerrar.
    esperando: Vec<TcpStream>,
}

/// Atiende en `127.0.0.1` hasta que se suelta.
pub struct SiiFalso {
    direccion: SocketAddr,
    estado: Arc<Mutex<Estado>>,
    hilo: Option<JoinHandle<()>>,
}

fn tomar(estado: &Mutex<Estado>) -> MutexGuard<'_, Estado> {
    estado.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SiiFalso {
    /// Con el puerto en 0 elige uno libre.
    pub fn abrir(puerto: u16) -> io::Result<SiiFalso> {
        let oyente = TcpListener::bind((Ipv4Addr::LOCALHOST, puerto))?;
        let direccion = oyente.local_addr()?;
        let estado = Arc::new(Mutex::new(Estado {
            cerrado: false,
            vida_semilla: Duration::from_secs(120),
            vida_token: Duration::from_secs(3600),
            cuenta: 1000,
            semillas: HashMap::new(),
            tokens: HashMap::new(),
            recibidos: Vec::new(),
            preguntados: Vec::new(),
            pedidos: Vec::new(),
            proximas: HashMap::new(),
            siempre: HashMap::new(),
            status: VecDeque::new(),
            veredicto: Veredicto::Aceptado,
            atraso: 0,
            documento: None,
            esperando: Vec::new(),
        }));
        let suyo = estado.clone();
        let hilo = thread::spawn(move || {
            for conexion in oyente.incoming() {
                if tomar(&suyo).cerrado {
                    break;
                }
                let suyo = suyo.clone();
                // Que se corte una conexión es parte del trabajo.
                thread::spawn(move || {
                    conexion.and_then(|c| servidor::atender(c, direccion, &suyo))
                });
            }
        });
        Ok(SiiFalso {
            direccion,
            estado,
            hilo: Some(hilo),
        })
    }

    pub fn puerto(&self) -> u16 {
        self.direccion.port()
    }

    /// Las próximas respuestas de ese paso, en orden. `None` es una buena.
    pub fn fallar(&self, paso: Paso, fallas: impl IntoIterator<Item = Option<Falla>>) {
        let mut estado = tomar(&self.estado);
        estado.proximas.entry(paso).or_default().extend(fallas);
    }

    /// Todas las de ese paso, después de las de `fallar`. `None` lo deja bueno.
    pub fn fallar_siempre(&self, paso: Paso, falla: Option<Falla>) {
        let mut estado = tomar(&self.estado);
        match falla {
            Some(falla) => estado.siempre.insert(paso, falla),
            None => estado.siempre.remove(&paso),
        };
    }

    /// El `STATUS` de los próximos envíos: 1 sin permiso, 7 esquema, 9 bloqueado…
    pub fn responder_status(&self, status: impl IntoIterator<Item = u32>) {
        tomar(&self.estado).status.extend(status);
    }

    /// Para los envíos que lleguen desde ahora.
    pub fn veredicto(&self, veredicto: Veredicto) {
        tomar(&self.estado).veredicto = veredicto;
    }

    /// Cambia lo que dice de los que ya tiene.
    pub fn cambiar_veredicto(&self, veredicto: Veredicto) {
        for recibido in &mut tomar(&self.estado).recibidos {
            recibido.veredicto = veredicto;
        }
    }

    /// Las próximas `veces` que pregunten por un documento dirá que no lo tiene.
    pub fn atrasar(&self, veces: u32) {
        tomar(&self.estado).atraso = veces;
    }

    /// Un código fijo para toda pregunta por un documento: `FNA`, `ANC`…
    pub fn responder_documento(&self, codigo: Option<&'static str>) {
        tomar(&self.estado).documento = codigo;
    }

    /// Cuánto duran las semillas y los tokens, también los que ya dio.
    pub fn duran(&self, semilla: Duration, token: Duration) {
        let mut estado = tomar(&self.estado);
        (estado.vida_semilla, estado.vida_token) = (semilla, token);
    }

    /// Todo lo que llegó entero, en orden.
    pub fn recibidos(&self) -> Vec<Recibido> {
        tomar(&self.estado).recibidos.clone()
    }

    /// Las respuestas por un documento, en orden.
    pub fn preguntados(&self) -> Vec<Preguntado> {
        tomar(&self.estado).preguntados.clone()
    }

    /// Cuántas veces llegó ese documento.
    pub fn veces(&self, emisor: &str, tipo: u32, folio: u32) -> usize {
        let estado = tomar(&self.estado);
        let es = |r: &&Recibido| (&*r.emisor, r.tipo, r.folio) == (emisor, tipo, folio);
        estado.recibidos.iter().filter(es).count()
    }

    /// Lo que se le ha pedido, en orden, aunque haya fallado.
    pub fn pedidos(&self) -> Vec<Paso> {
        tomar(&self.estado).pedidos.clone()
    }

    /// Los secretos que ha dado, para buscarlos donde no deben estar.
    pub fn secretos(&self) -> Vec<String> {
        let estado = tomar(&self.estado);
        estado
            .semillas
            .keys()
            .chain(estado.tokens.keys())
            .cloned()
            .collect()
    }
}

impl Drop for SiiFalso {
    fn drop(&mut self) {
        {
            let mut estado = tomar(&self.estado);
            estado.cerrado = true;
            estado.esperando.clear();
        }
        // Lo despierta: si no se puede, el hilo queda y muere con el programa.
        if TcpStream::connect(self.direccion).is_ok()
            && let Some(hilo) = self.hilo.take()
        {
            let _ = hilo.join();
        }
    }
}
