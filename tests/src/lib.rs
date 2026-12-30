//! Ayudas para probar el binario real. HTTP escrito a mano, para poder mandar
//! también lo que un cliente correcto nunca mandaría.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Una carpeta temporal con su ruta real, que es la que usa el programa: en Mac está tras un enlace.
pub fn tempdir() -> std::io::Result<TempDir> {
    tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)
}

const ESPERA: Duration = Duration::from_secs(30);
pub const CLAVE: &str = "una clave larga de prueba";
const DE_PRUEBA: &str = "getfactura_prueba_sesion=";
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Busca `getfactura` en `target/debug`, más arriba que la prueba. Cuánto más, depende de la
/// versión de Cargo: `deps/x` o `build/<paquete>/<huella>/out/x`.
pub fn buscar_binario(prueba: &Path) -> Result<PathBuf, String> {
    let nombre = format!("getfactura{}", std::env::consts::EXE_SUFFIX);
    prueba
        .ancestors()
        .skip(1)
        .map(|carpeta| carpeta.join(&nombre))
        .find(|ruta| ruta.is_file())
        .ok_or_else(|| {
            format!(
                "Falta el programa {nombre} junto a {}. Compílalo antes con: cargo build --locked -p getfactura",
                prueba.display()
            )
        })
}

pub fn binario() -> PathBuf {
    let prueba = std::env::current_exe().expect("ruta de la prueba");
    buscar_binario(&prueba).unwrap_or_else(|falta| panic!("{falta}"))
}

/// El binario real, siempre con una carpeta de datos de prueba.
pub fn orden(datos: &Path, argumentos: &[&str]) -> Command {
    let mut orden = Command::new(binario());
    orden
        .env("HOME", datos)
        .env("XDG_DATA_HOME", datos)
        .args(argumentos)
        .arg("--datos")
        .arg(datos);
    orden
}

/// Corre una orden que debe terminar sola. Si no termina, la detiene y falla.
pub fn correr(datos: &Path, argumentos: &[&str], entrada: &str) -> Output {
    let mut hijo = orden(datos, argumentos)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lanzar getfactura");
    let mut teclado = hijo.stdin.take().expect("entrada");
    // Puede haber terminado sin leer: eso lo decide quien llama, con la salida.
    let _ = teclado.write_all(entrada.as_bytes());
    drop(teclado);
    let limite = Instant::now() + ESPERA;
    while hijo.try_wait().expect("estado").is_none() {
        if Instant::now() > limite {
            let _ = hijo.kill();
            let salida = hijo.wait_with_output().expect("salida");
            panic!("getfactura {argumentos:?} no terminó: {salida:?}");
        }
        thread::sleep(Duration::from_millis(20));
    }
    hijo.wait_with_output().expect("salida")
}

/// Servidor en marcha. Al soltarlo se detiene.
pub struct Programa {
    hijo: Child,
    lectores: Vec<JoinHandle<String>>,
    pub puerto: u16,
}

impl Programa {
    pub fn arrancar(datos: &Path) -> Programa {
        Programa::arrancar_en(datos, 0)
    }

    /// En un puerto elegido. Con 0, uno libre.
    pub fn arrancar_en(datos: &Path, puerto: u16) -> Programa {
        Programa::intentar_en(datos, puerto)
            .unwrap_or_else(|falla| panic!("getfactura no arrancó: {falla}"))
    }

    /// `Err` trae todo lo que el programa escribió antes de rendirse.
    pub fn intentar(datos: &Path) -> Result<Programa, String> {
        Programa::intentar_en(datos, 0)
    }

    fn intentar_en(datos: &Path, puerto: u16) -> Result<Programa, String> {
        Programa::lanzar(&mut orden(datos, &["--puerto", &puerto.to_string()]))
    }

    /// Con una orden propia, que tiene que dejar el servidor atendiendo.
    pub fn lanzar(orden: &mut Command) -> Result<Programa, String> {
        let mut hijo = orden
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("lanzar getfactura");
        let (avisa, aviso) = mpsc::channel();
        let salida = leer_todo(hijo.stdout.take().expect("salida"), Some(avisa));
        let errores = leer_todo(hijo.stderr.take().expect("errores"), None);
        let mut programa = Programa {
            hijo,
            lectores: vec![salida, errores],
            puerto: 0,
        };
        match aviso.recv_timeout(ESPERA) {
            Ok(puerto) => {
                programa.puerto = puerto;
                Ok(programa)
            }
            Err(_) => {
                let _ = programa.hijo.kill();
                let estado = programa.hijo.wait().expect("estado");
                Err(format!("{estado}. {}", programa.juntar_salida()))
            }
        }
    }

    /// Cierre normal: SIGTERM. Devuelve cómo salió y todo lo que escribió.
    pub fn cerrar(mut self) -> (ExitStatus, String) {
        let aviso = Command::new("kill")
            .args(["-TERM", &self.hijo.id().to_string()])
            .status()
            .expect("kill");
        assert!(aviso.success(), "no se pudo avisar el cierre");
        let limite = Instant::now() + ESPERA;
        loop {
            if let Some(estado) = self.hijo.try_wait().expect("estado") {
                return (estado, self.juntar_salida());
            }
            assert!(Instant::now() < limite, "no cerró con SIGTERM");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Corte brusco: SIGKILL.
    pub fn matar(mut self) {
        self.hijo.kill().expect("matar");
        self.hijo.wait().expect("esperar");
    }

    fn juntar_salida(&mut self) -> String {
        self.lectores
            .drain(..)
            .map(|lector| lector.join().expect("lector"))
            .collect()
    }
}

impl Drop for Programa {
    fn drop(&mut self) {
        let _ = self.hijo.kill();
        let _ = self.hijo.wait();
    }
}

fn leer_todo(
    fuente: impl Read + Send + 'static,
    avisa: Option<mpsc::Sender<u16>>,
) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut avisa = avisa;
        let mut todo = String::new();
        for linea in BufReader::new(fuente).lines().map_while(Result::ok) {
            if let Some(puerto) = puerto_anunciado(&linea)
                && let Some(avisa) = avisa.take()
            {
                let _ = avisa.send(puerto);
            }
            todo.push_str(&linea);
            todo.push('\n');
        }
        todo
    })
}

/// «Abre http://127.0.0.1:7373 en tu navegador» → 7373.
pub fn puerto_anunciado(linea: &str) -> Option<u16> {
    let resto = linea.strip_prefix("Abre http://127.0.0.1:")?;
    resto.strip_suffix(" en tu navegador")?.parse().ok()
}

#[derive(Debug, Clone)]
pub struct Respuesta {
    pub estado: u16,
    pub encabezados: Vec<(String, String)>,
    pub cuerpo: Vec<u8>,
}

impl Respuesta {
    pub fn leer(crudo: &[u8]) -> Result<Respuesta, String> {
        let corte = crudo
            .windows(4)
            .position(|v| v == b"\r\n\r\n")
            .ok_or_else(|| format!("respuesta cortada: {:?}", String::from_utf8_lossy(crudo)))?;
        let cabeza = std::str::from_utf8(&crudo[..corte]).map_err(|e| e.to_string())?;
        let mut lineas = cabeza.split("\r\n");
        let estado = lineas
            .next()
            .and_then(|l| l.strip_prefix("HTTP/1.1 "))
            .and_then(|l| l.get(..3))
            .and_then(|n| n.parse().ok())
            .ok_or("primera línea rara")?;
        let encabezados: Vec<_> = lineas
            .filter_map(|l| l.split_once(':'))
            .map(|(n, v)| (n.to_ascii_lowercase(), v.trim().to_owned()))
            .collect();
        let cuerpo = crudo[corte + 4..].to_vec();
        let respuesta = Respuesta {
            estado,
            encabezados,
            cuerpo,
        };
        if respuesta.encabezado("transfer-encoding").is_some() {
            return Err("respuesta por trozos: esta ayuda no la entiende".into());
        }
        if let Some(largo) = respuesta.encabezado("content-length")
            && largo.parse() != Ok(respuesta.cuerpo.len())
        {
            return Err(format!(
                "dice {largo} bytes y llegaron {}",
                respuesta.cuerpo.len()
            ));
        }
        Ok(respuesta)
    }

    pub fn encabezado(&self, nombre: &str) -> Option<&str> {
        self.encabezados
            .iter()
            .find(|(n, _)| n == nombre)
            .map(|(_, v)| v.as_str())
    }

    pub fn texto(&self) -> String {
        String::from_utf8_lossy(&self.cuerpo).into_owned()
    }

    /// Exige ese estado y devuelve el JSON.
    pub fn json(&self, estado: u16) -> Value {
        assert_eq!(self.estado, estado, "{}", self.texto());
        serde_json::from_slice(&self.cuerpo).expect("JSON de respuesta")
    }

    /// Exige ese error, con la forma exacta del contrato. Devuelve el mensaje.
    pub fn error(&self, estado: u16, code: &str) -> String {
        let cuerpo = self.json(estado);
        let mensaje = cuerpo["error"]["message"].as_str().unwrap_or_default();
        assert_eq!(cuerpo, json!({"error":{"code":code,"message":mensaje}}));
        assert!(!mensaje.is_empty(), "error sin mensaje");
        let bajo = mensaje.to_lowercase();
        for interno in [
            "sqlite", "select ", "insert ", "panic", "/home", ".rs", "serde",
        ] {
            assert!(!bajo.contains(interno), "muestra detalles: {mensaje}");
        }
        mensaje.to_owned()
    }

    /// Lo que toda respuesta lleva, buena o mala.
    pub fn revisar_defensas(&self, de_la_api: bool) {
        assert_eq!(
            self.encabezado("x-content-type-options"),
            Some("nosniff"),
            "{self:?}"
        );
        assert_eq!(
            self.encabezado("referrer-policy"),
            Some("no-referrer"),
            "{self:?}"
        );
        assert_eq!(
            self.encabezado("content-security-policy"),
            Some(CSP),
            "{self:?}"
        );
        if de_la_api {
            assert_eq!(
                self.encabezado("cache-control"),
                Some("no-store"),
                "{self:?}"
            );
        }
        for (nombre, _) in &self.encabezados {
            assert!(
                !nombre.starts_with("access-control-"),
                "CORS abierto: {self:?}"
            );
        }
    }
}

/// Una petición. Los encabezados van tal cual, aunque estén mal o repetidos.
#[derive(Clone)]
pub struct Peticion {
    metodo: String,
    ruta: String,
    host: Option<String>,
    encabezados: Vec<(String, String)>,
    cuerpo: Vec<u8>,
}

impl Peticion {
    pub fn nueva(metodo: &str, ruta: &str) -> Peticion {
        Peticion {
            metodo: metodo.into(),
            ruta: ruta.into(),
            host: Some("127.0.0.1:{puerto}".into()),
            encabezados: vec![],
            cuerpo: vec![],
        }
    }

    /// `{puerto}` se cambia por el puerto real, aquí y en los encabezados.
    pub fn host(mut self, host: Option<&str>) -> Peticion {
        self.host = host.map(str::to_owned);
        self
    }

    pub fn encabezado(mut self, nombre: &str, valor: &str) -> Peticion {
        self.encabezados.push((nombre.into(), valor.into()));
        self
    }

    pub fn origen_propio(self) -> Peticion {
        self.encabezado("Origin", "http://127.0.0.1:{puerto}")
    }

    pub fn cuerpo(mut self, tipo: &str, cuerpo: impl Into<Vec<u8>>) -> Peticion {
        self.cuerpo = cuerpo.into();
        self.encabezado("Content-Type", tipo)
    }

    pub fn json(self, cuerpo: &Value) -> Peticion {
        self.cuerpo("application/json", cuerpo.to_string())
    }

    fn cruda(&self, puerto: u16) -> Vec<u8> {
        let mut texto = format!("{} {} HTTP/1.1\r\n", self.metodo, self.ruta);
        if let Some(host) = &self.host {
            texto += &format!("Host: {host}\r\n");
        }
        for (nombre, valor) in &self.encabezados {
            texto += &format!("{nombre}: {valor}\r\n");
        }
        texto += &format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.cuerpo.len()
        );
        let mut crudo = texto.replace("{puerto}", &puerto.to_string()).into_bytes();
        crudo.extend(&self.cuerpo);
        crudo
    }

    /// Envía y revisa las defensas. Si no hay respuesta entera, falla.
    pub fn enviar(&self, puerto: u16) -> Respuesta {
        let respuesta = self
            .intentar(puerto)
            .unwrap_or_else(|falla| panic!("{} {}: {falla}", self.metodo, self.ruta));
        respuesta.revisar_defensas(self.ruta.starts_with("/api/") || self.ruta == "/health");
        respuesta
    }

    /// Solo para pruebas donde el programa puede morir a mitad de camino.
    pub fn intentar(&self, puerto: u16) -> Result<Respuesta, String> {
        let falla = |e: std::io::Error| e.to_string();
        let mut conexion = TcpStream::connect(("127.0.0.1", puerto)).map_err(falla)?;
        conexion.set_read_timeout(Some(ESPERA)).map_err(falla)?;
        conexion.set_write_timeout(Some(ESPERA)).map_err(falla)?;
        // Ante un cuerpo muy grande puede responder y cortar antes de leerlo todo.
        let _ = conexion.write_all(&self.cruda(puerto));
        let mut crudo = vec![];
        let fin = conexion.read_to_end(&mut crudo);
        Respuesta::leer(&crudo).map_err(|falla| format!("{falla} ({fin:?})"))
    }
}

#[derive(Clone)]
pub enum Credencial {
    Ninguna,
    Cookie(String),
    /// Con `--prueba` tiene otro nombre.
    CookieDePrueba(String),
    Token(String),
}

/// Alguien que usa la API. Agrega Origin y sesión como lo haría la pantalla.
#[derive(Clone)]
pub struct Persona {
    pub puerto: u16,
    pub credencial: Credencial,
}

impl Persona {
    pub fn nadie(puerto: u16) -> Persona {
        Persona {
            puerto,
            credencial: Credencial::Ninguna,
        }
    }

    /// Crea la primera cuenta y queda con la cookie de la pantalla.
    pub fn primera(puerto: u16, usuario: &str) -> Persona {
        let respuesta = Persona::nadie(puerto).pedir(
            "POST",
            "/inicio",
            Some(&json!({"usuario":usuario,"clave":CLAVE})),
        );
        assert!(respuesta.json(201).get("token").is_none());
        Persona {
            puerto,
            credencial: match respuesta.encabezado("set-cookie") {
                Some(valor) if valor.starts_with(DE_PRUEBA) => {
                    Credencial::CookieDePrueba(galleta(&respuesta))
                }
                _ => Credencial::Cookie(galleta(&respuesta)),
            },
        }
    }

    /// Entra con un token de API.
    pub fn entrar(puerto: u16, usuario: &str) -> Persona {
        let respuesta = Peticion::nueva("POST", "/api/v1/sesion")
            .json(&json!({"usuario":usuario,"clave":CLAVE,"tipo":"api"}))
            .enviar(puerto);
        let cuerpo = respuesta.json(200);
        let token = cuerpo["token"].as_str().expect("token").to_owned();
        Persona {
            puerto,
            credencial: Credencial::Token(token),
        }
    }

    pub fn peticion(&self, metodo: &str, ruta: &str, cuerpo: Option<&Value>) -> Peticion {
        let mut peticion = Peticion::nueva(metodo, &format!("/api/v1{ruta}"));
        peticion = match &self.credencial {
            Credencial::Ninguna => peticion.origen_propio(),
            Credencial::Cookie(valor) => peticion
                .origen_propio()
                .encabezado("Cookie", &format!("getfactura_sesion={valor}")),
            Credencial::CookieDePrueba(valor) => peticion
                .origen_propio()
                .encabezado("Cookie", &format!("{DE_PRUEBA}{valor}")),
            Credencial::Token(token) => {
                peticion.encabezado("Authorization", &format!("Bearer {token}"))
            }
        };
        match cuerpo {
            Some(cuerpo) => peticion.json(cuerpo),
            None => peticion,
        }
    }

    pub fn pedir(&self, metodo: &str, ruta: &str, cuerpo: Option<&Value>) -> Respuesta {
        self.peticion(metodo, ruta, cuerpo).enviar(self.puerto)
    }

    pub fn ver(&self, ruta: &str) -> Value {
        self.pedir("GET", ruta, None).json(200)
    }

    pub fn crear(&self, ruta: &str, repeticion: &str, cuerpo: &Value) -> Respuesta {
        self.peticion("POST", ruta, Some(cuerpo))
            .encabezado("Idempotency-Key", repeticion)
            .enviar(self.puerto)
    }
}

/// El valor de la cookie de sesión, después de revisar sus atributos.
pub fn galleta(respuesta: &Respuesta) -> String {
    let completa = respuesta.encabezado("set-cookie").expect("Set-Cookie");
    let mut partes = completa.split(';').map(str::trim);
    let valor = partes
        .next()
        .and_then(|p| {
            p.strip_prefix("getfactura_sesion=")
                .or(p.strip_prefix(DE_PRUEBA))
        })
        .expect("nombre de la cookie")
        .to_owned();
    let atributos: Vec<_> = partes.map(str::to_ascii_lowercase).collect();
    for exigido in ["httponly", "samesite=strict", "path=/"] {
        assert!(
            atributos.iter().any(|a| a == exigido),
            "falta {exigido}: {completa}"
        );
    }
    assert!(!valor.is_empty(), "cookie vacía");
    valor
}

pub fn ficha(identificador: &str, nombre: &str) -> Value {
    json!({"identificador":identificador,"nombre":nombre,"actividad":"Panadería",
        "direccion":"Calle Inventada 123","localidad":"Ñuñoa","correo":"","telefono":""})
}

pub fn empresa(identificador: &str, nombre: &str) -> Value {
    con(&ficha(identificador, nombre), "pais", json!("CL"))
}

/// Copia de `base` con un campo puesto o cambiado.
pub fn con(base: &Value, campo: &str, valor: Value) -> Value {
    let mut copia = base.clone();
    copia[campo] = valor;
    copia
}

/// El borrador de ejemplo del contrato: total 67807.
pub fn borrador(cliente: &Value) -> Value {
    json!({"cliente_id":cliente,"fecha":"2026-12-23","notas":"","descuento_global":"5","items":[
        {"descripcion":"Harina 25 kg","cantidad":"3","precio_unitario":"15990","descuento":{"tipo":"porcentaje","valor":"10"},"impuesto":"iva"},
        {"descripcion":"Servicio exento","cantidad":"1","precio_unitario":"20000","descuento":null,"impuesto":"exento"}]})
}

pub fn id(valor: &Value) -> String {
    valor["id"].as_str().expect("id").to_owned()
}

/// RUT inventado con su dígito, por módulo 11.
pub fn rut(cuerpo: u32) -> String {
    let (mut resto, mut factor, mut suma) = (cuerpo, 2, 0);
    while resto > 0 {
        suma += resto % 10 * factor;
        resto /= 10;
        factor = if factor == 7 { 2 } else { factor + 1 };
    }
    match 11 - suma % 11 {
        11 => format!("{cuerpo}-0"),
        10 => format!("{cuerpo}-K"),
        digito => format!("{cuerpo}-{digito}"),
    }
}

/// Texto listo para ir en `?buscar=`.
pub fn en_url(texto: &str) -> String {
    texto.bytes().map(|b| format!("%{b:02X}")).collect()
}
