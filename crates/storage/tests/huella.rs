//! La huella al final de un respaldo: cualquier daño se nota. Sección 10 del contrato.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use getfactura_domain::{Contenido, Ficha};
use getfactura_storage::{Almacen, ErrorAlmacen, Repeticion, Restaurado};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const AHORA: i64 = 1_798_038_000;
const COLA: usize = 48;

/// Un respaldo con textos largos, donde falta un pedazo sin que SQLite lo note, y una base
/// distinta que no puede cambiar.
struct Escena {
    dir: TempDir,
    respaldo: PathBuf,
    bytes: Vec<u8>,
    base: PathBuf,
}

fn escena() -> Escena {
    let dir = tempfile::tempdir().unwrap();
    let origen = dir.path().join("origen").join("getfactura.db");
    let almacen = Almacen::abrir(&origen).unwrap();
    let ana = almacen.crear_primer_usuario("ana", "hash", AHORA).unwrap();
    let repeticion = |clave: String| Repeticion {
        usuario_id: ana.id.clone(),
        ruta: "/".into(),
        clave,
        cuerpo_hash: [0; 32],
    };
    let ficha = Ficha {
        identificador: "11111111-1".into(),
        nombre: "Inventada".into(),
        actividad: String::new(),
        direccion: String::new(),
        localidad: String::new(),
        correo: String::new(),
        telefono: String::new(),
    };
    let empresa = almacen
        .crear_empresa("CL", &ficha, &repeticion("e".into()), AHORA)
        .unwrap();
    for n in 0..30 {
        let contenido = Contenido {
            cliente_id: None,
            fecha: None,
            notas: format!("{n} {}", "ñandú ".repeat(150)),
            descuento_global: None,
            items: vec![],
        };
        almacen
            .crear_borrador(
                &empresa.valor.id,
                &contenido,
                &repeticion(format!("b{n}")),
                AHORA,
            )
            .unwrap();
    }
    let respaldo = dir.path().join("respaldo.db");
    almacen.respaldar(&respaldo).unwrap();
    let bytes = fs::read(&respaldo).unwrap();

    let base = dir.path().join("datos").join("getfactura.db");
    let almacen = Almacen::abrir(&base).unwrap();
    almacen.crear_primer_usuario("beto", "hash", AHORA).unwrap();
    Escena {
        dir,
        respaldo,
        bytes,
        base,
    }
}

fn foto(carpeta: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(carpeta)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|r| (r.clone(), fs::read(&r).unwrap()))
        .collect()
}

impl Escena {
    fn archivo(&self, nombre: &str, bytes: &[u8]) -> PathBuf {
        let ruta = self.dir.path().join(nombre);
        fs::write(&ruta, bytes).unwrap();
        ruta
    }

    /// Restaura esos bytes sobre la base. El archivo que se da nunca cambia.
    fn restaurar(&self, bytes: &[u8]) -> Result<Restaurado, ErrorAlmacen> {
        let archivo = self.archivo("dado.db", bytes);
        let resultado = Almacen::restaurar(&archivo, &self.base, AHORA);
        assert!(fs::read(&archivo).unwrap() == bytes, "cambió el respaldo");
        resultado
    }

    /// Todos dan ese error, y la base no cambia ni quedan restos.
    fn se_rechazan(&self, casos: impl IntoIterator<Item = (String, Vec<u8>)>) -> usize {
        // El candado se crea al primer intento y queda.
        assert!(self.restaurar(b"nada").is_err());
        let antes = foto(self.base.parent().unwrap());
        let mut cuantos = 0;
        for (nombre, bytes) in casos {
            assert_ne!(bytes, self.bytes, "{nombre} no cambia nada");
            let error = self.restaurar(&bytes);
            assert_eq!(error, Err(ErrorAlmacen::RespaldoDanado), "{nombre}");
            assert!(foto(self.base.parent().unwrap()) == antes, "{nombre}");
            cuantos += 1;
        }
        cuantos
    }

    fn con(&self, cambio: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut bytes = self.bytes.clone();
        cambio(&mut bytes);
        bytes
    }
}

#[test]
fn la_cola_es_la_del_contrato_y_sqlite_comun_lo_abre() {
    let e = escena();
    let (base, cola) = e.bytes.split_at(e.bytes.len() - COLA);
    assert_eq!(&cola[..16], b"GETFACTURAHUELLA");
    assert_eq!(&cola[16..], &Sha256::digest(base)[..]);
    assert_eq!(base.len() % 4096, 0);

    for modo in [
        OpenFlags::SQLITE_OPEN_READ_ONLY,
        OpenFlags::SQLITE_OPEN_READ_WRITE,
    ] {
        let con = Connection::open_with_flags(&e.respaldo, modo).unwrap();
        let sana: String = con
            .query_row("PRAGMA integrity_check", [], |f| f.get(0))
            .unwrap();
        let borradores: i64 = con
            .query_row("SELECT count(*) FROM borradores", [], |f| f.get(0))
            .unwrap();
        assert_eq!((&*sana, borradores), ("ok", 30));
    }
    // Mirarlo no lo cambia.
    assert!(fs::read(&e.respaldo).unwrap() == e.bytes);

    let hecho = e.restaurar(&e.bytes).unwrap();
    assert!(hecho.con_huella && hecho.anterior.is_some());
    let almacen = Almacen::abrir(&e.base).unwrap();
    assert!(almacen.usuario_y_clave("ana").unwrap().is_some());
    drop(almacen);
    // La cola no queda en la base.
    let largo = fs::metadata(&e.base).unwrap().len();
    assert_eq!(largo % 4096, 0);
}

#[test]
fn un_sector_en_cero_se_nota_sea_cual_sea() {
    let e = escena();
    let sectores = e.bytes.len().div_ceil(512);
    let mut ya_en_cero = 0;
    let danados = (0..sectores).map(|i| {
        let mut bytes = e.bytes.clone();
        let fin = bytes.len().min((i + 1) * 512);
        bytes[i * 512..fin].fill(0);
        if bytes == e.bytes {
            // Ya era cero: ese se daña al revés.
            bytes[i * 512..fin].fill(0xFF);
            ya_en_cero += 1;
        }
        (format!("sector {i}"), bytes)
    });
    let cuantos = e.se_rechazan(danados);
    assert_eq!(cuantos, sectores);
    println!("{cuantos} sectores dañados, uno por uno, y rechazados; {ya_en_cero} ya eran cero");
}

#[test]
fn un_bit_cambiado_se_nota() {
    let e = escena();
    let mut azar = 0x9E37_79B9_7F4A_7C15_u64;
    let danados = (0..1000).map(|_| {
        azar ^= azar << 13;
        azar ^= azar >> 7;
        azar ^= azar << 17;
        let bit = (azar >> 8) as usize % (e.bytes.len() * 8);
        let cambio = |b: &mut Vec<u8>| b[bit / 8] ^= 1 << (bit % 8);
        (format!("bit {bit}"), e.con(cambio))
    });
    e.se_rechazan(danados);
    // Y toda la cola, bit por bit.
    let largo = e.bytes.len();
    let cola = (0..COLA * 8).map(|bit| {
        let cambio = |b: &mut Vec<u8>| b[largo - COLA + bit / 8] ^= 1 << (bit % 8);
        (format!("bit {bit} de la cola"), e.con(cambio))
    });
    e.se_rechazan(cola);
}

#[test]
fn cortado_o_con_algo_de_mas_se_nota() {
    let e = escena();
    let largo = e.bytes.len();
    // Cerca de cada sector, y toda la última página con la cola, de a un byte. Bajo cien bytes
    // no hay ni encabezado: se dice que no es de getfactura.
    let cortes = (1..=largo / 512).flat_map(|s| [s * 512 - 1, s * 512, s * 512 + 1]);
    let mut cortes: Vec<_> = cortes.chain(largo - COLA - 4096..largo).collect();
    // Justo sin la cola es un respaldo de antes de la huella.
    cortes.retain(|c| *c < largo && *c != largo - COLA);
    cortes.sort();
    cortes.dedup();
    let cortados = cortes
        .iter()
        .map(|c| (format!("cortado en {c}"), e.bytes[..*c].to_vec()));
    assert!(e.se_rechazan(cortados) > 4500);
    for corte in [0, 1, 99] {
        let error = e.restaurar(&e.bytes[..corte]);
        assert_eq!(error, Err(ErrorAlmacen::NoEsGetfactura));
    }

    let sin_cola = e.bytes[..largo - COLA].to_vec();
    let con_otra = |base: &[u8]| {
        let huella = Sha256::digest(base);
        [base, b"GETFACTURAHUELLA", &huella[..]].concat()
    };
    e.se_rechazan([
        ("un byte de más".into(), [&e.bytes[..], &[0]].concat()),
        ("la cola dos veces".into(), con_otra(&e.bytes)),
        (
            "una página de más, sin cola".into(),
            [&sin_cola[..], &[0; 4096]].concat(),
        ),
        // La huella calza, pero el largo no es el de la base.
        (
            "una página de menos, con su huella".into(),
            con_otra(&sin_cola[..largo - COLA - 4096]),
        ),
        ("con un pedazo".into(), con_otra(&sin_cola[..largo - 1000])),
    ]);
}

#[test]
fn sin_huella_se_restaura_y_se_sabe() {
    let e = escena();
    let hecho = e.restaurar(&e.bytes[..e.bytes.len() - COLA]).unwrap();
    assert!(!hecho.con_huella);
    let almacen = Almacen::abrir(&e.base).unwrap();
    assert!(almacen.usuario_y_clave("ana").unwrap().is_some());
}

#[test]
fn lo_que_quedo_a_medias_se_niega() {
    let e = escena();
    // Entero y con su huella: lo que manda es el nombre.
    let a_medias = e.archivo("copia.db.a-medias", &e.bytes);
    let mut casos = vec![a_medias.clone()];
    #[cfg(unix)]
    {
        let enlace = e.dir.path().join("enlace.db");
        std::os::unix::fs::symlink(&a_medias, &enlace).unwrap();
        casos.push(enlace);
    }
    let antes = foto(e.base.parent().unwrap());
    for caso in casos {
        let error = Almacen::restaurar(&caso, &e.base, AHORA).unwrap_err();
        let ErrorAlmacen::NoSePuede(texto) = error else {
            panic!("{error:?}");
        };
        assert!(texto.contains("quedó a medias"), "{texto}");
        assert!(texto.contains(&*caso.to_string_lossy()), "{texto}");
    }
    assert!(foto(e.base.parent().unwrap()) == antes);
    assert!(fs::read(&a_medias).unwrap() == e.bytes);

    // Un resto no estorba ni se borra, y el que venga después también se reconoce.
    let destino = e.dir.path().join("copia.db");
    Almacen::respaldar_archivo(&e.base, &destino).unwrap();
    assert!(fs::read(&a_medias).unwrap() == e.bytes);
    assert!(
        Almacen::restaurar(&destino, &e.base, AHORA)
            .unwrap()
            .con_huella
    );
}

/// Un respaldo con huella está entero: el `-wal` que haya a su lado no es suyo y ni se mira.
#[cfg(unix)]
#[test]
fn un_wal_al_lado_no_estorba_a_un_respaldo_con_huella() {
    use std::os::unix::fs::PermissionsExt;
    let e = escena();
    let sin_cola = &e.bytes[..e.bytes.len() - COLA];
    // El -wal que deja ese cambio, sin pasar a su base.
    let wal_de = |base: &[u8], sql: &str| {
        let otra = tempfile::tempdir().unwrap();
        let ruta = otra.path().join("otra.db");
        fs::write(&ruta, base).unwrap();
        let con = Connection::open(&ruta).unwrap();
        con.execute_batch(&format!("PRAGMA journal_mode = wal; {sql}"))
            .unwrap();
        fs::read(otra.path().join("otra.db-wal")).unwrap()
    };
    let suyo = wal_de(sin_cola, "UPDATE usuarios SET nombre = 'eva';");
    let ajeno = wal_de(b"", "CREATE TABLE ajena (x);");
    let mas_nuevo = wal_de(sin_cola, "PRAGMA user_version = 99;");
    let nueva = ErrorAlmacen::BaseMasNueva {
        base: 99,
        programa: 5,
    };
    // Sin huella el -wal sí cuenta, y ahí tiene que ser suyo.
    let casos = [
        ("suyo", Some(&suyo), 0o600, None),
        (
            "ajeno",
            Some(&ajeno),
            0o600,
            Some(ErrorAlmacen::NoEsGetfactura),
        ),
        ("más nuevo", Some(&mas_nuevo), 0o600, Some(nueva)),
        ("carpeta", None, 0o700, None),
        ("sin permiso", Some(&suyo), 0o000, None),
    ];
    for (nombre, wal, permisos, sin_huella) in casos {
        let lado = tempfile::tempdir().unwrap();
        let respaldo = lado.path().join("respaldo.db");
        let ruta_wal = lado.path().join("respaldo.db-wal");
        fs::write(&respaldo, &e.bytes).unwrap();
        match wal {
            Some(bytes) => fs::write(&ruta_wal, bytes).unwrap(),
            None => fs::create_dir(&ruta_wal).unwrap(),
        }
        fs::set_permissions(&ruta_wal, fs::Permissions::from_mode(permisos)).unwrap();

        let hecho = Almacen::restaurar(&respaldo, &e.base, AHORA);
        assert!(
            hecho.as_ref().is_ok_and(|h| h.con_huella),
            "{nombre}: {hecho:?}"
        );
        let almacen = Almacen::abrir(&e.base).unwrap();
        assert!(
            almacen.usuario_y_clave("ana").unwrap().is_some(),
            "{nombre}"
        );
        assert!(
            almacen.usuario_y_clave("eva").unwrap().is_none(),
            "{nombre}"
        );
        drop(almacen);
        assert!(fs::symlink_metadata(&ruta_wal).is_ok(), "{nombre}");

        if let Some(esperado) = sin_huella {
            fs::write(&respaldo, sin_cola).unwrap();
            let antes = foto(e.base.parent().unwrap());
            let error = Almacen::restaurar(&respaldo, &e.base, AHORA);
            assert_eq!(error, Err(esperado), "{nombre}");
            assert!(foto(e.base.parent().unwrap()) == antes, "{nombre}");
        }
    }
}

#[test]
fn respaldar_no_acepta_un_nombre_a_medias() {
    let e = escena();
    let destino = e.dir.path().join("copia.a-medias");
    let abierto = Almacen::abrir(&e.base).unwrap();
    for error in [
        abierto.respaldar(&destino),
        Almacen::respaldar_archivo(&e.base, &destino),
    ] {
        let Err(ErrorAlmacen::NoSePuede(texto)) = error else {
            panic!("{error:?}");
        };
        assert!(
            texto.contains("Elige otro nombre, sin ese final"),
            "{texto}"
        );
    }
    assert!(!destino.exists());
}

/// Son los que getfactura borra o pisa junto a su base: ahí el respaldo se perdería solo.
#[test]
fn respaldar_no_acepta_los_nombres_que_usa_la_base() {
    let e = escena();
    let abierto = Almacen::abrir(&e.base).unwrap();
    let carpeta = e.base.parent().unwrap();
    let nombre = e.base.file_name().unwrap().to_str().unwrap();
    let reservado = |destino: &Path| {
        for error in [
            abierto.respaldar(destino),
            Almacen::respaldar_archivo(&e.base, destino),
        ] {
            let Err(ErrorAlmacen::NoSePuede(texto)) = error else {
                panic!("{}: {error:?}", destino.display());
            };
            assert!(texto.contains("Elige otro nombre."), "{texto}");
        }
    };
    let otra = tempfile::tempdir().unwrap();
    for final_ in [
        "-journal", "-wal", "-shm", ".nueva", ".nueva-2", ".llave", ".testigo", ".puerto",
    ] {
        let destino = carpeta.join(format!("{nombre}{final_}"));
        let estaba = destino.exists();
        reservado(&destino);
        // En un Mac es el mismo archivo.
        reservado(&carpeta.join(format!("{}{final_}", nombre.to_uppercase())));
        #[cfg(unix)]
        {
            let enlace = otra.path().join(format!("enlace{final_}"));
            std::os::unix::fs::symlink(carpeta, &enlace).unwrap();
            reservado(&enlace.join(format!("{nombre}{final_}")));
        }
        assert_eq!(destino.exists(), estaba);
        // En otra carpeta no estorban.
        let lejos = otra.path().join(format!("{nombre}{final_}"));
        abierto.respaldar(&lejos).unwrap();
        assert!(lejos.exists());
    }
    // Y al lado de la base, cualquier otro nombre sirve.
    abierto
        .respaldar(&carpeta.join(format!("{nombre}.respaldo")))
        .unwrap();
}

/// La copia previa a cambiar de versión también la lleva.
#[test]
fn la_copia_antes_de_cambiar_de_version_trae_huella() {
    let v1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/respaldos/v1.respaldo");
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("getfactura.db");
    fs::copy(v1, &base).unwrap();
    drop(Almacen::abrir(&base).unwrap());
    let copia = dir.path().join("getfactura.db.antes-de-v5");
    let limpia = dir.path().join("limpia").join("getfactura.db");
    let hecho = Almacen::restaurar(&copia, &limpia, AHORA).unwrap();
    assert!(hecho.con_huella);
}
