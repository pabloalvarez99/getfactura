//! Lo que usan las pruebas de folios y documentos.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use getfactura_domain::{Ficha, Item};
use getfactura_fiscal::{FormaDePago, Tipo};
use rusqlite::params;
use rust_decimal::Decimal;
use tempfile::TempDir;
use time::OffsetDateTime;
use time::macros::datetime;

use crate::{Almacen, ArchivoDeLlave, Emision, ErrorAlmacen, testigo};

pub(crate) const AHORA: OffsetDateTime = datetime!(2026-12-24 15:00 -3);

pub(crate) fn abrir(ruta: &Path) -> Almacen {
    let llavero = ArchivoDeLlave::junto_a(ruta).unwrap();
    Almacen::abrir_prueba(ruta, Box::new(llavero)).unwrap()
}

pub(crate) fn carpeta() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().join("datos").join("g.db");
    (dir, ruta)
}

pub(crate) fn empresa(almacen: &Almacen, id: &str, rut: &str) {
    almacen
        .con()
        .execute(
            "INSERT INTO empresas VALUES (?1, 'CL', ?2, 'Panadería Inventada', 'Panadería',
                 'Calle 1', 'Ñuñoa', '', '', 1, 0, 0)",
            [id, rut],
        )
        .unwrap();
    almacen.guardar_actividades(id, &[475_201]).unwrap();
}

pub(crate) fn no_se_puede<T: std::fmt::Debug>(hecho: Result<T, ErrorAlmacen>, pista: &str) {
    let Err(ErrorAlmacen::NoSePuede(texto)) = &hecho else {
        panic!("{hecho:?}");
    };
    assert!(texto.contains(pista), "{texto}");
}

/// Un pedido bueno. Todo sale de la clave.
pub(crate) fn emision(clave: &str, tipo: Tipo) -> Emision {
    let factura = matches!(tipo, Tipo::Factura | Tipo::FacturaExenta);
    Emision {
        clave: clave.into(),
        pedido_hash: [7; 32],
        borrador_id: None,
        tipo,
        fecha: AHORA.date(),
        receptor: (!tipo.es_boleta()).then(|| Ficha {
            identificador: "77654321-7".into(),
            nombre: "Señales Inventadas".into(),
            actividad: "Diseño".into(),
            direccion: "Calle 2".into(),
            localidad: "Curicó".into(),
            correo: String::new(),
            telefono: String::new(),
        }),
        forma_de_pago: factura.then_some(FormaDePago::Contado),
        items: vec![item(&format!("Pan de {clave}"), 1000)],
        descuento_global: None,
        corrige: None,
    }
}

pub(crate) fn item(descripcion: &str, precio: i64) -> Item {
    Item {
        descripcion: descripcion.into(),
        cantidad: Decimal::ONE,
        precio_unitario: precio.into(),
        descuento: None,
        impuesto: "iva".into(),
    }
}

/// Una empresa `e` con folios de factura y de boleta, y muchos documentos sin firmar: solo importa
/// que ocupen varias páginas.
pub(crate) fn llenar(ruta: &Path, folios: u32, documentos: u32, bytes: u32) {
    let almacen = abrir(ruta);
    empresa(&almacen, "e", "76123456-0");
    for tipo in [Tipo::Factura, Tipo::Boleta] {
        almacen.pedir_folios("e", tipo, folios, AHORA).unwrap();
        let con = almacen.con();
        con.execute_batch("BEGIN").unwrap();
        for folio in 1..=documentos {
            con.execute(
                "UPDATE cafs SET siguiente = ?1 WHERE tipo = ?2",
                params![folio + 1, tipo.codigo()],
            )
            .unwrap();
            con.execute(
                "INSERT INTO documentos (id, empresa_id, rut_emisor, tipo, folio, caf_id, fecha,
                     estado, receptor_busqueda, neto, exento, iva, total, clave, pedido_hash, xml,
                     creado_en)
                 SELECT lower(hex(randomblob(16))), 'e', rut, tipo, ?1, id, '2026-12-24',
                     'firmado', '', 1, 0, 0, 1, lower(hex(randomblob(16))), zeroblob(32),
                     randomblob(?3), 0
                 FROM cafs WHERE tipo = ?2",
                params![folio, tipo.codigo(), bytes],
            )
            .unwrap();
        }
        con.execute_batch("COMMIT").unwrap();
        testigo::terminar(&con, ruta).unwrap();
    }
}
