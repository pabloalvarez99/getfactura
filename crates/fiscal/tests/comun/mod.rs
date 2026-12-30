#![allow(dead_code)]

pub mod programas;

use std::sync::LazyLock;

use base64::{Engine, engine::general_purpose::STANDARD};
use getfactura_domain::{Descuento, Ficha, Item};
use getfactura_fiscal::prueba::{self, Autoridad};
use getfactura_fiscal::{
    Caf, Certificado, Correccion, Emisor, Firmado, FormaDePago, Pedido, Referencia, Tipo, firmar,
    preparar,
};
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use rust_decimal::Decimal;
use sha1::Sha1;
use time::{
    Date, PrimitiveDateTime,
    macros::{date, datetime},
};

pub const HOY: Date = date!(2026 - 12 - 24);

pub fn numero(texto: &str) -> Decimal {
    Decimal::from_str_exact(texto).expect("número")
}

pub fn item(descripcion: &str, cantidad: &str, precio: &str, impuesto: &str) -> Item {
    Item {
        descripcion: descripcion.to_string(),
        cantidad: numero(cantidad),
        precio_unitario: numero(precio),
        descuento: None,
        impuesto: impuesto.to_string(),
    }
}

pub fn emisor() -> Emisor {
    Emisor {
        ficha: Ficha {
            identificador: "76.123.456-0".to_string(),
            nombre: "Ferretería Ñandú & Compañía <Sur>".to_string(),
            actividad: "Venta de artículos & \"otros\" <varios>".to_string(),
            direccion: "Peñalolén 123 & 'altillo' <2>".to_string(),
            localidad: "Ñuñoa & <Sur>".to_string(),
            correo: "ventas&co@ejemplo.invalid".to_string(),
            telefono: "+56 2 2345 6789".to_string(),
        },
        actividades: vec![475_201, 11_101],
    }
}

pub fn cliente() -> Ficha {
    Ficha {
        identificador: "77654321-7".to_string(),
        nombre: "Señales \"Áéíóú\" & Hijos <Ltda> 'ü'".to_string(),
        actividad: "Diseño & señalética <vial>".to_string(),
        direccion: "Av. Ñuble 45 & <B>".to_string(),
        localidad: "Curicó & <C>".to_string(),
        correo: "compras&co@ejemplo.invalid".to_string(),
        telefono: String::new(),
    }
}

pub fn referencia(tipo: Tipo, correccion: Correccion) -> Referencia {
    Referencia {
        tipo,
        folio: 7,
        fecha: date!(2026 - 12 - 20),
        correccion,
        razon: "Devolución & <cambio> de \"año\"".to_string(),
        origen: tipo,
    }
}

/// Un pedido bueno de cada tipo. Las notas corrigen una factura.
pub fn pedido(tipo: Tipo) -> Pedido {
    let exento = matches!(tipo, Tipo::FacturaExenta | Tipo::BoletaExenta);
    let factura = matches!(tipo, Tipo::Factura | Tipo::FacturaExenta);
    let impuesto = if exento { "exento" } else { "iva" };
    Pedido {
        tipo,
        fecha: HOY,
        emisor: emisor(),
        receptor: (!tipo.es_boleta()).then(cliente),
        forma_de_pago: factura.then_some(FormaDePago::Contado),
        items: vec![item("Caño de ½\" & codo <90°> 'ñ'", "1", "1000", impuesto)],
        descuento_global: None,
        referencia: tipo
            .es_nota()
            .then(|| referencia(Tipo::Factura, Correccion::Montos)),
    }
}

/// Una nota sobre un documento de venta, con los ítems que le tocan.
pub fn nota(tipo: Tipo, origen: Tipo, correccion: Correccion) -> Pedido {
    let mut nota = pedido(origen);
    nota.tipo = tipo;
    nota.forma_de_pago = None;
    nota.referencia = Some(referencia(origen, correccion));
    nota
}

pub fn azar() -> impl getfactura_fiscal::rand_core::CryptoRng {
    getrandom::rand_core::UnwrapErr(getrandom::SysRng)
}

/// Una por proceso: crear llaves demora.
pub fn autoridad() -> &'static Autoridad {
    static UNA: LazyLock<Autoridad> =
        LazyLock::new(|| prueba::autoridad(&mut azar()).expect("autoridad"));
    &UNA
}

pub fn certificado() -> &'static Certificado {
    static UNO: LazyLock<Certificado> = LazyLock::new(|| {
        prueba::certificado("José Ñuñez, <Hijo> & Cía", "12.345.678-5", &mut azar())
            .expect("certificado")
    });
    &UNO
}

/// Los folios 1 a 1.000 de la empresa de `emisor`, desde el 1 de diciembre.
pub fn caf_secreto(tipo: Tipo) -> Vec<u8> {
    let fecha = date!(2026 - 12 - 01);
    prueba::caf(
        autoridad(),
        &emisor().ficha,
        tipo,
        1,
        1000,
        fecha,
        &mut azar(),
    )
    .expect("caf")
    .secreto()
    .to_vec()
}

pub const AHORA: PrimitiveDateTime = datetime!(2026-12-24 21:05:09);

/// Un CAF por tipo y por proceso, con su XML secreto.
pub fn caf(tipo: Tipo) -> &'static (Vec<u8>, Caf) {
    static TODOS: LazyLock<Vec<(Vec<u8>, Caf)>> = LazyLock::new(|| {
        let publica = autoridad().publica();
        let uno = |tipo| {
            let secreto = caf_secreto(tipo);
            let caf = Caf::leer(&secreto, &publica).expect("caf");
            (secreto, caf)
        };
        Tipo::TODOS.map(uno).into()
    });
    TODOS
        .iter()
        .find(|(_, caf)| caf.tipo() == tipo)
        .expect("tipo")
}

pub fn firmado(pedido: Pedido, folio: u32) -> Firmado {
    let tipo = pedido.tipo;
    let preparado = preparar(pedido).expect("pedido bueno");
    firmar(
        &preparado,
        folio,
        &caf(tipo).1,
        certificado(),
        AHORA,
        &mut azar(),
    )
    .expect("firmar")
}

/// Los pedidos que deben pasar todas las revisiones de afuera, con un nombre para ubicarlos.
pub fn casos() -> Vec<(String, Pedido)> {
    let mut casos: Vec<(String, Pedido)> = Tipo::TODOS
        .map(|tipo| (format!("simple {tipo:?}"), pedido(tipo)))
        .into();
    for tipo in Tipo::TODOS {
        let mut lleno = pedido(tipo);
        let exento = matches!(tipo, Tipo::FacturaExenta | Tipo::BoletaExenta);
        let impuestos = if exento {
            ["exento"; 2]
        } else {
            ["iva", "exento"]
        };
        let largo = "Ñandú \"<&>\" 'á' ".repeat(20);
        let largo: String = largo.chars().take(199).chain(['.']).collect();
        let cuantos = if tipo.es_boleta() { 100 } else { 60 };
        lleno.items = (0..cuantos)
            .map(|n| item(&largo, "1.2345", "9999.5", impuestos[n % 2]))
            .collect();
        lleno.items[0].descuento = Some(Descuento::Porcentaje(numero("12.5")));
        lleno.items[1].descuento = Some(Descuento::Monto(numero("7")));
        lleno.descuento_global = Some(numero("33.33"));
        lleno.emisor.ficha.nombre = "Ñ&".repeat(50);
        lleno.receptor = Some(cliente());
        casos.push((format!("lleno {tipo:?}"), lleno));

        let mut letras = pedido(tipo);
        let todas: String = (' '..='~')
            .chain('\u{A0}'..='ÿ')
            .filter(|l| *l != '\u{AD}')
            .collect();
        letras.items[0].descripcion = todas.clone();
        letras.receptor = Some(cliente());
        letras.receptor.as_mut().expect("cliente").nombre =
            todas.chars().skip(1).take(100).collect();
        casos.push((format!("letras {tipo:?}"), letras));

        let mut enorme = pedido(tipo);
        enorme.items = vec![item("Oro", "999999.9999", "9999999999.9999", impuestos[0]); cuantos];
        casos.push((format!("enorme {tipo:?}"), enorme));

        if tipo.es_nota() {
            for origen in [
                Tipo::Factura,
                Tipo::FacturaExenta,
                Tipo::Boleta,
                Tipo::BoletaExenta,
            ] {
                let nota = nota(tipo, origen, Correccion::Montos);
                casos.push((format!("{tipo:?} de {origen:?}"), nota));
            }
        }
    }
    let mut texto = nota(Tipo::NotaCredito, Tipo::Factura, Correccion::Texto);
    texto.items[0].precio_unitario = numero("0");
    casos.push(("corrige texto".to_string(), texto));

    let mut minimo = nota(Tipo::NotaCredito, Tipo::Boleta, Correccion::Anula);
    minimo.emisor.ficha.correo.clear();
    minimo.emisor.ficha.telefono.clear();
    minimo
        .referencia
        .as_mut()
        .expect("referencia")
        .razon
        .clear();
    casos.push(("nota mínima".to_string(), minimo));

    let mut minima = pedido(Tipo::Boleta);
    minima.emisor.ficha.actividad.clear();
    minima.emisor.ficha.direccion.clear();
    minima.emisor.ficha.localidad.clear();
    casos.push(("boleta mínima".to_string(), minima));
    casos
}

pub fn texto(xml: &[u8]) -> String {
    xml.iter().copied().map(char::from).collect()
}

pub fn latin1(texto: &str) -> Vec<u8> {
    texto
        .chars()
        .map(|letra| u8::try_from(u32::from(letra)).expect("latin1"))
        .collect()
}

/// Una firma hecha sin pasar por el crate, con una llave en PKCS#8. En base64.
pub fn firma_sha1(llave: &[u8], datos: &[u8]) -> String {
    let llave = rsa::PrivateKey::from_pkcs8_der(llave).expect("llave");
    STANDARD.encode(SigningKey::<Sha1>::new(llave).sign(datos).to_vec())
}

/// Lo que hay entre dos textos, la primera vez.
pub fn entre<'a>(xml: &'a str, desde: &str, hasta: &str) -> &'a str {
    let (_, resto) = xml
        .split_once(desde)
        .unwrap_or_else(|| panic!("falta {desde}"));
    resto
        .split_once(hasta)
        .unwrap_or_else(|| panic!("falta {hasta}"))
        .0
}
