mod comun;

use comun::{cliente, item, nota, numero, pedido, referencia};
use getfactura_domain::Descuento;
use getfactura_fiscal::{Correccion, FormaDePago, Montos, Pedido, Tipo, preparar};
use time::macros::date;

fn montos(pedido: Pedido) -> Montos {
    preparar(pedido).expect("pedido bueno").montos().clone()
}

/// Neto, exento, IVA y total.
fn cuatro(montos: &Montos) -> [String; 4] {
    [montos.neto, montos.exento, montos.iva, montos.total].map(|m| m.to_string())
}

/// Cambia un pedido bueno y revisa el campo y el mensaje del error.
#[track_caller]
fn rechaza(tipo: Tipo, cambio: impl FnOnce(&mut Pedido), campo: &str, parte: &str) {
    let mut malo = pedido(tipo);
    cambio(&mut malo);
    let error = preparar(malo).expect_err("debía rechazarse");
    assert_eq!(error.codigo, campo, "{}", error.mensaje);
    assert!(error.mensaje.contains(parte), "{}", error.mensaje);
}

#[test]
fn los_seis_tipos_se_preparan() {
    for tipo in Tipo::TODOS {
        assert!(preparar(pedido(tipo)).is_ok(), "{tipo:?}");
        assert_eq!(Tipo::desde_codigo(tipo.codigo()), Some(tipo));
    }
    assert_eq!(
        Tipo::TODOS.map(Tipo::codigo),
        [33, 34, 39, 41, 56, 61],
        "números del SII"
    );
}

#[test]
fn factura_con_descuentos_y_exentos() {
    let mut factura = pedido(Tipo::Factura);
    factura.items = vec![
        item("Afecto", "2", "1000", "iva"),
        item("Exento", "1", "500", "exento"),
    ];
    factura.items[0].descuento = Some(Descuento::Porcentaje(numero("10")));
    factura.descuento_global = Some(numero("10"));
    let montos = montos(factura);
    // 1.620 × 19 % = 307,8
    assert_eq!(cuatro(&montos), ["1620", "450", "308", "2378"]);
    assert_eq!(montos.lineas[0].descuento, numero("200"));
    assert_eq!(montos.subtotal, numero("2300"));
    assert_eq!(montos.descuento_global, numero("230"));
    assert!(!montos.con_iva);
}

#[test]
fn la_boleta_cobra_justo_la_suma() {
    let mut boleta = pedido(Tipo::Boleta);
    assert_eq!(cuatro(&montos(boleta.clone())), ["840", "0", "160", "1000"]);
    boleta.descuento_global = Some(numero("10"));
    assert_eq!(cuatro(&montos(boleta.clone())), ["756", "0", "144", "900"]);
    boleta.descuento_global = None;
    boleta.items = vec![
        item("Pan", "1", "990", "iva"),
        item("Libro", "1", "100", "exento"),
    ];
    let mixta = montos(boleta);
    assert_eq!(cuatro(&mixta), ["832", "100", "158", "1090"]);
    assert!(mixta.con_iva);
}

#[test]
fn lo_exento_no_lleva_iva() {
    for tipo in [Tipo::FacturaExenta, Tipo::BoletaExenta] {
        let mut exento = pedido(tipo);
        exento.items = vec![item("Clase", "3", "333", "exento")];
        let montos = montos(exento);
        assert_eq!(cuatro(&montos), ["0", "999", "0", "999"]);
        assert!(!montos.con_iva);
    }
}

#[test]
fn la_nota_usa_los_precios_de_lo_que_corrige() {
    for tipo in [Tipo::NotaCredito, Tipo::NotaDebito] {
        for (origen, esperado, con_iva) in [
            (Tipo::Factura, ["1000", "0", "190", "1190"], false),
            (Tipo::FacturaExenta, ["0", "1000", "0", "1000"], false),
            (Tipo::Boleta, ["840", "0", "160", "1000"], true),
            (Tipo::BoletaExenta, ["0", "1000", "0", "1000"], false),
        ] {
            let mut nota = nota(tipo, origen, Correccion::Montos);
            nota.receptor = Some(cliente());
            let montos = montos(nota);
            assert_eq!(cuatro(&montos), esperado, "{tipo:?} de {origen:?}");
            assert_eq!(montos.con_iva, con_iva, "{tipo:?} de {origen:?}");
        }
    }
    // Una nota de débito que anula la nota de crédito de una boleta.
    let mut debito = nota(Tipo::NotaDebito, Tipo::Boleta, Correccion::Anula);
    debito.referencia.as_mut().expect("referencia").tipo = Tipo::NotaCredito;
    assert!(montos(debito).con_iva);
}

#[test]
fn los_montos_mas_grandes_caben_en_18_cifras() {
    for (tipo, cuantos) in [(Tipo::Factura, 60), (Tipo::Boleta, 100)] {
        let mut grande = pedido(tipo);
        grande.items = vec![item("Oro", "999999.9999", "9999999999.9999", "iva"); cuantos];
        let total = montos(grande).total.to_string();
        assert!(total.len() <= 18, "{tipo:?}: {total}");
    }
}

#[test]
fn el_tipo_calza_con_los_items() {
    let exentos = |p: &mut Pedido| p.items = vec![item("Clase", "1", "10", "exento")];
    let afectos = |p: &mut Pedido| p.items.push(item("Pan", "1", "10", "iva"));
    rechaza(Tipo::Factura, exentos, "tipo", "factura exenta");
    rechaza(Tipo::Boleta, exentos, "tipo", "boleta exenta");
    rechaza(Tipo::FacturaExenta, afectos, "tipo", "una factura.");
    rechaza(Tipo::BoletaExenta, afectos, "tipo", "una boleta.");
    let de_exenta = |p: &mut Pedido| {
        p.referencia = Some(referencia(Tipo::FacturaExenta, Correccion::Montos));
    };
    rechaza(Tipo::NotaCredito, de_exenta, "items", "exent");
    // Una nota puede corregir solo la parte exenta de una factura.
    let mut parte = pedido(Tipo::NotaCredito);
    parte.items = vec![item("Clase", "1", "10", "exento")];
    assert!(preparar(parte).is_ok());
}

#[test]
fn cliente_segun_el_tipo() {
    let sin_cliente = |p: &mut Pedido| p.receptor = None;
    rechaza(Tipo::Factura, sin_cliente, "cliente", "cliente");
    rechaza(Tipo::FacturaExenta, sin_cliente, "cliente", "cliente");
    rechaza(Tipo::NotaCredito, sin_cliente, "cliente", "cliente");
    // La nota de una boleta sin cliente tampoco lo lleva.
    assert!(preparar(nota(Tipo::NotaCredito, Tipo::Boleta, Correccion::Anula)).is_ok());
    let mut boleta = pedido(Tipo::Boleta);
    boleta.receptor = Some(cliente());
    assert!(preparar(boleta).is_ok());
}

#[test]
fn forma_de_pago_y_referencia_donde_van() {
    let sin_pago = |p: &mut Pedido| p.forma_de_pago = None;
    let con_pago = |p: &mut Pedido| p.forma_de_pago = Some(FormaDePago::Credito);
    let sin_ref = |p: &mut Pedido| p.referencia = None;
    let con_ref = |p: &mut Pedido| {
        p.referencia = Some(referencia(Tipo::Factura, Correccion::Montos));
    };
    for tipo in Tipo::TODOS {
        if matches!(tipo, Tipo::Factura | Tipo::FacturaExenta) {
            rechaza(tipo, sin_pago, "forma_de_pago", "contado o crédito");
        } else {
            rechaza(tipo, con_pago, "forma_de_pago", "solo va en facturas");
        }
        if tipo.es_nota() {
            rechaza(tipo, sin_ref, "referencia", "documento que corrige");
        } else {
            rechaza(tipo, con_ref, "referencia", "solo va en notas");
        }
    }
}

#[test]
fn referencias_que_no_calzan() {
    let cambio = |tipo, cambiar: fn(&mut getfactura_fiscal::Referencia), parte: &str| {
        let cambio = |p: &mut Pedido| cambiar(p.referencia.as_mut().expect("referencia"));
        rechaza(tipo, cambio, "referencia", parte);
    };
    cambio(Tipo::NotaCredito, |r| r.folio = 0, "folio");
    cambio(
        Tipo::NotaCredito,
        |r| r.fecha = date!(2026 - 12 - 25),
        "fecha",
    );
    cambio(Tipo::NotaCredito, |r| r.origen = Tipo::Boleta, "comienzo");
    cambio(
        Tipo::NotaCredito,
        |r| r.origen = Tipo::NotaDebito,
        "comienzo",
    );
    cambio(Tipo::NotaCredito, |r| r.razon = "x".repeat(91), "90");
    cambio(
        Tipo::NotaCredito,
        |r| r.razon = "uno\ndos".to_string(),
        "saltos",
    );
    let texto: fn(&mut getfactura_fiscal::Referencia) = |r| r.correccion = Correccion::Texto;
    cambio(Tipo::NotaDebito, texto, "nota de crédito");
    let anula: fn(&mut getfactura_fiscal::Referencia) = |r| r.correccion = Correccion::Anula;
    cambio(Tipo::NotaDebito, anula, "nota de crédito");
    let otra: fn(&mut getfactura_fiscal::Referencia) = |r| {
        r.tipo = Tipo::NotaCredito;
        r.correccion = Correccion::Anula;
    };
    cambio(Tipo::NotaCredito, otra, "nota de débito");
}

#[test]
fn corregir_texto_va_en_cero() {
    let texto = |p: &mut Pedido| {
        p.referencia = Some(referencia(Tipo::Factura, Correccion::Texto));
    };
    rechaza(Tipo::NotaCredito, texto, "items", "cero");
    let mut buena = pedido(Tipo::NotaCredito);
    texto(&mut buena);
    buena.items = vec![item("Donde dice sur debe decir norte", "1", "0", "iva")];
    assert_eq!(cuatro(&montos(buena)), ["0", "0", "0", "0"]);
}

#[test]
fn largos_del_sii() {
    use Tipo::{Factura, NotaCredito};
    let n = |cuantas: usize| "ñ".repeat(cuantas);
    // Justo en el límite.
    let mut justo = pedido(Factura);
    let empresa = &mut justo.emisor.ficha;
    empresa.nombre = n(100);
    empresa.actividad = n(80);
    empresa.direccion = n(60);
    empresa.localidad = n(20);
    empresa.correo = format!("{}@ab.example", n(69));
    empresa.telefono = "1".repeat(20);
    let receptor = justo.receptor.as_mut().expect("cliente");
    receptor.nombre = n(100);
    receptor.actividad = n(40);
    receptor.direccion = n(70);
    receptor.localidad = n(20);
    receptor.correo = format!("{}@ab.example", n(69));
    justo.items = vec![item(&n(200), "1", "1", "iva"); 60];
    assert!(preparar(justo.clone()).is_ok());

    // Uno más allá.
    type Cambio = fn(&mut Pedido, String);
    let empresa: [(&str, usize, Cambio); 3] = [
        ("empresa.actividad", 80, |p, t| p.emisor.ficha.actividad = t),
        ("empresa.direccion", 60, |p, t| p.emisor.ficha.direccion = t),
        ("empresa.localidad", 20, |p, t| p.emisor.ficha.localidad = t),
    ];
    for (campo, maximo, poner) in empresa {
        let parte = maximo.to_string();
        rechaza(Factura, |p| poner(p, n(maximo + 1)), campo, &parte);
        rechaza(Factura, |p| poner(p, String::new()), campo, "Falta");
    }
    let receptor: [(&str, usize, Cambio); 3] = [
        ("cliente.actividad", 40, |p, t| {
            p.receptor.as_mut().expect("cliente").actividad = t;
        }),
        ("cliente.direccion", 70, |p, t| {
            p.receptor.as_mut().expect("cliente").direccion = t;
        }),
        ("cliente.localidad", 20, |p, t| {
            p.receptor.as_mut().expect("cliente").localidad = t;
        }),
    ];
    for (campo, maximo, poner) in receptor {
        let parte = maximo.to_string();
        rechaza(Factura, |p| poner(p, n(maximo + 1)), campo, &parte);
        rechaza(Factura, |p| poner(p, String::new()), campo, "Falta");
        // En las notas esos datos son opcionales, con el mismo largo.
        rechaza(NotaCredito, |p| poner(p, n(maximo + 1)), campo, &parte);
        let mut nota = pedido(NotaCredito);
        poner(&mut nota, String::new());
        assert!(preparar(nota).is_ok(), "{campo}");
    }
    let correo = format!("{}@ab.example", n(70));
    let otro = correo.clone();
    let cambio = |p: &mut Pedido| p.emisor.ficha.correo = correo;
    rechaza(Factura, cambio, "empresa.correo", "80");
    let cambio = |p: &mut Pedido| p.receptor.as_mut().expect("cliente").correo = otro;
    rechaza(Factura, cambio, "cliente.correo", "80");
    let cambio = |p: &mut Pedido| p.emisor.ficha.telefono = "1".repeat(21);
    rechaza(Factura, cambio, "empresa.telefono", "20");
    let cambio = |p: &mut Pedido| p.items = vec![item("Pan", "1", "1", "iva"); 61];
    rechaza(Factura, cambio, "items", "60");
    rechaza(Factura, |p| p.items.clear(), "items", "al menos un ítem");
}

#[test]
fn actividades_del_emisor() {
    use Tipo::Factura;
    let campo = "empresa.actividades";
    rechaza(Factura, |p| p.emisor.actividades.clear(), campo, "1 a 4");
    let cinco = |p: &mut Pedido| p.emisor.actividades = vec![475_201; 5];
    rechaza(Factura, cinco, campo, "1 a 4");
    let corto = |p: &mut Pedido| p.emisor.actividades = vec![9_999];
    rechaza(Factura, corto, campo, "6 cifras");
    let largo = |p: &mut Pedido| p.emisor.actividades = vec![1_000_000];
    rechaza(Factura, largo, campo, "6 cifras");
    // El esquema de la boleta no tiene ese dato.
    let mut boleta = pedido(Tipo::Boleta);
    boleta.emisor.actividades.clear();
    assert!(preparar(boleta).is_ok());
}

#[test]
fn letras_que_el_sii_no_admite() {
    use Tipo::Factura;
    let empresa = |p: &mut Pedido| p.emisor.ficha.nombre = "Café €uro".to_string();
    rechaza(Factura, empresa, "empresa.nombre", "«€»");
    let cliente = |p: &mut Pedido| {
        p.receptor.as_mut().expect("cliente").direccion = "Calle “2”".to_string();
    };
    rechaza(Factura, cliente, "cliente.direccion", "«“»");
    let producto = |p: &mut Pedido| p.items.push(item("Taza ☕", "1", "1", "iva"));
    rechaza(Factura, producto, "items", "Ítem 2");
    let razon = |p: &mut Pedido| {
        p.referencia.as_mut().expect("referencia").razon = "año → mes".to_string();
    };
    rechaza(Tipo::NotaCredito, razon, "referencia", "«→»");
    // Todas las letras de ISO-8859-1 sirven.
    let mut todas = pedido(Factura);
    todas.items[0].descripcion = (' '..='~')
        .chain('¡'..='ÿ')
        .filter(|letra| *letra != '\u{AD}')
        .collect();
    assert!(preparar(todas).is_ok());
}

#[test]
fn rut_y_fecha_fuera_de_rango() {
    let chico = |p: &mut Pedido| p.emisor.ficha.identificador = "99999-7".to_string();
    rechaza(Tipo::Factura, chico, "empresa.identificador", "100.000");
    let malo = |p: &mut Pedido| {
        p.receptor.as_mut().expect("cliente").identificador = "77654321-8".to_string();
    };
    rechaza(Tipo::Factura, malo, "cliente.identificador", "RUT");
    let antes = |p: &mut Pedido| p.fecha = date!(2003 - 03 - 31);
    rechaza(Tipo::Factura, antes, "fecha", "2003");
    let despues = |p: &mut Pedido| p.fecha = date!(2051 - 01 - 01);
    rechaza(Tipo::Factura, despues, "fecha", "2050");
}

#[test]
fn montos_que_el_esquema_no_admite() {
    // El esquema no acepta un descuento de cero.
    let nada = |p: &mut Pedido| {
        p.items = vec![item("Clavo", "1", "4", "iva")];
        p.items[0].descuento = Some(Descuento::Porcentaje(numero("10")));
    };
    rechaza(Tipo::Factura, nada, "items", "Ítem 1");
    // Una boleta afecta pide un neto mayor que cero.
    let gratis = |p: &mut Pedido| p.items = vec![item("Muestra", "1", "0", "iva")];
    rechaza(Tipo::Boleta, gratis, "items", "mayor que cero");
    // Lo que ya revisa domain, también se revisa aquí.
    let precio = |p: &mut Pedido| p.items[0].precio_unitario = numero("-1");
    rechaza(Tipo::Factura, precio, "precio_invalido", "Ítem 1");
}

#[test]
fn los_textos_quedan_limpios() {
    let mut sucio = pedido(Tipo::Factura);
    sucio.items[0].descripcion = "  Pan\u{200B} ".to_string();
    sucio.emisor.ficha.nombre = " Ñandú ".to_string();
    let limpio = preparar(sucio).expect("pedido bueno");
    assert_eq!(limpio.pedido().items[0].descripcion, "Pan");
    assert_eq!(limpio.pedido().emisor.ficha.nombre, "Ñandú");
    assert_eq!(limpio.pedido().emisor.ficha.identificador, "76123456-0");
}
