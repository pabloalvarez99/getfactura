//! El binario real: arranca, responde, se niega y se detiene.
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const CUERPO_MAXIMO: usize = 256 * 1024;

/// La carpeta de datos real nunca se toca: el entorno apunta a la temporal.
fn getfactura(carpeta: &Path, argumentos: &[&str]) -> Command {
    let mut orden = Command::new(env!("CARGO_BIN_EXE_getfactura"));
    orden
        .args(argumentos)
        .env("XDG_DATA_HOME", carpeta)
        .env("HOME", carpeta)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    orden
}

struct Programa {
    hijo: Child,
    puerto: u16,
}

impl Drop for Programa {
    fn drop(&mut self) {
        let _ = self.hijo.kill();
        let _ = self.hijo.wait();
    }
}

impl Programa {
    fn arrancar(carpeta: &Path) -> Programa {
        Programa::con(getfactura(carpeta, &["--puerto", "0"]))
    }

    fn con(mut orden: Command) -> Programa {
        let mut hijo = orden.spawn().expect("arrancar");
        let mut linea = String::new();
        BufReader::new(hijo.stdout.take().expect("salida"))
            .read_line(&mut linea)
            .expect("leer la salida");
        let puerto = linea
            .strip_prefix("Abre http://127.0.0.1:")
            .and_then(|resto| resto.strip_suffix(" en tu navegador\n"))
            .and_then(|puerto| puerto.parse().ok());
        let Some(puerto) = puerto else {
            let _ = hijo.kill();
            let _ = hijo.wait();
            panic!("primera línea inesperada: {linea:?}");
        };
        assert_ne!(puerto, 0);
        Programa { hijo, puerto }
    }

    /// Manda la petición tal cual y devuelve toda la respuesta.
    fn enviar(&self, peticion: &[u8]) -> String {
        let mut conexion = TcpStream::connect(("127.0.0.1", self.puerto)).expect("conectar");
        conexion
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("tope de espera");
        conexion.write_all(peticion).expect("escribir");
        let mut respuesta = String::new();
        conexion.read_to_string(&mut respuesta).expect("leer");
        respuesta
    }

    fn pedir(&self, ruta: &str) -> String {
        let puerto = self.puerto;
        self.enviar(
            format!("GET {ruta} HTTP/1.1\r\nHost: 127.0.0.1:{puerto}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
    }

    fn detener(&mut self, senal: &str) -> Option<i32> {
        let enviada = Command::new("kill")
            .args([senal, &self.hijo.id().to_string()])
            .status()
            .expect("kill");
        assert!(enviada.success());
        esperar(&mut self.hijo)
    }
}

/// Código de salida. Si en 15 segundos no terminó, la prueba falla.
fn esperar(hijo: &mut Child) -> Option<i32> {
    let limite = Instant::now() + Duration::from_secs(15);
    while Instant::now() < limite {
        if let Some(estado) = hijo.try_wait().expect("esperar") {
            return estado.code();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = hijo.kill();
    let _ = hijo.wait();
    panic!("el programa no terminó");
}

/// Para las órdenes que deben terminar solas.
fn correr(carpeta: &Path, argumentos: &[&str]) -> (Option<i32>, String, String) {
    terminar(getfactura(carpeta, argumentos))
}

fn terminar(mut orden: Command) -> (Option<i32>, String, String) {
    let mut hijo = orden.spawn().expect("arrancar");
    let codigo = esperar(&mut hijo);
    let Output { stdout, stderr, .. } = hijo.wait_with_output().expect("salida");
    let texto = |bytes| String::from_utf8(bytes).expect("texto");
    (codigo, texto(stdout), texto(stderr))
}

fn base_en(carpeta: &Path) -> PathBuf {
    carpeta.join("getfactura/getfactura.db")
}

fn esta_vacia(carpeta: &Path) -> bool {
    std::fs::read_dir(carpeta)
        .expect("carpeta")
        .next()
        .is_none()
}

#[test]
fn arranca_responde_se_detiene_y_vuelve() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    for _ in 0..2 {
        let mut programa = Programa::arrancar(carpeta.path());
        let pantalla = programa.pedir("/");
        assert!(pantalla.starts_with("HTTP/1.1 200 "), "{pantalla}");
        assert!(pantalla.contains("<title>getfactura</title>"));
        let salud = programa.pedir("/health");
        assert!(salud.starts_with("HTTP/1.1 200 "), "{salud}");
        assert!(salud.contains(r#""base":"ok""#), "{salud}");
        assert!(base_en(carpeta.path()).is_file());
        assert_eq!(programa.detener("-TERM"), Some(0));
    }
}

/// Se daña la base con el programa andando: `/health` tiene que notarlo.
#[test]
fn health_mira_la_base_real() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let programa = Programa::arrancar(carpeta.path());
    assert!(programa.pedir("/health").starts_with("HTTP/1.1 200 "));
    let base = base_en(carpeta.path());
    for sufijo in ["", "-wal", "-shm"] {
        let ruta = format!("{}{sufijo}", base.display());
        // Sin acortar el archivo: SQLite tiene el -shm en memoria compartida.
        let largo = std::fs::metadata(&ruta).expect("archivo").len() as usize;
        let mut archivo = std::fs::OpenOptions::new()
            .write(true)
            .open(&ruta)
            .expect("abrir");
        archivo.write_all(&vec![0; largo]).expect("dañar");
    }
    let salud = programa.pedir("/health");
    assert!(salud.starts_with("HTTP/1.1 503 "), "{salud}");
    assert!(salud.contains(r#""code":"base_no_disponible""#));
}

#[test]
fn una_segunda_copia_no_usa_la_misma_base() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let programa = Programa::arrancar(carpeta.path());
    let (codigo, salida, error) = correr(carpeta.path(), &["--puerto", "0"]);
    assert_eq!((codigo, salida.as_str()), (Some(1), ""), "{error}");
    assert!(error.contains("Otro getfactura"), "{error}");
    assert!(programa.pedir("/health").starts_with("HTTP/1.1 200 "));
}

#[test]
fn un_archivo_ajeno_se_rechaza_y_queda_igual() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let base = base_en(carpeta.path());
    std::fs::create_dir(base.parent().expect("carpeta")).expect("crear");
    std::fs::write(&base, "mis notas").expect("escribir");
    let (codigo, salida, error) = correr(carpeta.path(), &["--puerto", "0"]);
    assert_eq!((codigo, salida.as_str()), (Some(1), ""), "{error}");
    assert!(error.contains("no es de getfactura"), "{error}");
    assert_eq!(std::fs::read(&base).expect("leer"), b"mis notas");
}

#[test]
fn ctrl_c_y_cerrar_la_ventana_cierran_limpio() {
    for senal in ["-INT", "-HUP"] {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let mut programa = Programa::arrancar(carpeta.path());
        assert_eq!(programa.detener(senal), Some(0), "{senal}");
    }
}

#[test]
fn una_conexion_abierta_no_impide_cerrar() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let mut programa = Programa::arrancar(carpeta.path());
    let _callada = TcpStream::connect(("127.0.0.1", programa.puerto)).expect("conectar");
    let mut a_medias = TcpStream::connect(("127.0.0.1", programa.puerto)).expect("conectar");
    a_medias.write_all(b"GET / HTTP/1.1\r\n").expect("escribir");
    programa.pedir("/"); // el servidor ya tomó las dos anteriores
    assert_eq!(programa.detener("-TERM"), Some(0));
}

#[test]
fn host_ausente_o_repetido() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let programa = Programa::arrancar(carpeta.path());
    let host = format!("Host: 127.0.0.1:{}\r\n", programa.puerto);
    for encabezado in [String::new(), host.repeat(2)] {
        let peticion = format!("GET / HTTP/1.1\r\n{encabezado}Connection: close\r\n\r\n");
        let respuesta = programa.enviar(peticion.as_bytes());
        assert!(respuesta.starts_with("HTTP/1.1 403 "), "{respuesta}");
        assert!(respuesta.contains(r#""code":"host_no_permitido""#));
    }
}

#[test]
fn tope_del_cuerpo_con_y_sin_content_length() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let programa = Programa::arrancar(carpeta.path());
    let inicio = format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n",
        programa.puerto
    );
    for (largo, estado) in [(CUERPO_MAXIMO, "200"), (CUERPO_MAXIMO + 1, "413")] {
        let cuerpo = "a".repeat(largo);
        for peticion in [
            format!("{inicio}Content-Length: {largo}\r\n\r\n{cuerpo}"),
            format!("{inicio}Transfer-Encoding: chunked\r\n\r\n{largo:x}\r\n{cuerpo}\r\n0\r\n\r\n"),
        ] {
            let respuesta = programa.enviar(peticion.as_bytes());
            assert!(
                respuesta.starts_with(&format!("HTTP/1.1 {estado} ")),
                "{largo}: {respuesta}"
            );
            assert_eq!(
                respuesta.contains(r#""code":"cuerpo_muy_grande""#),
                estado == "413"
            );
        }
    }
}

#[test]
fn solo_escucha_en_este_equipo() {
    for direccion in ["0.0.0.0", "::1", "localhost", "192.168.0.1"] {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let (codigo, salida, error) =
            correr(carpeta.path(), &["--puerto", "0", "--direccion", direccion]);
        assert_eq!(codigo, Some(2), "{direccion}: {error}");
        assert_eq!(salida, "", "{direccion}: no debía abrir un puerto");
        assert!(error.contains("127.0.0.1"), "{error}");
        assert!(esta_vacia(carpeta.path()));
    }
}

#[test]
fn puerto_ocupado() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let ocupado = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = ocupado.local_addr().expect("dirección").port().to_string();
    let (codigo, salida, error) = correr(carpeta.path(), &["--puerto", &puerto]);
    assert_eq!(codigo, Some(1), "{error}");
    assert_eq!(salida, "");
    assert!(
        error.contains(&puerto) && error.contains("ocupado"),
        "{error}"
    );
}

#[test]
fn un_enlace_roto_se_explica_una_sola_vez() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let base = base_en(carpeta.path());
    std::fs::create_dir(base.parent().expect("carpeta")).expect("crear");
    std::os::unix::fs::symlink(carpeta.path().join("no-existe.db"), &base).expect("enlace");
    let (codigo, salida, error) = correr(carpeta.path(), &["--puerto", "0"]);
    assert_eq!((codigo, salida.as_str()), (Some(1), ""), "{error}");
    let ruta = base.display().to_string();
    assert_eq!(error.matches(&ruta).count(), 1, "{error}");
    assert!(!error.contains("no se pudo abrir"), "{error}");
}

#[test]
fn licencias_muestra_los_avisos_completos() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    // Sin `correr`: el texto no cabe en la tubería y hay que leerlo mientras sale.
    let salida = getfactura(carpeta.path(), &["--licencias"])
        .output()
        .expect("correr");
    assert_eq!(salida.status.code(), Some(0));
    assert!(salida.stdout == include_bytes!("../licencias.txt"));
    assert!(esta_vacia(carpeta.path()));

    // Quien deja de leer no provoca un aviso de falla.
    let mut hijo = getfactura(carpeta.path(), &["--licencias"])
        .spawn()
        .expect("arrancar");
    drop(hijo.stdout.take());
    let salida = hijo.wait_with_output().expect("salida");
    assert_eq!(salida.status.code(), Some(0));
    assert!(salida.stderr.is_empty());
}

#[test]
fn version_ayuda_y_ordenes_desconocidas() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let (codigo, salida, _) = correr(carpeta.path(), &["--version"]);
    assert_eq!((codigo, salida.as_str()), (Some(0), "getfactura 0.1.0\n"));

    let (codigo, ayuda, _) = correr(carpeta.path(), &["--ayuda"]);
    assert_eq!(codigo, Some(0));
    for opcion in [
        "--datos",
        "--puerto",
        "--direccion",
        "--version",
        "--ayuda",
        "--licencias",
    ] {
        assert!(ayuda.contains(opcion), "{opcion}");
    }
    for orden in ["respaldar", "restaurar", "cambiar-clave", "--abrir"] {
        assert!(ayuda.contains(orden), "{orden}");
    }
    for orden in ["respaldar", "restaurar", "cambiar-clave", "otra-cosa"] {
        let (codigo, salida, error) = correr(carpeta.path(), &[orden]);
        assert_eq!((codigo, salida.as_str()), (Some(2), ""));
        assert!(error.contains(orden), "{error}");
    }
    assert!(esta_vacia(carpeta.path()));
}

fn texto(ruta: &Path) -> &str {
    ruta.to_str().expect("ruta")
}

/// Arranca una vez, para que exista la base, y crea la cuenta de Ana.
fn con_datos() -> tempfile::TempDir {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let mut programa = Programa::arrancar(carpeta.path());
    let respuesta = pedir_cuenta(&programa, "inicio", CLAVE);
    assert!(respuesta.starts_with("HTTP/1.1 201 "), "{respuesta}");
    assert_eq!(programa.detener("-TERM"), Some(0));
    carpeta
}

const CLAVE: &str = "una clave larga";

fn pedir_cuenta(programa: &Programa, ruta: &str, clave: &str) -> String {
    let puerto = programa.puerto;
    let cuerpo = format!(r#"{{"usuario":"ana","clave":"{clave}"}}"#);
    let largo = cuerpo.len();
    programa.enviar(
        format!(
            "POST /api/v1/{ruta} HTTP/1.1\r\nHost: 127.0.0.1:{puerto}\r\n\
             Origin: http://127.0.0.1:{puerto}\r\nContent-Type: application/json\r\n\
             Content-Length: {largo}\r\nConnection: close\r\n\r\n{cuerpo}"
        )
        .as_bytes(),
    )
}

/// Si con esa clave se entra.
fn entra_con(carpeta: &Path, clave: &str) -> bool {
    let programa = Programa::arrancar(carpeta);
    let respuesta = pedir_cuenta(&programa, "sesion", clave);
    let entra = respuesta.starts_with("HTTP/1.1 200 ");
    assert!(
        entra || respuesta.starts_with("HTTP/1.1 401 "),
        "{respuesta}"
    );
    entra
}

#[test]
fn respaldar_y_restaurar_dicen_que_paso() {
    let carpeta = con_datos();
    let fuera = tempfile::tempdir().expect("carpeta");
    let respaldo = fuera.path().join("copia.db");
    let respaldar = ["respaldar", texto(&respaldo)];
    let (codigo, salida, error) = correr(carpeta.path(), &respaldar);
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    assert!(salida.contains(texto(&respaldo)), "{salida}");
    let (codigo, _, error) = correr(carpeta.path(), &respaldar);
    assert_eq!(codigo, Some(1));
    assert!(error.contains("Elige otro nombre"), "{error}");
    let lejos = fuera.path().join("no-existe/copia.db");
    let (codigo, _, error) = correr(carpeta.path(), &["respaldar", texto(&lejos)]);
    assert_eq!(codigo, Some(1));
    assert!(error.contains("Revisa que esa carpeta exista"), "{error}");

    let (codigo, salida, error) = correr(carpeta.path(), &["restaurar", texto(&respaldo)]);
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    let anterior = salida.split('\'').nth(1).expect("dónde quedó");
    assert!(anterior.contains(".antes-de-restaurar-"), "{salida}");
    assert!(Path::new(anterior).is_file(), "{salida}");
    assert!(entra_con(carpeta.path(), CLAVE));

    let ajeno = fuera.path().join("notas.txt");
    std::fs::write(&ajeno, "mis notas").expect("escribir");
    for (archivo, pista) in [(&lejos, "no existe"), (&ajeno, "no es un respaldo")] {
        let (codigo, salida, error) = correr(carpeta.path(), &["restaurar", texto(archivo)]);
        assert_eq!((codigo, salida.as_str()), (Some(1), ""));
        assert!(error.contains(pista), "{error}");
    }
}

/// El texto es el de las apps; qué orden escribir lo agrega solo la terminal.
#[test]
fn respaldar_datos_danados_dice_como_recuperarlos() {
    let carpeta = con_datos();
    let base = base_en(carpeta.path());
    let mut datos = std::fs::read(&base).expect("leer");
    datos[4096..].fill(0xff);
    std::fs::write(&base, datos).expect("dañar");
    let copia = carpeta.path().join("copia.db");
    let (codigo, salida, error) = correr(carpeta.path(), &["respaldar", texto(&copia)]);
    assert_eq!((codigo, salida.as_str()), (Some(1), ""));
    assert_eq!(
        error,
        "getfactura: Los datos de este equipo están dañados. Recupera tu último respaldo. \
         Escribe: getfactura restaurar <archivo>\n"
    );
    assert!(!copia.exists());
}

#[test]
fn sin_datos_las_ordenes_no_crean_nada() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let fuera = tempfile::tempdir().expect("carpeta");
    let copia = fuera.path().join("copia.db");
    for argumentos in [["respaldar", texto(&copia)], ["cambiar-clave", "ana"]] {
        let (codigo, _, error) = correr(carpeta.path(), &argumentos);
        assert_eq!(codigo, Some(1), "{error}");
        assert!(error.contains("no hay datos de getfactura"), "{error}");
    }
    assert!(esta_vacia(carpeta.path()) && esta_vacia(fuera.path()));
}

#[test]
fn las_ordenes_muestran_tal_cual_por_que_no_se_puede() {
    let carpeta = con_datos();
    let respaldo = carpeta.path().join("copia.db");
    let (codigo, _, error) = correr(carpeta.path(), &["respaldar", texto(&respaldo)]);
    assert_eq!(codigo, Some(0), "{error}");
    let roto = carpeta.path().join("disco");
    std::os::unix::fs::symlink("/no/existe", &roto).expect("enlace");
    for orden in [["restaurar", texto(&respaldo)], ["cambiar-clave", "ana"]] {
        let argumentos = [&orden[..], &["--datos", texto(&roto)]].concat();
        let (codigo, _, error) = correr(carpeta.path(), &argumentos);
        assert_eq!(codigo, Some(1));
        let esperado = format!("getfactura: '{}' es un enlace", texto(&roto));
        assert!(error.starts_with(&esperado), "{error}");
    }
}

/// Corre `cambiar-clave` con esa entrada.
fn cambiar_clave(carpeta: &Path, usuario: &str, entrada: &[u8]) -> (Option<i32>, String) {
    let mut hijo = getfactura(carpeta, &["cambiar-clave", usuario])
        .stdin(Stdio::piped())
        .spawn()
        .expect("arrancar");
    let mut teclado = hijo.stdin.take().expect("entrada");
    // Puede rechazar la orden antes de leer.
    let _ = teclado.write_all(entrada);
    drop(teclado);
    let codigo = esperar(&mut hijo);
    let salida = hijo.wait_with_output().expect("salida");
    let escrito = [salida.stdout, salida.stderr].concat();
    (codigo, String::from_utf8(escrito).expect("texto"))
}

#[test]
fn cambiar_la_clave_por_la_entrada() {
    let carpeta = con_datos();
    let nueva = " con espacios  ";
    let (codigo, escrito) = cambiar_clave(carpeta.path(), "ana", format!("{nueva}\n").as_bytes());
    assert_eq!(codigo, Some(0), "{escrito}");
    assert!(!escrito.contains(nueva));
    assert!(entra_con(carpeta.path(), nueva));
    assert!(!entra_con(carpeta.path(), CLAVE));

    for (usuario, entrada) in [
        ("ana", &b"corta"[..]),
        ("ana", b""),
        ("ana", b"no es texto \xff\xfe\n"),
        ("fantasma", b"otra clave larga\n"),
    ] {
        let (codigo, escrito) = cambiar_clave(carpeta.path(), usuario, entrada);
        assert_eq!(codigo, Some(1), "{escrito}");
        assert!(!escrito.contains("corta") && !escrito.contains("otra clave larga"));
    }
    let programa = Programa::arrancar(carpeta.path());
    let (codigo, escrito) = cambiar_clave(carpeta.path(), "ana", b"otra clave larga\n");
    assert_eq!(codigo, Some(1));
    assert!(escrito.contains("Ciérralo primero"), "{escrito}");
    drop(programa);
    assert!(entra_con(carpeta.path(), nueva));
}

/// Al final muestra si el eco volvió.
fn en_terminal(carpeta: &Path, teclas: &[u8]) -> String {
    let programa = env!("CARGO_BIN_EXE_getfactura");
    // La trampa deja que `sh` siga después de Ctrl+C y Ctrl+\\.
    let orden =
        format!("trap : INT QUIT; '{programa}' cambiar-clave ana; echo \"salida $?\"; stty -a");
    terminal(carpeta, &orden, teclas, Duration::from_secs(30))
        .unwrap_or_else(|visto| panic!("no terminó a tiempo: {visto}"))
}

/// Corre una orden en una terminal de verdad, que da `script`, y escribe cuando pide la clave.
/// Si no termina a tiempo la mata, con todo lo que abrió, y devuelve en `Err` lo que se vio.
fn terminal(carpeta: &Path, orden: &str, teclas: &[u8], tope: Duration) -> Result<String, String> {
    let limite = Instant::now() + tope;
    let mut hijo = Command::new("script")
        .args(["-qec", &format!("echo \"grupo $$\"; {orden}"), "/dev/null"])
        .env("SHELL", "/bin/sh")
        .env("XDG_DATA_HOME", carpeta)
        .env("HOME", carpeta)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("script");
    let mut teclado = hijo.stdin.take().expect("entrada");
    let mut pantalla = hijo.stdout.take().expect("salida");
    // Leer no tiene tope: se hace en otro hilo y aquí se espera con uno.
    let (manda, llega) = mpsc::channel();
    std::thread::spawn(move || {
        let mut parte = [0; 1024];
        while let Ok(leidos @ 1..) = pantalla.read(&mut parte) {
            if manda.send(parte[..leidos].to_vec()).is_err() {
                break;
            }
        }
    });
    let (mut visto, mut escrito) = (Vec::new(), false);
    loop {
        match llega.recv_timeout(limite.saturating_duration_since(Instant::now())) {
            Ok(parte) => visto.extend(parte),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let visto = String::from_utf8_lossy(&visto).into_owned();
                // `script` le da a la orden un grupo propio, con el número de su `sh`.
                if let Some(grupo) = grupo(&visto) {
                    let _ = Command::new("kill").args(["-KILL", "--", &grupo]).status();
                }
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err(visto);
            }
        }
        // Se escribe recién cuando lo pide, como una persona.
        if !escrito && String::from_utf8_lossy(&visto).contains("(no se verá): ") {
            teclado.write_all(teclas).expect("escribir");
            escrito = true;
        }
    }
    esperar(&mut hijo);
    Ok(String::from_utf8(visto).expect("texto"))
}

/// El grupo de la orden, como lo pide `kill`: `-123`.
fn grupo(visto: &str) -> Option<String> {
    let numero = visto.lines().next()?.strip_prefix("grupo ")?;
    let numero: u32 = numero.trim().parse().ok()?;
    Some(format!("-{numero}"))
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: la terminal la da su `script`, y el de Mac recibe otras opciones"
)]
fn una_terminal_que_no_termina_se_cierra_entera() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let porfiada = "trap '' HUP INT TERM; printf '(no se verá): '; sleep 300; sleep 300";
    let inicio = Instant::now();
    let visto = terminal(carpeta.path(), porfiada, b"x", Duration::from_secs(2));
    let visto = visto.expect_err("no debía terminar");
    assert!(inicio.elapsed() < Duration::from_secs(10));
    let grupo = grupo(&visto).expect("grupo");
    let limite = Instant::now() + Duration::from_secs(5);
    let vive = || {
        let mirar = Command::new("kill").args(["-0", "--", &grupo]).output();
        mirar.expect("kill").status.success()
    };
    while vive() {
        assert!(Instant::now() < limite, "quedó algo andando en {grupo}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "solo en Linux: la terminal la da su `script`, y el de Mac recibe otras opciones"
)]
fn en_la_terminal_la_clave_no_se_ve() {
    let carpeta = con_datos();
    let visto = en_terminal(carpeta.path(), b"clave a escondidas\n");
    assert!(visto.contains("salida 0"), "{visto}");
    assert!(!visto.contains("escondidas"), "{visto}");
    assert!(
        visto.contains(" echo ") && !visto.contains("-echo "),
        "{visto}"
    );
    assert!(entra_con(carpeta.path(), "clave a escondidas"));

    // Ctrl+C y Ctrl+\ a medio escribir: no cambia nada y la terminal vuelve a mostrar lo que se
    // escribe.
    for teclas in [b"a medias\x03", b"a medias\x1c"] {
        let visto = en_terminal(carpeta.path(), teclas);
        assert!(visto.contains("salida 1"), "{visto}");
        assert!(
            visto.contains(" echo ") && !visto.contains("-echo "),
            "{visto}"
        );
    }
    assert!(entra_con(carpeta.path(), "clave a escondidas"));
}

/// Un `xdg-open` de mentira que anota lo que le piden. Es el único programa del PATH: el
/// navegador real no se puede abrir desde aquí.
struct Navegador(tempfile::TempDir);

impl Navegador {
    fn nuevo() -> Navegador {
        use std::os::unix::fs::PermissionsExt;
        let carpeta = tempfile::tempdir().expect("carpeta");
        let ruta = carpeta.path().join("xdg-open");
        let anota = "#!/bin/sh\necho \"$1\" >> \"${0%/*}/pedidos\"\n";
        std::fs::write(&ruta, anota).expect("escribir");
        let permiso = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&ruta, permiso).expect("permiso");
        Navegador(carpeta)
    }

    fn orden(&self, carpeta: &Path, puerto: u16) -> Command {
        let mut orden = getfactura(carpeta, &["--abrir", "--puerto", &puerto.to_string()]);
        orden.env("PATH", self.0.path());
        orden
    }

    #[track_caller]
    fn pidieron(&self, puertos: &[u16]) {
        let esperado: String = puertos
            .iter()
            .map(|puerto| format!("http://127.0.0.1:{puerto}\n"))
            .collect();
        let limite = Instant::now() + Duration::from_secs(10);
        loop {
            let pedidos = std::fs::read_to_string(self.0.path().join("pedidos"));
            let pedidos = pedidos.unwrap_or_default();
            if pedidos == esperado {
                return;
            }
            assert!(Instant::now() < limite, "{pedidos:?} y no {esperado:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn abrir_levanta_y_la_segunda_vez_solo_muestra() {
    use std::os::unix::fs::PermissionsExt;
    let (carpeta, navegador) = (tempfile::tempdir().expect("carpeta"), Navegador::nuevo());
    let mut programa = Programa::con(navegador.orden(carpeta.path(), 0));
    let puerto = programa.puerto;
    navegador.pidieron(&[puerto]);
    let nota = carpeta.path().join("getfactura/getfactura.db.puerto");
    let modo = std::fs::metadata(nota).expect("nota").permissions().mode();
    assert_eq!(modo & 0o777, 0o600);

    let (codigo, salida, error) = terminar(navegador.orden(carpeta.path(), puerto));
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    assert!(salida.contains("ya estaba abierto"), "{salida}");
    navegador.pidieron(&[puerto, puerto]);
    assert!(programa.pedir("/health").starts_with("HTTP/1.1 200 "));

    // Cerrado, vuelve a levantarse aunque quede la nota de la vez anterior.
    assert_eq!(programa.detener("-TERM"), Some(0));
    let otra_vez = Programa::con(navegador.orden(carpeta.path(), 0));
    let nuevo = otra_vez.puerto;
    let (codigo, _, error) = terminar(navegador.orden(carpeta.path(), nuevo));
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    navegador.pidieron(&[puerto, puerto, nuevo, nuevo]);
}

#[test]
fn abrir_no_muestra_un_getfactura_con_otros_datos() {
    let (mia, ajena) = (
        tempfile::tempdir().expect("1"),
        tempfile::tempdir().expect("2"),
    );
    let navegador = Navegador::nuevo();
    let otro = Programa::arrancar(ajena.path());
    // Mis datos están libres, pero en ese puerto atiende otro.
    let (codigo, _, error) = terminar(navegador.orden(mia.path(), otro.puerto));
    assert_eq!(codigo, Some(1));
    assert!(error.contains("ocupado"), "{error}");
    // Mis datos están abiertos en otro puerto.
    let mio = Programa::arrancar(mia.path());
    let (codigo, _, error) = terminar(navegador.orden(mia.path(), otro.puerto));
    assert_eq!(codigo, Some(1));
    let donde = format!("http://127.0.0.1:{}", mio.puerto);
    assert!(error.contains(&donde), "{error}");
    navegador.pidieron(&[]);
}

#[test]
fn sin_navegador_igual_funciona_y_lo_dice() {
    let (carpeta, vacia) = (
        tempfile::tempdir().expect("1"),
        tempfile::tempdir().expect("2"),
    );
    let orden = |puerto: u16| {
        let mut orden = getfactura(
            carpeta.path(),
            &["--abrir", "--puerto", &puerto.to_string()],
        );
        orden.env("PATH", vacia.path());
        orden
    };
    let mut programa = Programa::con(orden(0));
    let direccion = format!("http://127.0.0.1:{}", programa.puerto);
    let (codigo, _, error) = terminar(orden(programa.puerto));
    assert_eq!(codigo, Some(1));
    assert!(error.contains(&direccion), "{error}");
    assert!(programa.pedir("/health").starts_with("HTTP/1.1 200 "));
    assert_eq!(programa.detener("-TERM"), Some(0));
    let mut aviso = String::new();
    let mut errores = programa.hijo.stderr.take().expect("errores");
    errores.read_to_string(&mut aviso).expect("leer");
    assert!(aviso.contains(&direccion), "{aviso}");
}

/// Los datos tomados por alguien que no es un servidor, como `cambiar-clave`.
fn tomar(carpeta: &Path) -> File {
    let candado = File::open(base_en(carpeta).with_extension("db.candado")).expect("candado");
    candado.try_lock().expect("tomar los datos");
    candado
}

fn nota_en(carpeta: &Path) -> PathBuf {
    base_en(carpeta).with_extension("db.puerto")
}

#[test]
fn abrir_no_cree_una_nota_sin_candado() {
    let (carpeta, ajena) = (con_datos(), tempfile::tempdir().expect("carpeta"));
    let navegador = Navegador::nuevo();
    let otro = Programa::arrancar(ajena.path());
    let _tomados = tomar(carpeta.path());
    let nota = nota_en(carpeta.path());
    std::fs::write(&nota, format!("{}\n", otro.puerto)).expect("nota");
    // Otro `--abrir` que la está mirando no la vuelve buena.
    let mirando = File::open(&nota).expect("nota");
    mirando.try_lock_shared().expect("mirar");
    for puerto in [otro.puerto, 0] {
        let inicio = Instant::now();
        let (codigo, salida, error) = terminar(navegador.orden(carpeta.path(), puerto));
        assert_eq!((codigo, salida.as_str()), (Some(1), ""), "{error}");
        assert!(error.contains("cambiando una clave"), "{error}");
        assert!(!error.contains("http"), "{error}");
        assert!(inicio.elapsed() < Duration::from_secs(8));
    }
    navegador.pidieron(&[]);
}

#[test]
fn quien_mira_la_nota_no_estorba_al_que_parte() {
    let (carpeta, navegador) = (con_datos(), Navegador::nuevo());
    let mirando = File::open(nota_en(carpeta.path())).expect("nota");
    mirando.try_lock_shared().expect("mirar");
    let programa = Programa::arrancar(carpeta.path());
    let (codigo, _, error) = terminar(navegador.orden(carpeta.path(), programa.puerto));
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    navegador.pidieron(&[programa.puerto]);
}

/// Al cerrar deja de atender de inmediato, aunque espere a una conexión: desde ahí el puerto
/// puede ser de otro.
#[test]
fn la_nota_vale_solo_mientras_atiende() {
    let carpeta = tempfile::tempdir().expect("carpeta");
    let mut programa = Programa::arrancar(carpeta.path());
    let nota = File::open(nota_en(carpeta.path())).expect("nota");
    assert!(nota.try_lock_shared().is_err(), "sin candado");
    let mut a_medias = TcpStream::connect(("127.0.0.1", programa.puerto)).expect("conectar");
    a_medias.write_all(b"GET / HTTP/1.1\r\n").expect("escribir");
    programa.pedir("/"); // el servidor ya tomó la anterior
    let pid = programa.hijo.id().to_string();
    let enviada = Command::new("kill").args(["-TERM", &pid]).status();
    assert!(enviada.expect("kill").success());
    let limite = Instant::now() + Duration::from_secs(2);
    while nota.try_lock_shared().is_err() {
        assert!(Instant::now() < limite, "sigue tomada");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(programa.hijo.try_wait().expect("sigue").is_none());
    assert_eq!(esperar(&mut programa.hijo), Some(0));
}

#[test]
fn sin_poder_anotar_el_puerto_igual_trabaja() {
    let carpeta = con_datos();
    let nota = nota_en(carpeta.path());
    std::fs::remove_file(&nota).expect("borrar");
    std::fs::create_dir(&nota).expect("estorbo");
    let mut programa = Programa::arrancar(carpeta.path());
    assert!(programa.pedir("/health").starts_with("HTTP/1.1 200 "));
    assert_eq!(programa.detener("-TERM"), Some(0));
    let mut aviso = String::new();
    let mut errores = programa.hijo.stderr.take().expect("errores");
    errores.read_to_string(&mut aviso).expect("leer");
    assert!(aviso.contains("anotar el puerto"), "{aviso}");
}

#[test]
fn abrir_no_espera_mas_de_cinco_segundos_a_uno_que_gotea() {
    let (carpeta, navegador) = (con_datos(), Navegador::nuevo());
    let _tomados = tomar(carpeta.path());
    let gotea = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = gotea.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        for conexion in gotea.incoming() {
            std::thread::spawn(move || {
                let mut conexion = conexion.expect("conexión");
                while conexion.write_all(b"H").is_ok() {
                    std::thread::sleep(Duration::from_millis(300));
                }
            });
        }
    });
    let mut nota = File::create(nota_en(carpeta.path())).expect("nota");
    nota.try_lock().expect("candado");
    writeln!(nota, "{puerto}").expect("escribir");
    let inicio = Instant::now();
    let (codigo, _, error) = terminar(navegador.orden(carpeta.path(), puerto));
    let demora = inicio.elapsed();
    assert_eq!(codigo, Some(1), "{error}");
    assert!(error.contains("no responde"), "{error}");
    assert!(demora < Duration::from_secs(7), "{demora:?}");
    navegador.pidieron(&[]);
}

/// Mi servidor cierra justo después de que miré su nota, y otro contesta bien en ese puerto.
#[test]
fn abrir_mira_la_nota_otra_vez_antes_de_mostrar() {
    let (carpeta, navegador) = (con_datos(), Navegador::nuevo());
    let _tomados = tomar(carpeta.path());
    let otro = TcpListener::bind("127.0.0.1:0").expect("puerto");
    let puerto = otro.local_addr().expect("dirección").port();
    let mut nota = File::create(nota_en(carpeta.path())).expect("nota");
    nota.try_lock().expect("candado");
    writeln!(nota, "{puerto}").expect("escribir");
    let atiende = std::thread::spawn(move || {
        let (mut conexion, _) = otro.accept().expect("conexión");
        let (mut pedido, mut letra) = (Vec::new(), [0]);
        while !pedido.ends_with(b"\r\n\r\n") {
            conexion.read_exact(&mut letra).expect("leer");
            pedido.extend(letra);
        }
        // Soltar a mano: un hijo de otra prueba puede tener por un momento una copia del archivo.
        nota.unlock().expect("soltar");
        let salud = r#"{"estado":"ok","base":"ok","version":"0.1.0"}"#;
        write!(conexion, "HTTP/1.1 200 OK\r\n\r\n{salud}").expect("responder");
    });
    let (codigo, salida, error) = terminar(navegador.orden(carpeta.path(), puerto));
    assert_eq!((codigo, salida.as_str()), (Some(1), ""), "{error}");
    atiende.join().expect("tenía que preguntar");
    navegador.pidieron(&[]);
}

fn base_de_prueba_en(carpeta: &Path) -> PathBuf {
    carpeta.join("getfactura/getfactura-prueba.db")
}

/// Los documentos se prueban en otra base: la del negocio no cambia ni un byte.
#[test]
fn prueba_usa_su_propia_base() {
    let carpeta = con_datos();
    let normal = std::fs::read(base_en(carpeta.path())).expect("leer");
    let argumentos = ["--prueba", "--puerto", "0"];
    let mut programa = Programa::con(getfactura(carpeta.path(), &argumentos));
    // La cuenta de la otra base aquí no existe.
    let respuesta = pedir_cuenta(&programa, "inicio", "otra clave larga");
    assert!(respuesta.starts_with("HTTP/1.1 201 "), "{respuesta}");
    assert_eq!(programa.detener("-TERM"), Some(0));
    assert!(base_de_prueba_en(carpeta.path()).is_file());
    let despues = std::fs::read(base_en(carpeta.path())).expect("leer");
    assert!(normal == despues, "cambió la base del negocio");
    assert!(entra_con(carpeta.path(), CLAVE));
}

#[test]
fn sin_prueba_no_se_crea_nada_de_prueba() {
    let carpeta = con_datos();
    let nombres: Vec<_> = std::fs::read_dir(carpeta.path().join("getfactura"))
        .expect("carpeta")
        .map(|e| {
            e.expect("archivo")
                .file_name()
                .into_string()
                .expect("texto")
        })
        .filter(|n| n.contains("prueba") || n.contains("testigo") || n.contains("llave"))
        .collect();
    assert!(nombres.is_empty(), "{nombres:?}");
}

/// Una base puesta con el nombre de la otra: se niega y no cambia nada.
#[test]
fn las_dos_bases_no_se_cruzan() {
    let carpeta = con_datos();
    let copia = std::fs::read(base_en(carpeta.path())).expect("leer");
    let cambiada = base_de_prueba_en(carpeta.path());
    std::fs::write(&cambiada, &copia).expect("copiar");
    for argumentos in [
        &["--prueba", "--puerto", "0"][..],
        &["cambiar-clave", "ana", "--prueba"],
    ] {
        let (codigo, salida, error) = correr(carpeta.path(), argumentos);
        assert_eq!((codigo, salida.as_str()), (Some(1), ""), "{error}");
        assert!(error.contains("los de tu negocio"), "{error}");
        assert!(std::fs::read(&cambiada).expect("leer") == copia);
    }
}

/// El respaldo no lleva la llave, y volver a él deja la emisión en pausa: se dicen las dos cosas.
#[test]
fn respaldar_y_restaurar_la_base_de_prueba() {
    let carpeta = con_datos();
    let fuera = tempfile::tempdir().expect("carpeta");
    let respaldo = fuera.path().join("copia.db");
    let respaldar = ["respaldar", texto(&respaldo), "--prueba"];
    let (codigo, _, error) = correr(carpeta.path(), &respaldar);
    assert_eq!(codigo, Some(1));
    assert!(error.contains("no hay datos de prueba"), "{error}");

    let argumentos = ["--prueba", "--puerto", "0"];
    let mut programa = Programa::con(getfactura(carpeta.path(), &argumentos));
    pedir_cuenta(&programa, "inicio", CLAVE);
    assert_eq!(programa.detener("-TERM"), Some(0));
    let (codigo, salida, error) = correr(carpeta.path(), &respaldar);
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    assert!(salida.contains("no lleva la llave"), "{salida}");

    // Sobre la del negocio no se puede.
    let (codigo, _, error) = correr(carpeta.path(), &["restaurar", texto(&respaldo)]);
    assert_eq!(codigo, Some(1));
    assert!(error.contains("son de prueba"), "{error}");
    let restaurar = ["restaurar", texto(&respaldo), "--prueba"];
    let (codigo, salida, error) = correr(carpeta.path(), &restaurar);
    assert_eq!((codigo, error.as_str()), (Some(0), ""));
    assert!(salida.contains("último folio que usaste"), "{salida}");
    assert!(salida.contains("getfactura --prueba"), "{salida}");
}
