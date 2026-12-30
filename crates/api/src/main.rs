//! Programa getfactura. Contrato: docs/contrato.md
mod api;
mod claves;
mod errores;
mod navegador;
mod opciones;
mod ordenes;
mod pantalla;
mod servidor;

use std::io::{ErrorKind, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use getfactura_motor::aviso_de_huso;
use getfactura_storage::{Almacen, ArchivoDeLlave, ErrorAlmacen};
use time::OffsetDateTime;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use opciones::Orden;
use servidor::Salud;

/// Al cerrar, lo que se espera a las conexiones que siguen abiertas.
const PLAZO_DE_CIERRE: Duration = Duration::from_secs(3);
/// Con `--abrir`, lo que se espera a otro getfactura que está partiendo o cerrando.
const PLAZO_DE_ABRIR: Duration = Duration::from_secs(5);

/// Con qué base se trabaja. La de prueba es otra: ahí se hacen documentos inventados.
struct Datos {
    carpeta: PathBuf,
    prueba: bool,
}

impl Datos {
    /// En la carpeta que se pidió o en la de siempre.
    fn en(carpeta: Option<PathBuf>, prueba: bool) -> Result<Datos, String> {
        let carpeta = carpeta.or_else(|| {
            opciones::carpeta_por_defecto(
                std::env::var_os("XDG_DATA_HOME"),
                std::env::var_os("HOME"),
            )
        });
        let carpeta =
            carpeta.ok_or("no sé dónde están los datos. Indica la carpeta con --datos.")?;
        Ok(Datos { carpeta, prueba })
    }

    fn ruta(&self) -> PathBuf {
        self.carpeta.join(if self.prueba {
            "getfactura-prueba.db"
        } else {
            "getfactura.db"
        })
    }

    fn abrir(&self) -> Result<Almacen, ErrorAlmacen> {
        let ruta = self.ruta();
        if self.prueba {
            Almacen::abrir_prueba(&ruta, Box::new(ArchivoDeLlave::junto_a(&ruta)?))
        } else {
            Almacen::abrir(&ruta)
        }
    }
}

fn main() -> ExitCode {
    callar_panicos();
    match opciones::leer(std::env::args_os().skip(1)) {
        Ok(Orden::Version) => println!("getfactura {}", env!("CARGO_PKG_VERSION")),
        Ok(Orden::Ayuda) => print!("{}", opciones::AYUDA),
        Ok(Orden::Licencias) => {
            // Es largo: si quien lee corta antes, como con `| head`, no es una falla.
            let _ = std::io::stdout().write_all(include_bytes!("../licencias.txt"));
        }
        Ok(orden) => {
            if let Err(mensaje) = cumplir(orden) {
                eprintln!("getfactura: {mensaje}");
                return ExitCode::FAILURE;
            }
        }
        Err(mensaje) => {
            eprintln!("getfactura: {mensaje}\nMira las opciones con: getfactura --ayuda");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

fn cumplir(orden: Orden) -> Result<(), String> {
    match orden {
        Orden::Servir {
            datos,
            prueba,
            puerto,
            abrir,
        } => servir(&Datos::en(datos, prueba)?, puerto, abrir),
        Orden::Respaldar {
            datos,
            prueba,
            archivo,
        } => ordenes::respaldar(&Datos::en(datos, prueba)?, &archivo),
        Orden::Restaurar {
            datos,
            prueba,
            archivo,
        } => ordenes::restaurar(&Datos::en(datos, prueba)?, &archivo),
        Orden::CambiarClave {
            datos,
            prueba,
            usuario,
        } => ordenes::cambiar_clave(&Datos::en(datos, prueba)?, &usuario),
        Orden::Reanudar { datos } => ordenes::reanudar(&Datos::en(datos, true)?),
        // Las que solo muestran un texto ya se atendieron.
        Orden::Version | Orden::Ayuda | Orden::Licencias => Ok(()),
    }
}

/// El texto de un pánico puede llevar datos: se registra solo el lugar.
fn callar_panicos() {
    std::panic::set_hook(Box::new(|panico| match panico.location() {
        Some(lugar) => eprintln!("getfactura: falla interna en {lugar}"),
        None => eprintln!("getfactura: falla interna"),
    }));
}

#[tokio::main]
async fn servir(datos: &Datos, puerto: u16, abrir: bool) -> Result<(), String> {
    let ruta = &datos.ruta();
    let plazo = Instant::now() + PLAZO_DE_ABRIR;
    let base = loop {
        match abrir_base(datos) {
            Ok(base) => break base,
            Err(ErrorAlmacen::EnUso) if abrir => {
                if mostrar_el_abierto(ruta, puerto, plazo)? {
                    return Ok(());
                }
                if Instant::now() >= plazo {
                    return Err(
                        "los datos están ocupados y getfactura no responde. Si se está \
                                cambiando una clave o recuperando un respaldo, termina eso \
                                primero. Si no, cierra getfactura e inténtalo de nuevo."
                            .to_string(),
                    );
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) => return Err(explicar(ruta, error)),
        }
    };
    let mut rutas = servidor::rutas(base.clone());
    rutas.extend(api::rutas(&api::Api::nueva(base, datos.prueba)?));

    let oyente = TcpListener::bind((Ipv4Addr::LOCALHOST, puerto))
        .await
        .map_err(|error| match error.kind() {
            ErrorKind::AddrInUse => format!(
                "el puerto {puerto} está ocupado. Cierra el programa que lo usa o elige otro con --puerto."
            ),
            _ => format!("no se pudo abrir el puerto {puerto}: {error}"),
        })?;
    let puerto = oyente
        .local_addr()
        .map_err(|error| format!("no se pudo leer el puerto: {error}"))?
        .port();

    // Se registran antes de anunciar la dirección: desde ahí ya se puede cerrar limpio.
    let cierre = pedido_de_cierre()?;
    let mismo_cierre = pedido_de_cierre()?;
    // Sin esta nota solo falla abrir por segunda vez: no impide trabajar.
    let nota = navegador::anotar_puerto(ruta, puerto)
        .inspect_err(|error| eprintln!("getfactura: no se pudo anotar el puerto: {error}"));
    // La nota se suelta antes que el puerto: después, ese puerto puede ser de otro.
    let cierre = async move {
        cierre.await;
        drop(nota);
    };
    let servidor =
        axum::serve(oyente, servidor::aplicacion(rutas, puerto)).with_graceful_shutdown(cierre);
    let direccion = navegador::direccion(puerto);
    println!("Abre {direccion} en tu navegador");
    if datos.prueba {
        // `println!` cae si nadie lee la salida, y se llevaría al servidor.
        let _ = writeln!(
            std::io::stdout(),
            "PRUEBA: usa solo datos inventados. Los documentos que hagas aquí no valen."
        );
        if let Some(aviso) = getfactura_motor::ahora_local().ok().and_then(aviso_de_huso) {
            let _ = writeln!(std::io::stdout(), "{aviso}");
        }
    }
    if abrir {
        std::thread::spawn(move || {
            if !navegador::abrir(&direccion) {
                eprintln!(
                    "getfactura: no se pudo abrir el navegador. Ábrelo tú y escribe {direccion}"
                );
            }
        });
    }

    // Una conexión que quedó abierta no puede impedir el cierre.
    let plazo = async {
        mismo_cierre.await;
        tokio::time::sleep(PLAZO_DE_CIERRE).await;
    };
    tokio::select! {
        resultado = servidor => resultado.map_err(|error| format!("el servidor se detuvo: {error}")),
        () = plazo => Ok(()),
    }
}

/// Otro getfactura tiene estos datos. `true` si es el que se quería abrir y ya se mostró;
/// `false` si todavía no se sabe: está partiendo o cerrando, o no es un servidor.
fn mostrar_el_abierto(ruta: &Path, puerto: u16, plazo: Instant) -> Result<bool, String> {
    let Some(nota) = navegador::Nota::leer(ruta) else {
        return Ok(false);
    };
    let anotado = nota.puerto;
    let direccion = navegador::direccion(anotado);
    if anotado != puerto {
        return Err(format!(
            "getfactura ya está abierto con estos datos en {direccion}. \
             Usa esa dirección, o ciérralo antes de abrirlo en otro puerto."
        ));
    }
    // Se mira de nuevo: si cerró entremedio, pudo responder otro.
    if !navegador::responde(anotado, plazo) || !nota.vigente() {
        return Ok(false);
    }
    if !navegador::abrir(&direccion) {
        return Err(format!(
            "ya está abierto, pero no se pudo abrir el navegador. Ábrelo tú y escribe {direccion}"
        ));
    }
    println!("getfactura ya estaba abierto en {direccion}");
    Ok(true)
}

/// Termina con Ctrl+C, SIGTERM o al cerrar la ventana.
fn pedido_de_cierre() -> Result<impl Future<Output = ()>, String> {
    let escuchar = |tipo| {
        signal(tipo).map_err(|error| format!("no se pudo preparar el cierre limpio: {error}"))
    };
    let mut ctrl_c = escuchar(SignalKind::interrupt())?;
    let mut termino = escuchar(SignalKind::terminate())?;
    let mut ventana = escuchar(SignalKind::hangup())?;
    Ok(async move {
        tokio::select! {
            _ = ctrl_c.recv() => {}
            _ = termino.recv() => {}
            _ = ventana.recv() => {}
        }
    })
}

impl Salud for Almacen {
    fn revisar(&self) -> Result<(), String> {
        Almacen::revisar(self).map_err(|error| error.to_string())
    }
}

fn abrir_base(datos: &Datos) -> Result<Arc<Almacen>, ErrorAlmacen> {
    let base = datos.abrir()?;
    // Lo vencido ya no vale aunque siga guardado: no poder borrarlo no impide arrancar.
    if let Err(error) = base.limpiar(OffsetDateTime::now_utc().unix_timestamp()) {
        eprintln!("getfactura: no se pudo borrar lo vencido: {error}");
    }
    Ok(Arc::new(base))
}

/// Por qué no se pudo usar la base, para la persona.
fn explicar(ruta: &Path, error: ErrorAlmacen) -> String {
    match error {
        // Ya dice qué pasa, dónde y cómo arreglarlo.
        ErrorAlmacen::NoSePuede(texto) => texto,
        ErrorAlmacen::SinEspacio(_) | ErrorAlmacen::DiscoNoResponde(_) => error.to_string(),
        otro => format!("no se pudo abrir {}. {otro}", ruta.display()),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use getfactura_storage::TipoSesion;

    #[test]
    fn al_arrancar_se_borra_lo_vencido() {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let datos = Datos {
            carpeta: carpeta.path().into(),
            prueba: false,
        };
        let base = datos.abrir().expect("base");
        let ana = base.crear_primer_usuario("ana", "x", 1).expect("cuenta");
        base.crear_sesion(&ana.id, TipoSesion::Api, [7; 32], 1, 5)
            .expect("sesión");
        // Con el reloj en 2 la sesión todavía vale: si falta, es porque se borró.
        assert!(base.sesion([7; 32], 2).expect("buscar").is_some());
        drop(base);
        let base = abrir_base(&datos).expect("abrir");
        assert!(base.sesion([7; 32], 2).expect("buscar").is_none());
    }

    /// Se corre a sí misma en otro proceso, porque el aviso de pánico es de todo el programa.
    #[test]
    fn el_texto_de_un_panico_no_llega_al_registro() {
        if std::env::var_os("GETFACTURA_PRUEBA_PANICO").is_some() {
            callar_panicos();
            panic!("secreto de Ana");
        }
        let hijo = std::process::Command::new(std::env::current_exe().expect("prueba"))
            .args(["--exact", "--nocapture"])
            .arg("pruebas::el_texto_de_un_panico_no_llega_al_registro")
            .env("GETFACTURA_PRUEBA_PANICO", "1")
            .output()
            .expect("hijo");
        let escrito = [hijo.stdout, hijo.stderr].concat();
        let escrito = String::from_utf8_lossy(&escrito);
        assert!(
            escrito.contains("falla interna en crates/api/src/main.rs"),
            "{escrito}"
        );
        assert!(!escrito.contains("secreto"), "{escrito}");
    }
}
