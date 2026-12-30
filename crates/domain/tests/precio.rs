//! El neto de un precio acordado con impuesto. Sección 12 del contrato, `quitar_iva`.
mod comun;
use comun::*;
use getfactura_domain::*;
use rust_decimal::Decimal;

fn neto_de(perfil: &Perfil, con_impuesto: &str) -> NetoDePrecio {
    quitar_impuesto(perfil, d(con_impuesto)).expect(con_impuesto)
}

fn opcion(precio: &str, total: &str) -> OpcionDePrecio {
    OpcionDePrecio {
        precio: d(precio),
        total: d(total),
    }
}

fn exacto(precio: &str, total: &str) -> NetoDePrecio {
    NetoDePrecio {
        exacto: Some(opcion(precio, total)),
        cercanos: vec![],
    }
}

fn cercanos(opciones: &[(&str, &str)]) -> NetoDePrecio {
    let opciones = opciones.iter().map(|(precio, total)| opcion(precio, total));
    NetoDePrecio {
        exacto: None,
        cercanos: opciones.collect(),
    }
}

/// Lo que da `calcular` con ese precio, solo y con cantidad 1.
fn total(perfil: &Perfil, precio: Decimal, impuesto: &str) -> Decimal {
    let mut item = item("1", "0", None, impuesto);
    item.precio_unitario = precio;
    calcular(perfil, &[item], None).expect("calcular").total
}

/// Todos los totales de 1 a 1.190.000, por tramos a la vez. Lo esperado sale de `calcular`, neto
/// por neto: entre el total de uno y el del siguiente no hay ninguno.
#[test]
fn todos_los_totales_calzan_con_calcular() {
    const NETOS: u32 = 1_000_000;
    const TRAMOS: u32 = 8;
    let revisar = |desde: u32, hasta: u32| {
        let opcion = |neto: u32| OpcionDePrecio {
            precio: neto.into(),
            total: total(cl(), neto.into(), "iva"),
        };
        let (mut vistos, mut sin_neto) = (0, 0);
        let mut este = opcion(desde);
        for neto in desde..hasta {
            let siguiente = opcion(neto + 1);
            let hallado = quitar_impuesto(cl(), este.total).expect("exacto");
            assert_eq!(hallado.exacto.as_ref(), Some(&este));
            assert!(hallado.cercanos.is_empty());
            vistos += 1;
            let mut entremedio = este.total + Decimal::ONE;
            while entremedio < siguiente.total {
                let hallado = quitar_impuesto(cl(), entremedio).expect("sin neto");
                assert_eq!(hallado.exacto, None, "{entremedio}");
                assert_eq!(hallado.cercanos, [este.clone(), siguiente.clone()]);
                sin_neto += 1;
                entremedio += Decimal::ONE;
            }
            este = siguiente;
        }
        (vistos, sin_neto)
    };
    let largo = NETOS / TRAMOS;
    let (vistos, sin_neto) = std::thread::scope(|hilos| {
        let tramos: Vec<_> = (0..TRAMOS)
            .map(|n| hilos.spawn(move || revisar(n * largo + 1, (n + 1) * largo + 1)))
            .collect();
        let hechos = tramos.into_iter().map(|tramo| tramo.join().expect("tramo"));
        hechos.fold((0, 0), |(a, b), (c, d)| (a + c, b + d))
    });
    assert_eq!((vistos, sin_neto), (NETOS, 190_000));
}

#[test]
fn ejemplos_y_bordes_en_pesos() {
    assert_eq!(neto_de(cl(), "1"), exacto("1", "1"));
    assert_eq!(neto_de(cl(), "119"), exacto("100", "119"));
    let vecinos = cercanos(&[("28571", "33999"), ("28572", "34001")]);
    assert_eq!(neto_de(cl(), "34000"), vecinos);
    assert_eq!(neto_de(cl(), "3"), cercanos(&[("2", "2"), ("3", "4")]));
    // El precio más alto que acepta un ítem, y un peso más.
    let maximo = neto_de(cl(), "11899999999");
    assert_eq!(maximo, exacto("9999999999", "11899999999"));
    assert_eq!(total(cl(), d("9999999999"), "iva"), d("11899999999"));
}

#[test]
fn lo_que_no_es_un_precio_se_rechaza() {
    for (malo, mensaje) in [
        ("0", "El precio debe ser mayor que cero."),
        ("-119", "El precio debe ser mayor que cero."),
        ("119.5", "El precio no puede tener decimales."),
        ("119.0", "El precio no puede tener decimales."),
        ("11900000000", "El precio es demasiado grande."),
        (
            "79228162514264337593543950335",
            "El precio es demasiado grande.",
        ),
    ] {
        let error = quitar_impuesto(cl(), d(malo)).expect_err(malo);
        assert_eq!(
            (error.codigo, &*error.mensaje),
            ("precio_invalido", mensaje)
        );
    }
}

/// Otra moneda, con centavos, y su impuesto general: 10 %.
#[test]
fn una_moneda_con_decimales() {
    let xx = &inventado();
    assert_eq!(neto_de(xx, "110"), exacto("100.00", "110.00"));
    assert_eq!(neto_de(xx, "0.01"), exacto("0.01", "0.01"));
    let vecinos = cercanos(&[("0.04", "0.04"), ("0.05", "0.06")]);
    assert_eq!(neto_de(xx, "0.05"), vecinos);
    for centavos in 1..20_000 {
        let pedido = Decimal::new(centavos, 2);
        let hallado = quitar_impuesto(xx, pedido).expect("bueno");
        let opciones = hallado.exacto.iter().chain(&hallado.cercanos);
        for opcion in opciones {
            assert_eq!(total(xx, opcion.precio, "general"), opcion.total);
            assert_eq!(opcion.precio.scale(), 2);
        }
        match (&hallado.exacto, &hallado.cercanos[..]) {
            (Some(exacto), []) => assert_eq!(exacto.total, pedido),
            (None, [menor, mayor]) => {
                assert!(menor.total < pedido && pedido < mayor.total);
                assert_eq!(mayor.precio - menor.precio, Decimal::new(1, 2));
            }
            otra => panic!("{pedido}: {otra:?}"),
        }
    }
    let error = quitar_impuesto(xx, d("1.234")).expect_err("tres decimales");
    assert_eq!(error.mensaje, "El precio puede tener hasta 2 decimales.");
    assert_eq!(
        neto_de(xx, "10999999999.99"),
        exacto("9999999999.99", "10999999999.99")
    );
    assert!(quitar_impuesto(xx, d("11000000000")).is_err());
}

/// Con un impuesto tan alto, el primer total posible es 2: bajo él no hay otro.
#[test]
fn sin_vecino_menor_va_solo_el_mayor() {
    const DOBLE: &[ReglaImpuesto] = &[ReglaImpuesto {
        codigo: "doble",
        nombre: "Doble",
        tasa: Some(Decimal::ONE_HUNDRED),
    }];
    let perfil = Perfil {
        impuestos: DOBLE,
        ..*cl()
    };
    assert_eq!(neto_de(&perfil, "1"), cercanos(&[("1", "2")]));
}
