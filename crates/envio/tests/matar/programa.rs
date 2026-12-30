//! El programa que envía: abre la base, mira qué toca, conversa y guarda lo que pasó. No se
//! entrega. Muere en cualquier parte, así que aquí nada se prepara para eso.
use std::io::stdin;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use getfactura_domain::envio::{AlEnviar, Estado, Hecho, Toca};
use getfactura_envio::respuestas::{Dicho, NoCuenta, Token};
use getfactura_envio::{Destino, Enviado, Servidor, SinRespuesta, SinSaber, al_preguntar};
use getfactura_fiscal::Certificado;
use getfactura_storage::{Almacen, ArchivoDeLlave, ErrorAlmacen, Momento, Tarea, UltimoFolio};

use crate::servidor::SORTEO;
use crate::{AHORA, Azar, LENTO, acelera, nanos, variable};

pub const BASE: &str = "GETFACTURA_PRUEBA_BASE";
pub const PUERTO: &str = "GETFACTURA_PRUEBA_PUERTO";
/// Si está, la persona deja de insistir a los cuatro segundos, y el programa termina cuando no queda nada por saber.
pub const FINAL: &str = "GETFACTURA_PRUEBA_FINAL";

struct Programa {
    almacen: Almacen,
    servidor: Servidor,
    certificado: Certificado,
    azar: Azar,
    empieza: Instant,
    acelera: u32,
    dias: i64,
    empresa: String,
    documentos: Vec<String>,
}

pub fn correr() {
    let linea = || {
        let mut linea = String::new();
        stdin().read_line(&mut linea).expect("entrada");
        linea.trim().to_string()
    };
    let bytes = |texto: String| -> Vec<u8> {
        let pares = texto.as_bytes().chunks(2);
        let uno = |par| u8::from_str_radix(std::str::from_utf8(par).expect("par"), 16);
        pares.map(|par| uno(par).expect("byte")).collect()
    };
    let certificado = Certificado::abrir(&bytes(linea()), &bytes(linea())).expect("certificado");
    let empresa = linea();
    let documentos = linea().split(' ').map(String::from).collect();
    let ruta = PathBuf::from(std::env::var(BASE).expect("base"));
    let puerto = variable(PUERTO).expect("puerto").try_into();
    let mut azar = Azar(variable(SORTEO).expect("sorteo") | 1);
    let llavero = ArchivoDeLlave::junto_a(&ruta).expect("llave");
    let almacen = Almacen::abrir_prueba(&ruta, Box::new(llavero)).expect("abrir");
    let final_ = std::env::var_os(FINAL).is_some();
    let mut programa = Programa {
        almacen,
        servidor: Servidor {
            destino: Destino::v4(puerto.expect("puerto")),
            plazo: Duration::from_millis(40),
        },
        certificado,
        dias: azar.hasta(2000) as i64 - 1000,
        azar,
        empieza: Instant::now(),
        acelera: acelera(),
        empresa,
        documentos,
    };
    println!("\nANDA {}", nanos(SystemTime::now()));
    while !(final_ && programa.termino()) {
        programa.vuelta(final_).expect("almacén");
    }
    println!("\nTERMINO");
}

impl Programa {
    fn momento(&self) -> Momento {
        let andando = self.empieza.elapsed() * self.acelera;
        Momento {
            hora: AHORA + time::Duration::days(self.dias) + andando,
            andando,
        }
    }

    fn vuelta(&mut self, final_: bool) -> Result<(), ErrorAlmacen> {
        if final_ || self.azar.toca(10) {
            self.reanudar()?;
        }
        if final_ || self.azar.toca(2) {
            self.pedir(final_)?;
        }
        if !final_ && self.azar.toca(60) {
            let copia = std::env::var(BASE).expect("base");
            let copia = format!("{copia}.{}.respaldo", nanos(SystemTime::now()));
            self.almacen.respaldar(copia.as_ref())?;
        }
        match self.almacen.que_toca(self.momento())? {
            Some(tarea) if tarea.toca == Toca::Enviar => self.enviar(&tarea),
            Some(tarea) => self.preguntar(&tarea),
            None => {
                thread::sleep(Duration::from_micros(500));
                Ok(())
            }
        }
    }

    fn reanudar(&self) -> Result<(), ErrorAlmacen> {
        let Some(pausa) = self.almacen.pausa()? else {
            return Ok(());
        };
        let usados: Vec<UltimoFolio> = pausa.conocidos.into_iter().map(|c| c.ultimo).collect();
        self.almacen.reanudar(&usados, AHORA)
    }

    /// La persona pide enviar uno y, menos veces, reintentar.
    fn pedir(&mut self, final_: bool) -> Result<(), ErrorAlmacen> {
        let id = &self.documentos[self.azar.hasta(self.documentos.len() as u64) as usize];
        let nuevo = self.almacen.envio(&self.empresa, id)?.0.estado == Estado::Firmado;
        // Al final deja de insistir, para que todo termine.
        // Con el reloj lento no insiste nunca: se mira solo lo que el programa hace por su cuenta.
        let insiste = !final_ || self.empieza.elapsed() < Duration::from_secs(4);
        if !(nuevo || self.acelera != LENTO && insiste && self.azar.toca(2)) {
            return Ok(());
        }
        match self.almacen.pedir_envio(&self.empresa, id, self.momento()) {
            Ok(_) | Err(ErrorAlmacen::NoSeEnvia(_) | ErrorAlmacen::EnPausa) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn token(&self) -> Result<Token, SinRespuesta> {
        let mut azar = getrandom::rand_core::UnwrapErr(getrandom::SysRng);
        self.servidor.pedir_token(&self.certificado, &mut azar)
    }

    /// El token se pide con la salida ya guardada: si no lo dan, el sobre no salió y la espera
    /// hasta el próximo intento la lleva el almacén.
    fn enviar(&mut self, tarea: &Tarea) -> Result<(), ErrorAlmacen> {
        let (salida, enviable) = self.almacen.salir(tarea, self.momento())?;
        let (hecho, dicho) = match self.token() {
            Ok(token) => {
                let servidor = if self.azar.toca(20) {
                    // Nadie atiende ahí: el servidor está caído.
                    Servidor {
                        destino: Destino::v4(1),
                        ..self.servidor
                    }
                } else {
                    self.servidor
                };
                let enviado = servidor.enviar(&enviable, &token);
                (Hecho::from(&enviado), al_enviar(&enviado))
            }
            Err(error) => (Hecho::AlEnviar(AlEnviar::NoSalio), sin_respuesta(&error)),
        };
        self.guardar(&salida, hecho, &dicho)
    }

    fn preguntar(&mut self, tarea: &Tarea) -> Result<(), ErrorAlmacen> {
        let enviable = self.almacen.sobre(tarea, self.momento())?;
        let token = self.token();
        fn decir<T>(respuesta: &Result<(T, Dicho), SinRespuesta>) -> String {
            match respuesta {
                Ok((_, dicho)) => dicho.texto().to_string(),
                Err(error) => sin_respuesta(error),
            }
        }
        let (hecho, dicho) = match (tarea.toca, token) {
            (Toca::PreguntarPorEnvio(numero), Ok(token)) => {
                let respuesta = self.servidor.estado_envio(&enviable, numero, &token);
                (al_preguntar(&respuesta), decir(&respuesta))
            }
            (_, Ok(token)) => {
                let respuesta = self.servidor.estado_documento(&enviable, &token);
                (al_preguntar(&respuesta), decir(&respuesta))
            }
            (_, Err(error)) => (Hecho::NoSeEntendio, sin_respuesta(&error)),
        };
        self.guardar(tarea, hecho, &dicho)
    }

    fn guardar(&self, tarea: &Tarea, hecho: Hecho, dicho: &str) -> Result<(), ErrorAlmacen> {
        self.almacen
            .contestaron(tarea, hecho, dicho, self.momento())?;
        // Recién ahora: lo que está en la salida quedó guardado.
        println!("{:?}: {hecho:?} {dicho}", tarea.toca);
        Ok(())
    }

    fn termino(&self) -> bool {
        let quieto = |id: &String| {
            let va = self.almacen.envio(&self.empresa, id).expect("envío").0;
            let espera = matches!(va.estado, Estado::EnvioRechazado | Estado::Detenido(_));
            let sabe = va.estado.es_final() || va.estado == Estado::RecibidoSinResultado;
            sabe || (espera && !va.reintento)
        };
        self.documentos.iter().all(quieto)
    }
}

fn al_enviar(enviado: &Enviado) -> String {
    match enviado {
        Enviado::Recibido { dicho, .. }
        | Enviado::NoRecibido { dicho, .. }
        | Enviado::SinSaber(SinSaber::Dijo { dicho, .. }) => dicho.texto().to_string(),
        Enviado::NoSalio(motivo) | Enviado::SinSaber(SinSaber::Conexion(motivo)) => {
            format!("{motivo:?}")
        }
        Enviado::SinSaber(SinSaber::NoCuenta(error)) => no_cuenta(error),
    }
}

fn sin_respuesta(error: &SinRespuesta) -> String {
    match error {
        SinRespuesta::NoCuenta(error) => no_cuenta(error),
        otro => format!("{otro:?}"),
    }
}

fn no_cuenta(error: &NoCuenta) -> String {
    match error {
        NoCuenta::TokenMalo(dicho) | NoCuenta::Error(dicho) => dicho.texto().to_string(),
        otro => format!("{otro:?}"),
    }
}
