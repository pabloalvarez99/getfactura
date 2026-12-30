#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::time::Instant;

use getfactura_fiscal::Tipo::{Boleta, Factura, NotaCredito, NotaDebito};

use super::*;
use crate::pruebas_comun::*;

fn lista(tipos: &[Tipo]) -> (tempfile::TempDir, Almacen) {
    let (dir, ruta) = carpeta();
    let almacen = abrir(&ruta);
    empresa(&almacen, "e", "76123456-0");
    empresa(&almacen, "otra", "77654321-7");
    for tipo in tipos {
        almacen.pedir_folios("e", *tipo, 50, AHORA).unwrap();
    }
    (dir, almacen)
}

/// El campo del error y su texto.
fn invalido<T: std::fmt::Debug>(hecho: Result<T, ErrorAlmacen>, campo: &str, pista: &str) {
    let Err(ErrorAlmacen::Invalido(error)) = &hecho else {
        panic!("{hecho:?}");
    };
    assert_eq!(error.codigo, campo, "{error}");
    assert!(error.mensaje.contains(pista), "{error}");
}

fn siguiente(almacen: &Almacen, tipo: Tipo) -> u32 {
    let folios = almacen.folios("e").unwrap();
    folios.iter().find(|r| r.tipo == tipo).unwrap().siguiente
}

fn marca(almacen: &Almacen) -> [u8; 16] {
    almacen
        .con()
        .query_row("SELECT marca FROM base", [], |f| f.get(0))
        .unwrap()
}

#[test]
fn se_guarda_entero_y_la_clave_vale_para_siempre() {
    let (_dir, almacen) = lista(&[Factura, Boleta]);
    let antes = Instant::now();
    let mut pedido = emision("a", Factura);
    let hecho = almacen.emitir("e", &pedido, AHORA).unwrap();
    println!("emitir: {:?}", antes.elapsed());
    let uno = hecho.valor;
    assert!(!hecho.repetido);
    assert_eq!((uno.tipo, uno.folio, uno.fecha), (Factura, 1, AHORA.date()));
    let montos = (uno.neto, uno.exento, uno.iva, uno.total);
    assert_eq!(montos, (1000, 0, 190, 1190));
    let xml = almacen.documento_xml("e", &uno.id).unwrap();
    let texto = String::from_utf8_lossy(&xml);
    for pista in ["<Folio>1</Folio>", "<MntTotal>1190</MntTotal>", "</DTE>"] {
        assert!(texto.contains(pista), "{pista}");
    }
    let marca_uno = marca(&almacen);

    // Años después, y aunque la limpieza borre las repeticiones de lo demás.
    let despues = AHORA + time::Duration::days(3000);
    almacen.limpiar(despues.unix_timestamp()).unwrap();
    let repetido = almacen.emitir("e", &pedido, despues).unwrap();
    assert!(repetido.repetido);
    assert_eq!(repetido.valor, uno);
    assert_eq!(marca(&almacen), marca_uno);
    pedido.pedido_hash = [8; 32];
    assert_eq!(
        almacen.emitir("e", &pedido, AHORA),
        Err(ErrorAlmacen::ClaveConOtroCuerpo)
    );
    assert_eq!(siguiente(&almacen, Factura), 2);

    // Cada tipo lleva su cuenta, y cada emisión cambia la marca.
    let boleta = almacen.emitir("e", &emision("b", Boleta), AHORA).unwrap();
    assert_eq!((boleta.valor.folio, boleta.valor.total), (1, 1000));
    assert_eq!(boleta.valor.receptor, None);
    assert_ne!(marca(&almacen), marca_uno);
    // Es de su empresa y de ninguna otra.
    let ajeno = Err(ErrorAlmacen::NoEncontrado);
    assert_eq!(almacen.documento("otra", &uno.id), ajeno);
    assert!(almacen.documento_xml("otra", &uno.id).is_err());
    assert_eq!(almacen.documentos("otra", None, "", 1).unwrap().datos, []);
}

#[test]
fn lo_que_se_rechaza_no_gasta_folio_ni_clave() {
    let (_dir, almacen) = lista(&[Factura]);
    let bueno = emision("a", Factura);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA);
    let con = |cambiar: &dyn Fn(&mut Emision)| {
        let mut pedido = bueno.clone();
        cambiar(&mut pedido);
        emitir(&pedido)
    };
    let marca_antes = marca(&almacen);
    invalido(con(&|p| p.items.clear()), "items", "Falta");
    invalido(con(&|p| p.receptor = None), "cliente", "Falta");
    invalido(con(&|p| p.forma_de_pago = None), "forma_de_pago", "Falta");
    invalido(
        con(&|p| p.items[0].descripcion = "日本".into()),
        "items",
        "",
    );
    // Estas fallan al firmar, con el folio ya tomado.
    let ayer = AHORA.date().previous_day().unwrap();
    let manana = AHORA.date().next_day().unwrap();
    invalido(con(&|p| p.fecha = ayer), "fecha", "anterior");
    invalido(con(&|p| p.fecha = manana), "fecha", "posterior");
    // El borrador no es de esta empresa.
    assert!(con(&|p| p.borrador_id = Some("no-esta".into())).is_err());
    let sin_folios = emitir(&emision("b", Boleta)).unwrap_err();
    assert_eq!(sin_folios, ErrorAlmacen::SinFolios(Boleta));
    let dicho = "No quedan folios de boleta. Pide más.";
    assert_eq!(sin_folios.to_string(), dicho);
    almacen
        .con()
        .execute("DELETE FROM empresa_actividades", [])
        .unwrap();
    assert!(matches!(emitir(&bueno), Err(ErrorAlmacen::Invalido(_))));
    almacen.guardar_actividades("e", &[475_201]).unwrap();
    assert_eq!(
        almacen.emitir("no-esta", &bueno, AHORA),
        Err(ErrorAlmacen::NoEncontrado)
    );

    assert_eq!(siguiente(&almacen, Factura), 1);
    assert_eq!(marca(&almacen), marca_antes);
    assert_eq!(emitir(&bueno).unwrap().valor.folio, 1);
}

#[test]
fn al_acabarse_un_rango_sigue_el_otro() {
    let (_dir, almacen) = lista(&[]);
    for _ in 0..2 {
        almacen.pedir_folios("e", Boleta, 2, AHORA).unwrap();
    }
    for n in 1..=4 {
        let hecho = almacen.emitir("e", &emision(&format!("{n}"), Boleta), AHORA);
        assert_eq!(hecho.unwrap().valor.folio, n);
    }
    let error = almacen.emitir("e", &emision("5", Boleta), AHORA);
    assert_eq!(error.unwrap_err(), ErrorAlmacen::SinFolios(Boleta));
}

#[test]
fn las_notas_corrigen_solo_lo_que_hay() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    let nota = |clave: &str, tipo, id: &str, correccion, precio| {
        let mut nota = emision(clave, tipo);
        nota.items = vec![item("Corrección", precio)];
        nota.corrige = Some(Corrige {
            documento_id: id.into(),
            correccion,
            razon: "Prueba".into(),
        });
        nota
    };
    let no_calza = |hecho: Result<Documento, ErrorAlmacen>, pista: &str| {
        let Err(ErrorAlmacen::MontoNoCalza(texto)) = &hecho else {
            panic!("{hecho:?}");
        };
        assert!(texto.contains(pista), "{texto}");
    };
    use Correccion::{Anula, Montos, Texto};
    let factura = emitir(&emision("f", Factura)).unwrap();
    let id = &factura.id;

    invalido(
        emitir(&nota("x", NotaCredito, "no-esta", Montos, 1)),
        "referencia",
        "no está en esta empresa",
    );
    let mut otro_cliente = nota("x", NotaCredito, id, Montos, 1);
    otro_cliente.receptor.as_mut().unwrap().identificador = "76123456-0".into();
    invalido(emitir(&otro_cliente), "cliente", "mismo cliente");
    no_calza(
        emitir(&nota("x", NotaCredito, id, Anula, 999)),
        "mismos montos",
    );
    no_calza(emitir(&nota("x", NotaCredito, id, Montos, 1001)), "$ 1.190");
    emitir(&nota("t", NotaCredito, id, Texto, 0)).unwrap();

    // 1.000 menos 400, más 100: quedan 700.
    let menos = emitir(&nota("c", NotaCredito, id, Montos, 400)).unwrap();
    emitir(&nota("d", NotaDebito, id, Montos, 100)).unwrap();
    no_calza(emitir(&nota("x", NotaCredito, id, Montos, 701)), "$ 833");
    no_calza(emitir(&nota("x", NotaCredito, id, Anula, 1000)), "supera");
    // Al anular la nota que rebajaba, vuelve lo que quitó.
    emitir(&nota("n", NotaDebito, &menos.id, Anula, 400)).unwrap();
    let menos = almacen.documento("e", &menos.id).unwrap();
    assert_eq!(menos.anulado_por, Some(por(NotaDebito, 2, false)));
    let anula = emitir(&nota("a", NotaCredito, id, Anula, 1000)).unwrap();
    let factura = almacen.documento("e", id).unwrap();
    assert_eq!(
        factura.anulado_por,
        Some(por(NotaCredito, anula.folio, false))
    );
    invalido(
        emitir(&nota("x", NotaCredito, id, Anula, 1000)),
        "referencia",
        &format!("ya está anulado por la nota de crédito N° {}", anula.folio),
    );
    let creditos = almacen.documentos("e", Some(NotaCredito), "", 1).unwrap();
    assert_eq!(creditos.datos.len(), 3);
}

fn por(tipo: Tipo, folio: u32, anulada: bool) -> AnuladoPor {
    AnuladoPor {
        tipo,
        folio,
        anulada,
        rebajada: false,
    }
}

/// Anulado, solo si la nota que lo anuló conserva todo su monto. Si no, se debe por esa parte.
#[test]
fn si_se_rebaja_la_nota_que_anulo_el_documento_vuelve_a_deberse() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    let anulado_por = |id: &str| {
        let ficha = almacen.documento("e", id).unwrap().anulado_por;
        let lista = almacen.documentos("e", None, "", 1).unwrap().datos;
        let en_lista = lista.into_iter().find(|d| d.id == id).unwrap();
        assert_eq!(en_lista.anulado_por, ficha);
        ficha.map(|nota| (nota.anulada, nota.rebajada))
    };
    let vale = Some((false, false));
    let anulada = Some((true, false));
    let rebajada = Some((false, true));
    use Correccion::{Anula, Montos, Texto};

    // Por todo, o por una parte.
    for monto in [1000, 300] {
        let clave = |cual: &str| format!("{cual}{monto}");
        let factura = emitir(&emision(&clave("f"), Factura)).unwrap().id;
        let credito = emitir(&nota(&clave("c"), NotaCredito, &factura, Anula, 1000));
        let credito = credito.unwrap().id;
        emitir(&nota(&clave("t"), NotaCredito, &credito, Texto, 0)).unwrap();
        assert_eq!(anulado_por(&factura), vale);
        let debito = emitir(&nota(&clave("d"), NotaDebito, &credito, Montos, monto));
        let debito = debito.unwrap().id;
        assert_eq!(anulado_por(&factura), rebajada, "{monto}");
        assert_eq!(anulado_por(&credito), None);
        // Se debe, y se le pueden hacer notas. Solo anular no, porque ya tuvo una que anulaba.
        invalido(
            emitir(&nota("x", NotaCredito, &factura, Anula, 1000)),
            "referencia",
            "La nota que lo anuló después se rebajó. Para rebajarlo, haz una nota de crédito por \
             monto.",
        );
        emitir(&nota(&clave("e"), NotaDebito, &factura, Montos, 500)).unwrap();
        // Al anular la rebaja, la de crédito vale entera otra vez.
        emitir(&nota(&clave("g"), NotaCredito, &debito, Anula, monto)).unwrap();
        assert_eq!(anulado_por(&factura), vale);
        assert_eq!(anulado_por(&debito), vale);
    }

    // La que anuló a la que anuló también se puede rebajar.
    let factura = emitir(&emision("2f", Factura)).unwrap().id;
    let credito = emitir(&nota("2c", NotaCredito, &factura, Anula, 1000)).unwrap();
    let debito = emitir(&nota("2d", NotaDebito, &credito.id, Anula, 1000)).unwrap();
    assert_eq!(anulado_por(&factura), anulada);
    emitir(&nota("2e", NotaCredito, &debito.id, Montos, 400)).unwrap();
    assert_eq!(anulado_por(&factura), rebajada);
    assert_eq!(anulado_por(&credito.id), rebajada);
    emitir(&nota("2g", NotaCredito, &debito.id, Montos, 600)).unwrap();
    assert_eq!(anulado_por(&factura), vale);
    assert_eq!(anulado_por(&credito.id), rebajada);
}

/// Cada nota anula a la anterior: la de una factura deja de valer, y vuelve a valer.
#[test]
fn se_sabe_si_la_nota_que_anulo_tambien_se_anulo() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito, NotaDebito]);
    let otra = almacen.emitir("e", &emision("otra", Factura), AHORA);
    let mut ids = vec![
        almacen
            .emitir("e", &emision("f", Factura), AHORA)
            .unwrap()
            .valor
            .id,
    ];
    let esperado = [
        vec![None],
        vec![Some(por(NotaCredito, 1, false)), None],
        vec![
            Some(por(NotaCredito, 1, true)),
            Some(por(NotaDebito, 1, false)),
            None,
        ],
        vec![
            Some(por(NotaCredito, 1, false)),
            Some(por(NotaDebito, 1, true)),
            Some(por(NotaCredito, 2, false)),
            None,
        ],
    ];
    for (n, esperado) in esperado.into_iter().enumerate() {
        if n > 0 {
            let tipo = [NotaDebito, NotaCredito][n % 2];
            let mut nota = emision(&n.to_string(), tipo);
            nota.corrige = Some(Corrige {
                documento_id: ids[n - 1].clone(),
                correccion: Correccion::Anula,
                razon: "Prueba".into(),
            });
            ids.push(almacen.emitir("e", &nota, AHORA).unwrap().valor.id);
        }
        let fichas: Vec<_> = ids
            .iter()
            .map(|id| almacen.documento("e", id).unwrap().anulado_por)
            .collect();
        assert_eq!(fichas, esperado, "ficha, con {n} notas");
        let mut lista = almacen.documentos("e", None, "", 1).unwrap().datos;
        lista.reverse();
        assert_eq!(lista[0].id, otra.as_ref().unwrap().valor.id);
        let lista: Vec<_> = lista.into_iter().skip(1).map(|d| d.anulado_por).collect();
        assert_eq!(lista, esperado, "lista, con {n} notas");
    }
}

/// Una nota de `e` que corrige `id`.
fn nota(clave: &str, tipo: Tipo, id: &str, correccion: Correccion, precio: i64) -> Emision {
    let mut nota = emision(clave, tipo);
    nota.items = vec![item("Corrección", precio)];
    nota.corrige = Some(Corrige {
        documento_id: id.into(),
        correccion,
        razon: "Prueba".into(),
    });
    nota
}

/// Vuelve a valer, pero solo se rebaja por monto.
#[test]
fn lo_que_volvio_a_valer_no_se_anula_otra_vez() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    use Correccion::{Anula, Montos};
    let factura = emitir(&emision("f", Factura)).unwrap();
    let credito = emitir(&nota("c", NotaCredito, &factura.id, Anula, 1000)).unwrap();
    let debito = emitir(&nota("d", NotaDebito, &credito.id, Anula, 1000)).unwrap();
    invalido(
        emitir(&nota("x", NotaCredito, &factura.id, Anula, 1000)),
        "referencia",
        "La nota que lo anuló ya no vale. Para rebajarlo, haz una nota de crédito por monto.",
    );
    emitir(&nota("c2", NotaCredito, &debito.id, Anula, 1000)).unwrap();
    invalido(
        emitir(&nota("x", NotaDebito, &credito.id, Anula, 1000)),
        "referencia",
        "La nota que lo anuló ya no vale. Para rebajarlo, haz una nota de débito por monto.",
    );
    emitir(&nota("d2", NotaDebito, &credito.id, Montos, 1000)).unwrap();
    emitir(&nota("c3", NotaCredito, &factura.id, Montos, 1000)).unwrap();
}

/// Es una regla nuestra: no se cobra más sobre algo anulado.
#[test]
fn sobre_lo_anulado_no_va_una_nota_de_debito() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    use Correccion::{Anula, Montos};
    let factura = emitir(&emision("f", Factura)).unwrap();
    let credito = emitir(&nota("c", NotaCredito, &factura.id, Anula, 1000)).unwrap();
    invalido(
        emitir(&nota("x", NotaDebito, &factura.id, Montos, 500)),
        "referencia",
        "Ese documento está anulado por la nota de crédito N° 1: no lleva una nota de débito.",
    );
    // Si vuelve a valer, sí.
    emitir(&nota("d", NotaDebito, &credito.id, Anula, 1000)).unwrap();
    emitir(&nota("d2", NotaDebito, &factura.id, Montos, 500)).unwrap();
}

/// Una nota que vuelve a valer, o una de débito que deja de valer, no deja rebajado más de lo que
/// se cobró.
#[test]
fn el_tope_cuenta_la_cadena_entera() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    let no_calza = |pedido: &Emision, pista: &str| {
        let hecho = emitir(pedido);
        let Err(ErrorAlmacen::MontoNoCalza(texto)) = &hecho else {
            panic!("{hecho:?}");
        };
        assert!(texto.contains(pista), "{texto}");
    };
    use Correccion::{Anula, Montos};

    // La de crédito volvió a valer: no queda nada.
    let uno = emitir(&emision("1", Factura)).unwrap();
    let credito = emitir(&nota("1c", NotaCredito, &uno.id, Anula, 1000)).unwrap();
    let debito = emitir(&nota("1d", NotaDebito, &credito.id, Anula, 1000)).unwrap();
    emitir(&nota("1e", NotaCredito, &debito.id, Anula, 1000)).unwrap();
    no_calza(
        &nota("x", NotaCredito, &uno.id, Montos, 1),
        "No queda nada por corregir",
    );

    // Mientras no valía se rebajó de nuevo: ya no puede volver.
    let dos = emitir(&emision("2", Factura)).unwrap();
    let credito = emitir(&nota("2c", NotaCredito, &dos.id, Montos, 700)).unwrap();
    let debito = emitir(&nota("2d", NotaDebito, &credito.id, Anula, 700)).unwrap();
    emitir(&nota("2e", NotaCredito, &dos.id, Montos, 1000)).unwrap();
    no_calza(
        &nota("x", NotaCredito, &debito.id, Anula, 700),
        "la factura N° 2 quedaría rebajada en más de lo que se cobró",
    );

    // Se rebajó también lo que sumó la de débito: no se le puede quitar.
    let tres = emitir(&emision("3", Factura)).unwrap();
    let debito = emitir(&nota("3d", NotaDebito, &tres.id, Montos, 500)).unwrap();
    emitir(&nota("3c", NotaCredito, &tres.id, Montos, 1500)).unwrap();
    for correccion in [Anula, Montos] {
        no_calza(
            &nota("x", NotaCredito, &debito.id, correccion, 500),
            "la factura N° 3",
        );
    }
}

fn exento(precio: i64) -> Item {
    let mut exento = item("Exento", precio);
    exento.impuesto = "exento".into();
    exento
}

/// Lo afecto con su IVA y lo exento se cuentan aparte: si no, se devuelve IVA que nadie cobró.
#[test]
fn no_se_devuelve_mas_iva_del_que_se_cobro() {
    let (_dir, almacen) = lista(&[Factura, Boleta, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    let con = |mut pedido: Emision, afecto: i64, sin_iva: i64| {
        pedido.items = vec![item("Afecto", afecto), exento(sin_iva)];
        pedido.items.retain(|item| !item.precio_unitario.is_zero());
        pedido
    };
    let no_calza = |pedido: &Emision| {
        let hecho = emitir(pedido);
        assert!(
            matches!(hecho, Err(ErrorAlmacen::MontoNoCalza(_))),
            "{hecho:?}"
        );
    };
    use Correccion::{Anula, Montos};

    let uno = emitir(&con(emision("1", Factura), 100, 9000)).unwrap();
    assert_eq!((uno.neto, uno.exento, uno.iva), (100, 9000, 19));
    let sobre = |clave: &str, id: &str, afecto, sin_iva| {
        con(nota(clave, NotaCredito, id, Montos, 1), afecto, sin_iva)
    };
    no_calza(&sobre("x", &uno.id, 7600, 0));
    no_calza(&sobre("x", &uno.id, 101, 0));
    no_calza(&sobre("x", &uno.id, 0, 9001));
    // Cada parte llega hasta su tope, junta o por separado.
    emitir(&sobre("1a", &uno.id, 100, 0)).unwrap();
    no_calza(&sobre("x", &uno.id, 1, 0));
    emitir(&sobre("1b", &uno.id, 0, 9000)).unwrap();

    // Con el total exacto tampoco. Y las notas de las notas cuentan igual.
    let dos = emitir(&con(emision("2", Factura), 1000, 1000)).unwrap();
    no_calza(&sobre("x", &dos.id, 1840, 0));
    let credito = emitir(&sobre("2a", &dos.id, 500, 1000)).unwrap();
    no_calza(&con(nota("x", NotaDebito, &credito.id, Montos, 1), 501, 0));
    emitir(&con(nota("2b", NotaDebito, &credito.id, Montos, 1), 0, 400)).unwrap();
    no_calza(&sobre("x", &dos.id, 0, 401));
    emitir(&sobre("2c", &dos.id, 500, 400)).unwrap();

    // En una boleta el precio ya trae el IVA: el peso que cambia entre neto e IVA no estorba.
    let tres = emitir(&con(emision("3", Boleta), 1000, 700)).unwrap();
    let boleta = |clave: &str, afecto, sin_iva| {
        let mut nota = sobre(clave, &tres.id, afecto, sin_iva);
        nota.receptor = None;
        nota
    };
    for clave in ["3a", "3b", "3c"] {
        emitir(&boleta(clave, 333, 0)).unwrap();
    }
    no_calza(&boleta("x", 2, 0));
    emitir(&boleta("3d", 1, 700)).unwrap();
    let mut anula = con(nota("x", NotaCredito, &tres.id, Anula, 1), 1000, 700);
    anula.receptor = None;
    no_calza(&anula);
}

/// Dice cuánto cabe, y con qué precio se llega.
#[test]
fn el_rechazo_dice_que_nota_se_puede_hacer() {
    let (_dir, almacen) = lista(&[Factura, Boleta, NotaCredito, NotaDebito]);
    let emitir = |pedido: &Emision| almacen.emitir("e", pedido, AHORA).map(|c| c.valor);
    let no_calza = |pedido: &Emision, esperado: &str| {
        let Err(ErrorAlmacen::MontoNoCalza(texto)) = emitir(pedido) else {
            panic!("debía rechazarse: {esperado}");
        };
        assert_eq!(texto, esperado);
    };
    use Correccion::{Anula, Montos};
    let supera = "La nota supera lo que queda por corregir de ese documento";

    let uno = emitir(&emision("1", Factura)).unwrap().id;
    emitir(&nota("1a", NotaCredito, &uno, Montos, 300)).unwrap();
    no_calza(
        &nota("x", NotaCredito, &uno, Anula, 1000),
        &format!(
            "{supera}: $ 833 con IVA. Haz una nota de crédito por monto de $ 833: $ 700 más IVA."
        ),
    );
    let resto = emitir(&nota("1b", NotaCredito, &uno, Montos, 700)).unwrap();
    assert_eq!(resto.total, 833);
    no_calza(
        &nota("x", NotaCredito, &uno, Montos, 1),
        "No queda nada por corregir de ese documento.",
    );

    // Tres líneas de $ 3, devueltas de a una: la última no llega justo.
    let mut dos = emision("2", Factura);
    dos.items = vec![item("Una", 3), item("Dos", 3), item("Tres", 3)];
    let dos = emitir(&dos).unwrap().id;
    for clave in ["2a", "2b"] {
        emitir(&nota(clave, NotaCredito, &dos, Montos, 3)).unwrap();
    }
    no_calza(
        &nota("x", NotaCredito, &dos, Montos, 3),
        &format!(
            "{supera}: $ 3 con IVA. Haz una nota de crédito por monto de $ 2: $ 2 más IVA. Lo que \
             falta es por el redondeo del IVA, y va en otra nota."
        ),
    );
    emitir(&nota("2c", NotaCredito, &dos, Montos, 2)).unwrap();
    emitir(&nota("2d", NotaCredito, &dos, Montos, 1)).unwrap();

    // Con algo exento. El límite puede estar en el documento de más arriba.
    let mut tres = emision("3", Factura);
    tres.items = vec![item("Afecto", 100), exento(9000)];
    let tres = emitir(&tres).unwrap().id;
    no_calza(
        &nota("x", NotaCredito, &tres, Montos, 7600),
        &format!(
            "{supera}: $ 119 con IVA y $ 9.000 exento. Haz una nota de crédito por monto de \
             $ 9.119: $ 100 más IVA y $ 9.000 exento."
        ),
    );
    let debito = emitir(&nota("3a", NotaDebito, &tres, Montos, 1000))
        .unwrap()
        .id;
    emitir(&nota("3b", NotaCredito, &tres, Montos, 200)).unwrap();
    no_calza(
        &nota("x", NotaCredito, &debito, Anula, 1000),
        "Con esa nota, la factura N° 3 quedaría rebajada en más de lo que se cobró. Haz una nota \
         de crédito por monto de $ 1.071: $ 900 más IVA.",
    );
    emitir(&nota("3c", NotaCredito, &debito, Montos, 900)).unwrap();
    no_calza(
        &nota("x", NotaCredito, &debito, Montos, 1),
        "Con esa nota, la factura N° 3 quedaría rebajada en más de lo que se cobró. Ya no se le \
         puede rebajar nada.",
    );

    // En una boleta el precio ya trae el IVA.
    let cuatro = emitir(&emision("4", Boleta)).unwrap().id;
    let mut boleta = nota("x", NotaCredito, &cuatro, Montos, 1001);
    boleta.receptor = None;
    no_calza(
        &boleta,
        &format!(
            "{supera}: $ 1.000 con IVA. Haz una nota de crédito por monto de $ 1.000: $ 1.000 con \
             IVA."
        ),
    );
}

/// Notas al azar, unas sobre otras. Lo cobrado menos lo devuelto nunca baja de cero, y lo que se
/// rechaza es porque bajaría en algún documento, o por una de las reglas de anular.
#[test]
fn notas_al_azar_nunca_devuelven_mas_de_lo_cobrado() {
    let cuentas: Vec<_> = std::thread::scope(|hilos| {
        let todos: Vec<_> = (0..6)
            .map(|hilo| hilos.spawn(move || notas_al_azar(20_261_225 + hilo, 10)))
            .collect();
        todos.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let suma = |cual: usize| cuentas.iter().map(|c| c[cual]).sum::<u32>();
    let (hechas, por_monto, por_regla) = (suma(0), suma(1), suma(2));
    println!("{hechas} notas; rechazadas {por_monto} por monto y {por_regla} por las reglas");
    println!("{} como proponía el rechazo", suma(3));
    assert!(hechas > 300 && por_monto > 100 && por_regla > 100 && suma(3) > 50);
}

/// Cuántas se hicieron, cuántas se rechazaron por monto y por las reglas, y cuántas se hicieron como
/// proponía el rechazo.
fn notas_al_azar(mut semilla: u64, vueltas: u32) -> [u32; 4] {
    struct Hecho {
        id: String,
        tipo: Tipo,
        /// Lo afecto con su IVA, y lo exento.
        partes: [i64; 2],
        sobre: Option<usize>,
        anula: bool,
    }
    /// Lo que vale con todas sus notas, una por una hacia abajo.
    fn vale(hechos: &[Hecho], i: usize, parte: usize) -> i64 {
        let suma: i64 = (0..hechos.len())
            .filter(|n| hechos[*n].sobre == Some(i))
            .map(|n| match hechos[n].tipo == hechos[i].tipo {
                _ if hechos[i].tipo == Factura && hechos[n].tipo == NotaCredito => {
                    -vale(hechos, n, parte)
                }
                _ if hechos[i].tipo == Factura => vale(hechos, n, parte),
                true => vale(hechos, n, parte),
                false => -vale(hechos, n, parte),
            })
            .sum();
        hechos[i].partes[parte] + suma
    }
    fn quien_anula(hechos: &[Hecho], i: usize) -> Option<usize> {
        (0..hechos.len()).find(|n| hechos[*n].sobre == Some(i) && hechos[*n].anula)
    }
    fn entera(hechos: &[Hecho], i: usize) -> bool {
        !anulado(hechos, i) && (0..2).all(|p| vale(hechos, i, p) >= hechos[i].partes[p])
    }
    fn anulado(hechos: &[Hecho], i: usize) -> bool {
        quien_anula(hechos, i).is_some_and(|n| entera(hechos, n))
    }

    let mut azar = |hasta: usize| {
        semilla = semilla
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(semilla >> 33).unwrap() % hasta
    };
    let (_dir, almacen) = lista(&[]);
    for tipo in [Factura, NotaCredito, NotaDebito] {
        almacen.pedir_folios("e", tipo, 1000, AHORA).unwrap();
    }
    let (mut hechas, mut por_monto, mut por_regla, mut propuestas) = (0, 0, 0, 0);
    for vuelta in 0..vueltas {
        // La mitad lleva también algo exento.
        let mut factura = emision(&format!("{vuelta}"), Factura);
        if vuelta % 2 == 1 {
            factura.items.push(exento(900));
        }
        let factura = almacen.emitir("e", &factura, AHORA);
        let factura = factura.unwrap().valor;
        let mut hechos = vec![Hecho {
            id: factura.id,
            tipo: Factura,
            partes: [factura.neto + factura.iva, factura.exento],
            sobre: None,
            anula: false,
        }];
        for paso in 0..25 {
            let i = azar(hechos.len());
            let anula = azar(2) == 0;
            let contraria = if hechos[i].tipo == NotaCredito {
                NotaDebito
            } else {
                NotaCredito
            };
            let tipo = if anula {
                contraria
            } else {
                [NotaCredito, NotaDebito][azar(2)]
            };
            let ([precio, sin_iva], correccion) = if anula {
                // Con su IVA vuelve a dar lo mismo.
                let [afecto, sin_iva] = hechos[i].partes;
                ([afecto * 100 / 119, sin_iva], Correccion::Anula)
            } else {
                let sin_iva = [0, 0, 100, 500][azar(4)];
                ([[100, 500, 1000][azar(3)], sin_iva], Correccion::Montos)
            };
            let regla = (anula && quien_anula(&hechos, i).is_some())
                || (tipo == NotaDebito && anulado(&hechos, i));
            let mut pedido = nota(
                &format!("{vuelta}-{paso}"),
                tipo,
                &hechos[i].id,
                correccion,
                precio,
            );
            if sin_iva > 0 {
                pedido.items.push(exento(sin_iva));
            }
            hechos.push(Hecho {
                id: String::new(),
                tipo,
                partes: [precio * 119 / 100, sin_iva],
                sobre: Some(i),
                anula,
            });
            let baja =
                (0..hechos.len()).any(|n| vale(&hechos, n, 0) < 0 || vale(&hechos, n, 1) < 0);
            let caso = format!("vuelta {vuelta}, paso {paso}, {tipo:?} sobre {i}, anula {anula}");
            match almacen.emitir("e", &pedido, AHORA) {
                Ok(hecho) => {
                    assert!(!regla && !baja, "{caso}: no debía salir");
                    let ultimo = hechos.last_mut().unwrap();
                    let hecha = [hecho.valor.neto + hecho.valor.iva, hecho.valor.exento];
                    assert_eq!(hecha, ultimo.partes, "{caso}");
                    ultimo.id = hecho.valor.id;
                    hechas += 1;
                }
                Err(ErrorAlmacen::MontoNoCalza(texto)) => {
                    assert!(!regla && baja, "{caso}: debía salir");
                    hechos.pop();
                    por_monto += 1;
                    // Lo que propone se puede hacer.
                    let Some((_, propone)) = texto.split_once("por monto de ") else {
                        continue;
                    };
                    let monto = |antes: &str| {
                        let (monto, _) = propone.split_once(antes)?;
                        let monto = monto.rsplit_once("$ ")?.1.replace('.', "");
                        monto.parse::<i64>().ok()
                    };
                    let (neto, sin_iva) = (monto(" más IVA"), monto(" exento"));
                    let clave = format!("{vuelta}-{paso}-p");
                    let mut pedido = nota(&clave, tipo, &hechos[i].id, Correccion::Montos, 1);
                    pedido.items = neto.map(|neto| item("Resto", neto)).into_iter().collect();
                    pedido.items.extend(sin_iva.map(exento));
                    let hecho = almacen.emitir("e", &pedido, AHORA);
                    let hecho = hecho
                        .unwrap_or_else(|e| panic!("{caso}: {texto} {e}"))
                        .valor;
                    hechos.push(Hecho {
                        id: hecho.id,
                        tipo,
                        partes: [hecho.neto + hecho.iva, hecho.exento],
                        sobre: Some(i),
                        anula: false,
                    });
                    propuestas += 1;
                }
                Err(ErrorAlmacen::Invalido(error)) if error.codigo == "referencia" => {
                    assert!(regla, "{caso}: {error}");
                    hechos.pop();
                    por_regla += 1;
                }
                Err(error) => panic!("{caso}: {error}"),
            }
        }
        // La cuenta simple: las facturas y notas de débito cobran, las de crédito devuelven.
        for parte in 0..2 {
            let cuenta = |h: &Hecho| match h.tipo {
                NotaCredito => -h.partes[parte],
                _ => h.partes[parte],
            };
            let cuenta: i64 = hechos.iter().map(cuenta).sum();
            assert!(cuenta >= 0, "vuelta {vuelta}: {cuenta}");
        }
        for (i, hecho) in hechos.iter().enumerate() {
            let visto = almacen.documento("e", &hecho.id).unwrap().anulado_por;
            let visto = visto.map(|n| (n.anulada, n.rebajada));
            let esperado = quien_anula(&hechos, i).map(|n| {
                let anulada = anulado(&hechos, n);
                (anulada, !anulada && !entera(&hechos, n))
            });
            assert_eq!(visto, esperado, "vuelta {vuelta}, documento {i}");
        }
    }
    [hechas, por_monto, por_regla, propuestas]
}

#[test]
fn se_buscan_del_ultimo_al_primero() {
    let (_dir, almacen) = lista(&[Factura, Boleta]);
    for n in 1..=51 {
        let tipo = if n == 51 { Factura } else { Boleta };
        almacen
            .emitir("e", &emision(&format!("{n}"), tipo), AHORA)
            .unwrap();
    }
    let folios = |tipo, buscar: &str, pagina| -> (Vec<u32>, bool) {
        let p = almacen.documentos("e", tipo, buscar, pagina).unwrap();
        (p.datos.iter().map(|d| d.folio).collect(), p.hay_mas)
    };
    let (primera, hay_mas) = folios(None, "", 1);
    assert_eq!((&primera[..3], hay_mas), (&[1, 50, 49][..], true));
    assert_eq!(folios(None, "", 2), (vec![1], false));
    assert_eq!(folios(Some(Factura), "", 1), (vec![1], false));
    assert_eq!(folios(None, "senales", 1), (vec![1], false));
    assert_eq!(folios(None, "77.654", 1), (vec![1], false));
    assert_eq!(folios(None, "49", 1), (vec![49], false));
    assert_eq!(folios(None, "nada", 1), (vec![], false));
}

/// Desde varios hilos, con algunos pidiendo lo mismo a la vez.
#[test]
fn varios_hilos_no_repiten_ni_pierden_folios() {
    let (_dir, almacen) = lista(&[Boleta]);
    let hechos: Vec<(u32, u32, bool)> = std::thread::scope(|hilos| {
        let todos: Vec<_> = (0..6)
            .map(|hilo| {
                let almacen = &almacen;
                hilos.spawn(move || {
                    (0..8)
                        .map(|n| {
                            // Los hilos van de a dos con las mismas claves.
                            let clave = hilo / 2 * 8 + n;
                            let pedido = emision(&clave.to_string(), Boleta);
                            let hecho = almacen.emitir("e", &pedido, AHORA).unwrap();
                            (clave, hecho.valor.folio, hecho.repetido)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        todos.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let nuevos: BTreeSet<u32> = hechos.iter().filter(|h| !h.2).map(|h| h.1).collect();
    assert_eq!(nuevos, (1..=24).collect());
    let pares: BTreeSet<(u32, u32)> = hechos.iter().map(|h| (h.0, h.1)).collect();
    assert_eq!(pares.len(), 24, "una clave, un folio");
}

/// Desde afuera, sin `recursive_triggers`, `INSERT OR REPLACE` borra sin pasar por los disparadores
/// de borrar.
#[test]
fn nada_guardado_se_reemplaza_desde_afuera() {
    let (_dir, almacen) = lista(&[Factura, NotaCredito]);
    let factura = almacen.emitir("e", &emision("f", Factura), AHORA).unwrap();
    let mut nota = emision("n", NotaCredito);
    nota.corrige = Some(Corrige {
        documento_id: factura.valor.id,
        correccion: Correccion::Anula,
        razon: "Prueba".into(),
    });
    almacen.emitir("e", &nota, AHORA).unwrap();
    let con = almacen.con();
    con.execute_batch(
        "INSERT INTO folios_perdidos VALUES ('76123456-0', 39, 1, 9, 'respaldo', 0);
         PRAGMA recursive_triggers = OFF; PRAGMA foreign_keys = OFF;",
    )
    .unwrap();
    for tabla in [
        "documentos",
        "documento_referencias",
        "cafs",
        "folios_perdidos",
        "base",
    ] {
        let leer = || -> Vec<String> {
            let mut consulta = con.prepare(&format!("SELECT * FROM {tabla}")).unwrap();
            let columnas = consulta.column_count();
            let filas = consulta.query_map([], |f| {
                (0..columnas)
                    .map(|i| f.get_ref(i).map(|v| format!("{v:?}")))
                    .collect()
            });
            filas.unwrap().map(Result::unwrap).collect()
        };
        let antes = leer();
        for sql in [
            format!("INSERT OR REPLACE INTO {tabla} SELECT * FROM {tabla}"),
            format!("REPLACE INTO {tabla} SELECT * FROM {tabla} ORDER BY rowid DESC LIMIT 1"),
        ] {
            assert!(con.execute(&sql, []).is_err(), "{sql}");
            assert_eq!(leer(), antes, "{sql}");
        }
    }
    // Con otro id, y el mismo lugar o la misma clave.
    for cambio in [
        "'x', empresa_id, rut_emisor, tipo, folio",
        "id, empresa_id, rut_emisor, 33, 7",
    ] {
        let sql = format!(
            "INSERT OR REPLACE INTO documentos SELECT {cambio}, caf_id, fecha, estado, borrador_id,
                 receptor_rut, receptor_nombre, receptor_busqueda, neto, exento, iva, total, clave,
                 pedido_hash, xml, creado_en FROM documentos WHERE tipo = 33"
        );
        assert!(con.execute(&sql, []).is_err(), "{cambio}");
    }
    let sql =
        "INSERT OR REPLACE INTO cafs SELECT id, empresa_id, rut, tipo, 500, 600, 500, publico,
                   llave_cifrada, autoridad_id, creado_en FROM cafs WHERE tipo = 33";
    let error = con.execute(sql, []).unwrap_err().to_string();
    assert!(error.contains("no se reemplaza"), "{error}");
}
