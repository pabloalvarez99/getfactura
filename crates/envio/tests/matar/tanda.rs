//! Una base con sus documentos: mata el programa una y otra vez, pone copias encima y compara lo
//! que quedó guardado con lo que el servidor contó por su lado.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use getfactura_domain::envio::{Estado, Motivo, Seguimiento};
use getfactura_domain::{Ficha, Item};
use getfactura_fiscal::{Certificado, FormaDePago, Tipo, prueba};
use getfactura_storage::{Almacen, ArchivoDeLlave, Emision, Repeticion};
use rusqlite::Connection;
use rust_decimal::Decimal;
use tempfile::TempDir;

use crate::programa::{BASE, FINAL, PUERTO};
use crate::servidor::{SORTEO, huella};
use crate::{ACELERA, AHORA, Azar, EMISOR, LENTO, PAPEL, RAPIDO, TANDA, nanos};

/// Cuántas veces muere el programa en cada base, antes de dejarlo terminar.
const MUERTES: u32 = 40;
/// Lo que puede tardar en saber de todos, cuando ya nadie lo mata.
const PLAZO: Duration = Duration::from_secs(90);

#[derive(Clone, Copy)]
pub struct Modo {
    pub lento: bool,
    pub copias: bool,
    pub en_disco: bool,
}

impl Modo {
    fn acelera(self) -> u32 {
        if self.lento { LENTO } else { RAPIDO }
    }
}

#[derive(Default)]
pub struct Cuenta {
    /// Los minutos del programa entre el primer «no lo tengo» y cada reenvío que hizo solo.
    minutos: Vec<u64>,
    numeros: BTreeMap<&'static str, u64>,
    estados: BTreeMap<String, u64>,
}

impl Cuenta {
    fn uno(&mut self, cual: &'static str) {
        self.van(cual, 1);
    }

    fn van(&mut self, cual: &'static str, cuantos: u64) {
        *self.numeros.entry(cual).or_default() += cuantos;
    }

    pub fn sumar(&mut self, otra: &Cuenta) {
        self.minutos.extend(&otra.minutos);
        for (cual, cuantos) in &otra.numeros {
            self.van(cual, *cuantos);
        }
        for (estado, cuantos) in &otra.estados {
            *self.estados.entry(estado.clone()).or_default() += cuantos;
        }
    }

    /// Sin esto, que nada falle no diría nada. Con pocos, algo raro puede no salir en el sorteo.
    pub fn se_probo_de_verdad(&self, son_muchos: bool) {
        for cual in [MATADO, LLEGADAS, SECRETOS] {
            assert!(self.numeros.contains_key(cual), "ninguna: {cual}");
        }
        // Si todos tardaran más, que falte la regla de la hora no se notaría.
        assert!(
            self.minutos
                .iter()
                .any(|minutos| (60..120).contains(minutos)),
            "ningún reenvío entre una y dos horas: {:?}",
            self.minutos
        );
        if !son_muchos {
            return;
        }
        for cual in [
            ENVIANDO,
            PREPARADO,
            SIN_LISTO,
            SIN_GUARDAR,
            COPIAS,
            RESPALDOS,
            DOS_VECES,
            A_MANO,
            TAPADOS,
        ] {
            assert!(self.numeros.contains_key(cual), "ninguna: {cual}");
        }
        for estado in ["Aceptado", "ConReparos", "Rechazado"] {
            assert!(self.estados.contains_key(estado), "ninguno: {estado}");
        }
    }
}

const MATADO: &str = "veces muerto con kill -9";
const ENVIANDO: &str = "de ellas, con un envío a medias";
const PREPARADO: &str = "de ellas, con el testigo escrito y la base sin confirmar";
const SIN_LISTO: &str = "de ellas, con la base confirmada y el testigo sin «listo»";
const SIN_GUARDAR: &str = "respuestas buenas al enviar que no alcanzaron a guardarse";
const COPIAS: &str = "copias puestas con cp";
const RESPALDOS: &str = "respaldos recuperados";
const SALIDAS: &str = "salidas guardadas antes de conectar";
const LLEGARON: &str = "documentos que llegaron alguna vez";
const LLEGADAS: &str = "sobres que llegaron enteros";
const DOS_VECES: &str = "documentos que llegaron dos veces sin pedirlo";
const A_MANO: &str = "documentos con reintentos pedidos por la persona";
const SIN_SUERTE: &str =
    "detenidos por demora: preguntaron un día y nunca entendieron la respuesta";
const HORAS: &str = "horas anduvo el programa, según su reloj";
const SECRETOS: &str = "semillas y tokens dados";
const TAPADOS: &str = "respuestas guardadas que repetían uno, tapado";
const ARCHIVOS: &str = "archivos revisados en busca de ellos";

impl fmt::Display for Cuenta {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (cual, cuantos) in &self.numeros {
            writeln!(f, "  {cuantos:>7} {cual}")?;
        }
        let cerca = self.minutos.iter().filter(|m| **m < 120).count();
        writeln!(
            f,
            "  {cerca:>7} reenvíos solos antes de dos horas; el más rápido, a los {:?} minutos",
            self.minutos.iter().min()
        )?;
        write!(f, "  {:?}", self.estados)
    }
}

/// Un certificado inventado, como se le pasa al programa.
pub fn certificado() -> String {
    let mut azar = getrandom::rand_core::UnwrapErr(getrandom::SysRng);
    let uno: Certificado =
        prueba::certificado("José Ñuñez", "12345678-5", &mut azar).expect("certificado");
    let texto = |bytes: &[u8]| -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() };
    let llave = uno.llave_secreta().expect("llave");
    format!("{}\n{}\n", texto(uno.der()), texto(&llave))
}

struct Llegada {
    cuando: u64,
    status: u32,
    track_id: u64,
    veredicto: String,
    huella: u64,
}

/// Lo que se ha visto guardado de un documento, en cualquiera de las copias.
#[derive(Default)]
struct Guardado {
    /// Cada salida, y si la pidió la persona después de la primera.
    salidas: HashMap<Vec<u8>, bool>,
    huellas: HashSet<u64>,
}

struct Tanda {
    modo: Modo,
    semilla: u64,
    azar: Azar,
    dir: TempDir,
    base: PathBuf,
    empresa: String,
    documentos: Vec<String>,
    entrada: String,
    servidor: Child,
    pregunta: Option<ChildStdin>,
    responde: Lines<BufReader<ChildStdout>>,
    puerto: String,
    /// Cuándo anduvo el programa, de a pedazos.
    vidas: Vec<(u64, u64)>,
    llegaron: BTreeMap<u32, Vec<Llegada>>,
    dijo: HashMap<u32, Vec<(u64, String)>>,
    secretos: HashSet<String>,
    guardado: HashMap<u32, Guardado>,
    cuenta: Cuenta,
}

impl Drop for Tanda {
    fn drop(&mut self) {
        // Solo el que abrió esta prueba.
        let _ = self.servidor.kill();
        let _ = self.servidor.wait();
        if thread::panicking() {
            eprintln!("sorteo de la base que falló: {}", self.semilla);
        }
    }
}

pub fn correr(semilla: u64, modo: Modo, certificado: &str) -> Cuenta {
    let mut tanda = Tanda::nueva(semilla, modo, certificado);
    for van in 0..MUERTES {
        tanda.una_vida();
        tanda.revisar();
        // Primero que salgan algunos: lo que todavía no sale, en una copia ya no sale solo.
        if modo.copias && van >= MUERTES / 4 {
            tanda.mover_copias();
        }
    }
    tanda.terminar();
    tanda.revisar();
    tanda.comparar();
    tanda.buscar_secretos();
    std::mem::take(&mut tanda.cuenta)
}

/// Este mismo ejecutable con otro papel, y sin nada de la persona a la vista.
fn otro(papel: &str, casa: &Path, sorteo: u64, modo: Modo) -> Command {
    let mut otro = Command::new(std::env::current_exe().expect("ruta"));
    otro.args([
        "--exact",
        "matar_el_programa_no_duplica_ni_pierde",
        "--nocapture",
    ])
    .env(PAPEL, papel)
    .env(SORTEO, sorteo.to_string())
    .env(ACELERA, modo.acelera().to_string())
    .env("HOME", casa)
    .stdin(Stdio::piped());
    for nombre in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        otro.env_remove(nombre);
    }
    otro
}

fn con_sufijo(ruta: &Path, sufijo: &str) -> PathBuf {
    let mut nombre = ruta.as_os_str().to_owned();
    nombre.push(sufijo);
    nombre.into()
}

/// La base y su diario, que es lo que copia `cp g.db*`.
fn copiar(de: &Path, a: &Path) {
    for sufijo in ["", "-wal"] {
        let (de, a) = (con_sufijo(de, sufijo), con_sufijo(a, sufijo));
        if de.exists() {
            // Sobre el mismo archivo, como hace `cp`.
            fs::write(a, fs::read(de).expect("leer")).expect("copiar");
        } else if a.exists() {
            fs::remove_file(a).expect("sacar el diario");
        }
    }
    let memoria = con_sufijo(a, "-shm");
    if memoria.exists() {
        fs::remove_file(memoria).expect("sacar");
    }
}

fn ficha(rut: &str) -> Ficha {
    Ficha {
        identificador: rut.into(),
        nombre: "Panadería Inventada".into(),
        actividad: "Panadería".into(),
        direccion: "Calle 1".into(),
        localidad: "Ñuñoa".into(),
        correo: String::new(),
        telefono: String::new(),
    }
}

/// Las facturas ya firmadas. Devuelve la empresa y los documentos.
fn llenar(base: &Path) -> (String, Vec<String>) {
    let llavero = ArchivoDeLlave::junto_a(base).expect("llave");
    let almacen = Almacen::abrir_prueba(base, Box::new(llavero)).expect("base");
    let ahora = AHORA.unix_timestamp();
    let quien = almacen.cuenta_local(ahora).expect("cuenta");
    let repeticion = Repeticion {
        usuario_id: quien.id,
        ruta: "/empresas".into(),
        clave: "una".into(),
        cuerpo_hash: [1; 32],
    };
    let empresa = almacen.crear_empresa("CL", &ficha(EMISOR), &repeticion, ahora);
    let empresa = empresa.expect("empresa").valor.id;
    almacen
        .guardar_actividades(&empresa, &[475_201])
        .expect("actividades");
    almacen
        .pedir_folios(&empresa, Tipo::Factura, TANDA as u32, AHORA)
        .expect("folios");
    let uno = |n: u64| {
        let emision = Emision {
            clave: n.to_string(),
            pedido_hash: [7; 32],
            borrador_id: None,
            tipo: Tipo::Factura,
            fecha: AHORA.date(),
            receptor: Some(ficha("77654321-7")),
            forma_de_pago: Some(FormaDePago::Contado),
            items: vec![Item {
                descripcion: format!("Pan {n}"),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(1000 + n),
                descuento: None,
                impuesto: "iva".into(),
            }],
            descuento_global: None,
            corrige: None,
        };
        let hecho = almacen.emitir(&empresa, &emision, AHORA).expect("emitir");
        assert_eq!(u64::from(hecho.valor.folio), n);
        hecho.valor.id
    };
    let documentos = (1..=TANDA).map(uno).collect();
    (empresa, documentos)
}

impl Tanda {
    fn nueva(semilla: u64, modo: Modo, certificado: &str) -> Tanda {
        let dir = if modo.en_disco {
            // Dentro de `target`; la carpeta temporal del equipo suele estar en memoria.
            tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        } else {
            tempfile::tempdir()
        };
        let dir = dir.expect("carpeta");
        fs::create_dir(dir.path().join("datos")).expect("carpeta");
        let base = dir.path().join("datos").join("g.db");
        let (empresa, documentos) = llenar(&base);
        let mut servidor = otro("servidor", dir.path(), semilla, modo)
            .stdout(Stdio::piped())
            .spawn()
            .expect("servidor");
        let mut responde = BufReader::new(servidor.stdout.take().expect("salida")).lines();
        let puerto = responde.find_map(|linea| {
            let linea = linea.expect("línea");
            Some(linea.strip_prefix("PUERTO ")?.to_string())
        });
        Tanda {
            modo,
            semilla,
            azar: Azar(semilla | 1),
            base,
            dir,
            entrada: format!("{certificado}{empresa}\n{}\n", documentos.join(" ")),
            empresa,
            documentos,
            pregunta: servidor.stdin.take(),
            servidor,
            responde,
            puerto: puerto.expect("puerto"),
            vidas: vec![],
            llegaron: BTreeMap::new(),
            dijo: HashMap::new(),
            secretos: HashSet::new(),
            guardado: HashMap::new(),
            cuenta: Cuenta::default(),
        }
    }

    fn salida(&self) -> PathBuf {
        self.dir.path().join("salida.txt")
    }

    fn abrir_programa(&mut self, final_: bool) -> Child {
        let sorteo = self.azar.hasta(u64::MAX);
        let archivo = || {
            let abrir = File::options()
                .create(true)
                .append(true)
                .open(self.salida());
            abrir.expect("salida")
        };
        // Queda solo lo de esta vez.
        drop(File::create(self.salida()).expect("salida"));
        let mut programa = otro("programa", self.dir.path(), sorteo, self.modo);
        programa
            .env(BASE, &self.base)
            .env(PUERTO, &self.puerto)
            .stdout(archivo())
            .stderr(archivo());
        if final_ {
            programa.env(FINAL, "sí");
        }
        let mut programa = programa.spawn().expect("programa");
        let mut entrada = programa.stdin.take().expect("entrada");
        entrada
            .write_all(self.entrada.as_bytes())
            .expect("escribir");
        programa
    }

    fn anoto_su_vida(&mut self) {
        let hasta = nanos(SystemTime::now());
        let salida = fs::read_to_string(self.salida()).expect("salida");
        let desde = salida.lines().find_map(|l| l.strip_prefix("ANDA "));
        if let Some(desde) = desde {
            self.vidas.push((desde.parse().expect("hora"), hasta));
        }
    }

    /// Lo abre y lo mata en cualquier momento, también antes de que alcance a abrir la base.
    fn una_vida(&mut self) {
        let mut programa = self.abrir_programa(false);
        let vida = if self.azar.toca(8) { 25 } else { 250 };
        thread::sleep(Duration::from_micros(self.azar.hasta(vida * 1000)));
        programa.kill().expect("matar");
        let como = programa.wait().expect("esperar");
        self.anoto_su_vida();
        let salida = fs::read_to_string(self.salida()).expect("salida");
        assert_eq!(como.code(), None, "terminó antes: {salida}");
        self.cuenta.uno(MATADO);
    }

    fn terminar(&mut self) {
        let mut programa = self.abrir_programa(true);
        let desde = Instant::now();
        let como = loop {
            if let Some(como) = programa.try_wait().expect("mirar") {
                break como;
            }
            if desde.elapsed() > PLAZO {
                programa.kill().expect("matar");
                programa.wait().expect("esperar");
                panic!("no termina: {:?}", self.estados());
            }
            thread::sleep(Duration::from_millis(5));
        };
        self.anoto_su_vida();
        let salida = fs::read_to_string(self.salida()).expect("salida");
        assert!(como.success() && salida.contains("TERMINO"), "{salida}");
    }

    /// Lo que el servidor contó desde la última vez.
    fn preguntar(&mut self) {
        let pregunta = self.pregunta.as_mut().expect("servidor");
        pregunta.write_all(b"\n").expect("preguntar");
        for linea in self.responde.by_ref() {
            let linea = linea.expect("línea");
            let partes: Vec<&str> = linea.split(' ').collect();
            let numero = |texto: &str| texto.parse::<u64>().expect("número");
            match partes[..] {
                ["LLEGO", folio, cuando, status, track_id, veredicto, huella] => self
                    .llegaron
                    .entry(numero(folio) as u32)
                    .or_default()
                    .push(Llegada {
                        cuando: numero(cuando),
                        status: numero(status) as u32,
                        track_id: numero(track_id),
                        veredicto: veredicto.into(),
                        huella: numero(huella),
                    }),
                ["DIJO", folio, cuando, codigo] => {
                    let dijo = self.dijo.entry(numero(folio) as u32).or_default();
                    dijo.push((numero(cuando), codigo.into()));
                }
                ["SECRETO", secreto] => {
                    self.secretos.insert(secreto.into());
                }
                ["ESO", "ES", "TODO"] => return,
                _ => {}
            }
        }
        panic!("se cayó el servidor falso");
    }

    /// Con el programa muerto: todo lo que ya llegó estaba guardado antes, y con esos bytes.
    fn revisar(&mut self) {
        self.preguntar();
        // Se lee en otra copia: abrir la de verdad la cambiaría.
        let foto = self.dir.path().join("foto.db");
        copiar(&self.base, &foto);
        let con = Connection::open(&foto).expect("foto");
        let mut a_medias = 0;
        {
            let mut leer = con
                .prepare(
                    "SELECT d.folio, h.salida, h.a_mano FROM envio_historia h
                     JOIN documentos d ON d.id = h.documento_id WHERE h.hecho = 'sale'",
                )
                .expect("historia");
            let mut filas = leer.query([]).expect("historia");
            while let Some(f) = filas.next().expect("fila") {
                let suyo = self.guardado.entry(f.get(0).expect("folio")).or_default();
                suyo.salidas
                    .insert(f.get(1).expect("salida"), f.get(2).expect("a mano"));
            }
            let mut leer = con
                .prepare(
                    "SELECT d.folio, e.sobre, e.estado = 'enviando', e.track_id FROM envios e
                     JOIN documentos d ON d.id = e.documento_id WHERE e.sobre IS NOT NULL",
                )
                .expect("envíos");
            let mut filas = leer.query([]).expect("envíos");
            while let Some(f) = filas.next().expect("fila") {
                let folio: u32 = f.get(0).expect("folio");
                let suyo = self.guardado.entry(folio).or_default();
                suyo.huellas
                    .insert(huella(&f.get::<_, Vec<u8>>(1).expect("sobre")));
                if f.get(2).expect("estado") {
                    a_medias += 1;
                    let ultima = self.llegaron.get(&folio).and_then(|van| van.last());
                    let vida = self.vidas.last().map_or(0, |vida| vida.0);
                    if ultima.is_some_and(|l| l.status == 0 && l.cuando > vida) {
                        self.cuenta.uno(SIN_GUARDAR);
                    }
                }
            }
        }
        assert!(a_medias <= 1, "{a_medias} envíos a la vez");
        self.cuenta.van(ENVIANDO, a_medias);
        // Después de notarse como copia, nada sale si no lo pide la persona.
        let solos = "SELECT count(*) FROM envio_historia s
             WHERE s.hecho = 'sale' AND s.a_mano = 0 AND EXISTS (SELECT 1 FROM envio_historia c
                 WHERE c.documento_id = s.documento_id AND c.hecho = 'copia' AND c.id < s.id)";
        let solos: u32 = con.query_row(solos, [], |f| f.get(0)).expect("historia");
        assert_eq!(solos, 0, "una copia mandó algo sola");
        self.mirar_testigo(&con);
        for (folio, llegadas) in &self.llegaron {
            let guardado = self.guardado.get(folio);
            let salidas = guardado.map_or(0, |g| g.salidas.len());
            assert!(
                llegadas.len() <= salidas,
                "el {folio} llegó {} veces y hay {salidas} salidas guardadas",
                llegadas.len()
            );
            for llegada in llegadas {
                assert!(
                    guardado.is_some_and(|g| g.huellas.contains(&llegada.huella)),
                    "el {folio} llegó con otros bytes"
                );
            }
        }
        if self.azar.toca(4) {
            self.buscar_secretos();
        }
    }

    /// En qué paso de guardar la salida, o de cerrarla, murió.
    fn mirar_testigo(&mut self, con: &Connection) {
        let testigo = fs::read_to_string(con_sufijo(&self.base, ".testigo").join("testigo"))
            .expect("testigo");
        let dato = |nombre: &str| {
            let dato = testigo.lines().find_map(|l| l.strip_prefix(nombre));
            dato.expect("dato").trim().to_string()
        };
        let marca = "SELECT lower(hex(marca)) FROM base";
        let marca: String = con.query_row(marca, [], |f| f.get(0)).expect("marca");
        if let Some(prepara) = dato("prepara ").strip_suffix(" envio") {
            if prepara == marca {
                self.cuenta.uno(SIN_LISTO);
            } else if dato("marca ") == marca {
                self.cuenta.uno(PREPARADO);
            }
        }
    }

    /// Con el programa muerto, guarda una copia o pone encima una anterior.
    fn mover_copias(&mut self) {
        let copia = self.dir.path().join("copia.db");
        match self.azar.hasta(10) {
            0..=3 => copiar(&self.base, &copia),
            4 if copia.exists() => {
                self.buscar_secretos();
                copiar(&copia, &self.base);
                self.cuenta.uno(COPIAS);
            }
            5 => {
                let mut respaldos: Vec<PathBuf> = fs::read_dir(self.dir.path().join("datos"))
                    .expect("carpeta")
                    .map(|archivo| archivo.expect("archivo").path())
                    .filter(|ruta| ruta.extension().is_some_and(|e| e == "respaldo"))
                    .collect();
                respaldos.sort();
                if respaldos.is_empty() {
                    return;
                }
                self.buscar_secretos();
                let cual = self.azar.hasta(respaldos.len() as u64) as usize;
                let ahora = AHORA.unix_timestamp();
                let hecho = Almacen::restaurar_prueba(&respaldos[cual], &self.base, ahora)
                    .expect("recuperar");
                fs::remove_file(hecho.anterior.expect("anterior")).expect("sacar");
                self.cuenta.uno(RESPALDOS);
            }
            _ => {}
        }
    }

    /// Los bytes de la carpeta entera: base, diario, testigo, respaldos, copias y la salida.
    fn buscar_secretos(&mut self) {
        self.preguntar();
        fn revisar(carpeta: &Path, secretos: &HashSet<String>, vistos: &mut u64) {
            for archivo in fs::read_dir(carpeta).expect("carpeta") {
                let ruta = archivo.expect("archivo").path();
                if ruta.is_dir() {
                    revisar(&ruta, secretos, vistos);
                } else {
                    *vistos += 1;
                    let hay = secreto_en(&fs::read(&ruta).expect("leer"), secretos);
                    assert_eq!(hay, None, "en {}", ruta.display());
                }
            }
        }
        let mut vistos = 0;
        revisar(self.dir.path(), &self.secretos, &mut vistos);
        self.cuenta.van(ARCHIVOS, vistos);
    }

    /// Como los ve la persona al abrir el programa: folio 1, folio 2…
    fn estados(&self) -> Vec<Seguimiento> {
        let llavero = ArchivoDeLlave::junto_a(&self.base).expect("llave");
        let almacen = Almacen::abrir_prueba(&self.base, Box::new(llavero)).expect("abrir");
        let uno = |id: &String| almacen.envio(&self.empresa, id).expect("envío").0;
        self.documentos.iter().map(uno).collect()
    }

    /// Las veces que llegó cada uno, y si su estado es lo que el servidor contestó.
    fn comparar(&mut self) {
        let con = Connection::open(&self.base).expect("base");
        let tapados = "SELECT count(*) FROM envio_historia WHERE dicho LIKE '%[tapado]%'";
        let tapados: u32 = con.query_row(tapados, [], |f| f.get(0)).expect("historia");
        self.cuenta.van(TAPADOS, tapados.into());
        self.cuenta.van(SECRETOS, self.secretos.len() as u64);
        let andando: u64 = self.vidas.iter().map(|vida| vida.1 - vida.0).sum();
        self.cuenta.van(
            HORAS,
            andando * u64::from(self.modo.acelera()) / 3_600_000_000_000,
        );
        let salida = fs::read_to_string(self.salida()).expect("salida");
        let nada = [];
        for (folio, va) in (1..).zip(self.estados()) {
            let estado = va.estado;
            let llegadas = self.llegaron.get(&folio).map_or(&nada[..], |van| van);
            let dijo = self.dijo.get(&folio).map_or(&[][..], |dijo| dijo);
            let a_mano = self
                .guardado
                .get(&folio)
                .map_or(0, |g| g.salidas.values().filter(|a_mano| **a_mano).count());
            let salidas = self.guardado.get(&folio).map_or(0, |g| g.salidas.len());
            self.cuenta.van(SALIDAS, salidas as u64);
            self.cuenta.van(LLEGADAS, llegadas.len() as u64);
            if !llegadas.is_empty() {
                self.cuenta.uno(LLEGARON);
            }
            let caso = || {
                let llegadas = llegadas
                    .iter()
                    .map(|l| (l.cuando, l.status, l.track_id, &l.veredicto));
                format!(
                    "{folio}: {estado:?}, {a_mano} a mano, {:?}, {dijo:?}, vidas {:?}",
                    llegadas.collect::<Vec<_>>(),
                    self.vidas
                )
            };
            assert!(llegadas.len() <= 2 + a_mano, "de más: {}", caso());
            for par in llegadas.windows(2) {
                let entre = par[0].cuando..par[1].cuando;
                let no: Vec<u64> = dijo
                    .iter()
                    .filter(|(cuando, codigo)| entre.contains(cuando) && codigo == "FAU")
                    .map(|(cuando, _)| *cuando)
                    .collect();
                // La persona puede reintentar antes, si le dijeron claramente que no.
                assert!(no.len() >= if a_mano == 0 { 3 } else { 1 }, "{}", caso());
                let andando: u64 = self
                    .vidas
                    .iter()
                    .map(|vida| vida.1.min(entre.end).saturating_sub(vida.0.max(no[0])))
                    .sum();
                let hora = Duration::from_nanos(andando) * self.modo.acelera();
                if a_mano == 0 {
                    assert!(
                        hora >= Duration::from_hours(1),
                        "pasaron {hora:?}: {}",
                        caso()
                    );
                    self.cuenta.minutos.push(hora.as_secs() / 60);
                }
            }
            match (a_mano, llegadas.len()) {
                (0, 2) => self.cuenta.uno(DOS_VECES),
                (0, _) => {}
                _ => self.cuenta.uno(A_MANO),
            }

            let suyo = va.track_id.map(|numero| {
                let es = |l: &&Llegada| l.track_id == numero;
                llegadas.iter().find(es).map(|l| &*l.veredicto)
            });
            let alguno = |es: &dyn Fn(&Llegada) -> bool| llegadas.iter().any(es);
            let malo = |l: &Llegada| l.veredicto.starts_with("Mal");
            let calza = match estado {
                Estado::Aceptado => suyo == Some(Some("Aceptado")),
                Estado::ConReparos => suyo == Some(Some("ConReparos")),
                Estado::Rechazado => suyo == Some(Some("Rechazado")),
                // Tampoco lo supo quien preguntó un día entero y siempre le contestaron mal.
                Estado::Detenido(Motivo::Demora) => {
                    let pregunta = format!("PreguntarPorEnvio({}): ", va.track_id.unwrap_or(0));
                    let supo = |linea: &str| {
                        let dijo = linea.strip_prefix(&pregunta);
                        dijo.is_some_and(|dijo| {
                            dijo.starts_with("DelEnvio(") && !dijo.contains("SinResultado")
                        })
                    };
                    if suyo != Some(Some("NuncaTermina")) {
                        self.cuenta.uno(SIN_SUERTE);
                    }
                    suyo.is_some() && !salida.lines().any(supo)
                }
                Estado::EnvioRechazado => suyo.is_none() && alguno(&|l| l.status == 0 && malo(l)),
                Estado::RecibidoSinResultado => {
                    suyo.is_none()
                        && alguno(&|l| l.status == 0 && !malo(l))
                        && dijo.iter().any(|(_, codigo)| codigo == "DOK")
                        && !supo_el_numero(&con, &self.documentos[folio as usize - 1])
                }
                Estado::Detenido(Motivo::NoRecibido { status }) => alguno(&|l| l.status == status),
                Estado::Detenido(Motivo::NoLlego) => {
                    let ultima = llegadas.last().map_or(0, |l| l.cuando);
                    let no = |d: &&(u64, String)| d.0 > ultima && d.1 == "FAU";
                    dijo.iter().filter(no).count() >= 3
                }
                _ => false,
            };
            assert!(calza, "no calza: {}", caso());
            *self
                .cuenta
                .estados
                .entry(format!("{estado:?}"))
                .or_default() += 1;
        }
    }
}

/// Si desde la última salida quedó guardado un número de envío. Entonces se pregunta por él y el
/// resultado se sabe, salvo que rechacen el sobre o que esto sea una copia.
fn supo_el_numero(con: &Connection, documento: &str) -> bool {
    let sql =
        "SELECT count(*) FROM envio_historia h WHERE documento_id = ?1 AND hecho = 'respuesta'
             AND dicho LIKE '%STATUS: 0%TRACKID: %'
             AND id > (SELECT max(id) FROM envio_historia
                 WHERE documento_id = ?1 AND hecho = 'sale')
             AND NOT EXISTS (SELECT 1 FROM envio_historia o WHERE o.documento_id = ?1
                 AND (o.hecho = 'copia' OR (o.id > h.id AND o.estado = 'envio_rechazado')))";
    let veces: u32 = con
        .query_row(sql, [documento], |f| f.get(0))
        .expect("historia");
    veces > 0
}

/// Las semillas son de doce cifras; los tokens empiezan todos igual, y la cookie es `TOKEN=`.
fn secreto_en(bytes: &[u8], secretos: &HashSet<String>) -> Option<String> {
    let mut cifras = 0;
    for (i, byte) in bytes.iter().enumerate() {
        cifras = if byte.is_ascii_digit() { cifras + 1 } else { 0 };
        let semilla = (cifras >= 12)
            .then(|| String::from_utf8_lossy(&bytes[i - 11..=i]))
            .filter(|doce| secretos.contains(&**doce));
        if let Some(semilla) = semilla {
            return Some(semilla.into_owned());
        }
        for inicio in ["FaLs0", "TOKEN="] {
            if byte == &inicio.as_bytes()[0] && bytes[i..].starts_with(inicio.as_bytes()) {
                return Some(inicio.into());
            }
        }
    }
    None
}
