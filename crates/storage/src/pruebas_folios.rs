#![allow(clippy::unwrap_used)]

use std::fs;
use std::time::Instant;

use super::*;
use crate::Llavero;
use crate::pruebas_comun::*;

#[test]
fn los_folios_siguen_uno_tras_otro_y_son_de_un_rut() {
    let (_dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", "76123456-0");
    empresa(&almacen, "gemela", "76123456-0");
    empresa(&almacen, "otra", "77654321-7");
    let pedir = |e: &str, tipo, cuantos| {
        let antes = Instant::now();
        let hecho = almacen.pedir_folios(e, tipo, cuantos, AHORA);
        println!("{e} {tipo:?}: {:?}", antes.elapsed());
        hecho
    };
    let rango = |tipo, desde, hasta| Rango {
        tipo,
        desde,
        hasta,
        siguiente: desde,
    };
    use Tipo::{Boleta, Factura};
    assert_eq!(pedir("e", Factura, 1000).unwrap(), rango(Factura, 1, 1000));
    assert_eq!(pedir("e", Factura, 1).unwrap(), rango(Factura, 1001, 1001));
    assert_eq!(pedir("e", Boleta, 5).unwrap(), rango(Boleta, 1, 5));
    assert_eq!(pedir("otra", Factura, 5).unwrap(), rango(Factura, 1, 5));
    for mal in [0, 1001, u32::MAX] {
        no_se_puede(pedir("e", Factura, mal), "de 1 a 1.000");
    }
    assert_eq!(
        pedir("gemela", Boleta, 5),
        Err(ErrorAlmacen::FoliosDeOtraEmpresa)
    );
    assert_eq!(pedir("nadie", Boleta, 5), Err(ErrorAlmacen::NoEncontrado));
    assert_eq!(almacen.folios("gemela").unwrap(), []);
    let suyos = [
        rango(Factura, 1, 1000),
        rango(Factura, 1001, 1001),
        rango(Boleta, 1, 5),
    ];
    assert_eq!(almacen.folios("e").unwrap(), suyos);
    // Un rango nuevo parte después de lo que se saltó.
    almacen
        .con()
        .execute(
            "INSERT INTO folios_perdidos VALUES ('76123456-0', 39, 6, 80, 'respaldo', 0)",
            [],
        )
        .unwrap();
    assert_eq!(pedir("e", Boleta, 5).unwrap(), rango(Boleta, 81, 85));

    let mut ficha = almacen.empresa("e").unwrap().ficha;
    ficha.nombre = "Otro nombre".into();
    almacen.editar_empresa("e", &ficha, 1, 0).unwrap();
    ficha.identificador = "77654321-7".into();
    let fijo = almacen.editar_empresa("e", &ficha, 2, 0).unwrap_err();
    assert_eq!(fijo, ErrorAlmacen::IdentificadorConFolios);
    ficha.identificador = "78000000-1".into();
    almacen.editar_empresa("gemela", &ficha, 1, 0).unwrap();
}

#[test]
fn una_normal_no_pide_folios_ni_crea_llave() {
    let (dir, ruta) = carpeta();
    let almacen = Almacen::abrir(&ruta).unwrap();
    empresa(&almacen, "e", "76123456-0");
    let normal = Err(ErrorAlmacen::BaseNormal);
    assert_eq!(almacen.pedir_folios("e", Tipo::Boleta, 5, AHORA), normal);
    let emitido = almacen.emitir("e", &emision("a", Tipo::Boleta), AHORA);
    assert_eq!(emitido.unwrap_err(), ErrorAlmacen::BaseNormal);
    let reanudado = almacen.reanudar(&[], AHORA);
    assert_eq!(reanudado.unwrap_err(), ErrorAlmacen::BaseNormal);
    assert!(!dir.path().join("datos").join("g.db.llave").exists());
}

/// Ni en la base, ni en su -wal, ni en un respaldo, ni en lo que se imprime.
#[test]
fn ninguna_llave_privada_queda_en_claro() {
    let (dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", "76123456-0");
    almacen.pedir_folios("e", Tipo::Factura, 10, AHORA).unwrap();
    let archivo = crate::ArchivoDeLlave::junto_a(&ruta).unwrap();
    let llave = archivo.leer().unwrap().unwrap();
    let mut secretos = vec![llave.secreto().to_vec()];
    {
        let con = almacen.con();
        let (id, _, cifrada) = buscar_autoridad(&con).unwrap().unwrap();
        let autoridad = descifrar(&llave, Lugar::Autoridad { id: &id }, &cifrada).unwrap();
        secretos.push(autoridad.to_vec());
        for (tabla, folios) in [("cafs", true), ("certificados", false)] {
            let sql = format!("SELECT id, llave_cifrada FROM {tabla}");
            let (id, cifrada): (String, Vec<u8>) = con
                .query_row(&sql, [], |f| Ok((f.get(0)?, f.get(1)?)))
                .unwrap();
            let (empresa, id) = ("e", &*id);
            let lugar = if folios {
                Lugar::Folios { empresa, id }
            } else {
                Lugar::Certificado { empresa, id }
            };
            secretos.push(descifrar(&llave, lugar, &cifrada).unwrap().to_vec());
        }
    }
    // Del CAF, solo su llave: el resto es público.
    let caf = String::from_utf8_lossy(&secretos[2]).into_owned();
    let pem = caf.split_once("<RSASK>").unwrap().1;
    secretos[2] = pem.lines().nth(2).unwrap().into();

    almacen.respaldar(&dir.path().join("r.respaldo")).unwrap();
    let mut archivos = vec![dir.path().join("r.respaldo")];
    archivos.extend(
        fs::read_dir(ruta.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|r| r.is_file() && r.extension().unwrap() != "llave"),
    );
    assert!(archivos.len() >= 3);
    let mirar = |donde: &str, bytes: &[u8]| {
        for (i, secreto) in secretos.iter().enumerate() {
            // Del centro: el comienzo de un DER es igual en todos.
            let medio = secreto.len() / 2;
            let trozo = &secreto[medio - 8..medio + 8];
            assert!(!bytes.windows(16).any(|v| v == trozo), "{donde}, {i}");
        }
        assert!(!bytes.windows(7).any(|v| v == b"PRIVATE"), "{donde}");
    };
    for archivo in archivos {
        mirar(&archivo.display().to_string(), &fs::read(&archivo).unwrap());
    }
    mirar("Debug", format!("{almacen:?} {llave:?}").as_bytes());
}

#[test]
fn una_llave_ajena_no_abre_y_no_se_pisa() {
    let (_dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", "76123456-0");
    almacen.pedir_folios("e", Tipo::Boleta, 5, AHORA).unwrap();
    let archivo = ruta.with_file_name("g.db.llave");
    fs::write(&archivo, [7; 32]).unwrap();
    let pedir = || almacen.pedir_folios("e", Tipo::Boleta, 5, AHORA);
    let no_sirve = |error: ErrorAlmacen| {
        assert!(matches!(error, ErrorAlmacen::LlaveNoSirve(_)), "{error:?}");
        let texto = error.to_string();
        assert!(!texto.contains('/') && !texto.contains("g.db"), "{texto}");
    };
    no_sirve(pedir().unwrap_err());
    // Dañada, y sin ella.
    fs::write(&archivo, [7; 5]).unwrap();
    no_sirve(pedir().unwrap_err());
    let emitir = || almacen.emitir("e", &emision("a", Tipo::Boleta), AHORA);
    no_sirve(emitir().unwrap_err());
    fs::remove_file(&archivo).unwrap();
    no_sirve(emitir().unwrap_err());
    no_sirve(pedir().unwrap_err());
    assert!(!archivo.exists(), "creó otra llave encima de lo cifrado");
    fs::write(&archivo, [7; 32]).unwrap();
    assert_eq!(fs::read(&archivo).unwrap(), [7; 32]);
    assert_eq!(almacen.folios("e").unwrap().len(), 1);
}

/// Empresa, si está vigente y si tiene llave.
fn certificados(almacen: &Almacen) -> Vec<(String, bool, bool)> {
    let con = almacen.con();
    let sql = "SELECT empresa_id, vigente, llave_cifrada IS NOT NULL FROM certificados
         ORDER BY rowid";
    let mut consulta = con.prepare(sql).unwrap();
    let filas = consulta.query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)));
    filas.unwrap().map(Result::unwrap).collect()
}

#[test]
fn el_certificado_se_crea_solo_y_una_vez() {
    let (_dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", "76123456-0");
    let vigente = ("e".to_string(), true, true);
    for _ in 0..2 {
        almacen.crear_certificado("e", AHORA).unwrap();
        assert_eq!(certificados(&almacen), std::slice::from_ref(&vigente));
    }
    assert_eq!(almacen.folios("e").unwrap(), []);
    let nadie = almacen.crear_certificado("nadie", AHORA);
    assert_eq!(nadie, Err(ErrorAlmacen::NoEncontrado));
    // Se usa ese mismo, y la llave ya cuenta como puesta: sin ella, se pausa.
    almacen.pedir_folios("e", Tipo::Boleta, 5, AHORA).unwrap();
    almacen.crear_certificado("e", AHORA).unwrap();
    assert_eq!(certificados(&almacen), [vigente]);
    let emitido = almacen.emitir("e", &emision("a", Tipo::Boleta), AHORA);
    assert_eq!(emitido.unwrap().valor.folio, 1);

    drop(almacen);
    fs::remove_file(ruta.with_file_name("g.db.llave")).unwrap();
    let pausada = abrir(&ruta).crear_certificado("e", AHORA);
    assert_eq!(pausada, Err(ErrorAlmacen::EnPausa));
    assert!(!ruta.with_file_name("g.db.llave").exists());
}

#[test]
fn una_normal_no_crea_certificado() {
    let (_dir, ruta) = carpeta();
    let almacen = Almacen::abrir(&ruta).unwrap();
    empresa(&almacen, "e", "76123456-0");
    let hecho = almacen.crear_certificado("e", AHORA);
    assert_eq!(hecho, Err(ErrorAlmacen::BaseNormal));
}

/// Antes del primer CAF el RUT puede cambiar, y el certificado lleva el de antes.
#[test]
fn al_cambiar_el_rut_se_hace_otro_certificado() {
    let (_dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", "76123456-0");
    almacen.crear_certificado("e", AHORA).unwrap();
    let mut ficha = almacen.empresa("e").unwrap().ficha;
    ficha.nombre = "Otro nombre".into();
    almacen.editar_empresa("e", &ficha, 1, 0).unwrap();
    assert_eq!(certificados(&almacen).len(), 1);
    ficha.identificador = "77654321-7".into();
    almacen.editar_empresa("e", &ficha, 2, 0).unwrap();
    almacen.pedir_folios("e", Tipo::Boleta, 5, AHORA).unwrap();
    let todos = certificados(&almacen);
    let e = || "e".to_string();
    assert_eq!(todos, [(e(), false, false), (e(), true, true)]);
    let emitido = almacen.emitir("e", &emision("a", Tipo::Boleta), AHORA);
    assert_eq!(emitido.unwrap().valor.folio, 1);
}
