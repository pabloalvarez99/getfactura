#![allow(dead_code)] // cada archivo de pruebas usa solo una parte

use getfactura_domain::*;
use rust_decimal::Decimal;

pub fn d(texto: &str) -> Decimal {
    leer_decimal(texto).expect("decimal de prueba")
}

pub fn cl() -> &'static Perfil {
    perfil("CL").expect("perfil CL")
}

/// País inventado: otra moneda, 2 decimales y dos tasas.
pub fn inventado() -> Perfil {
    const IMPUESTOS: &[ReglaImpuesto] = &[
        ReglaImpuesto {
            codigo: "general",
            nombre: "General 10 %",
            tasa: Some(Decimal::TEN),
        },
        ReglaImpuesto {
            codigo: "reducido",
            nombre: "Reducido 5,5 %",
            tasa: Some(Decimal::from_parts(55, 0, 0, false, 1)),
        },
        ReglaImpuesto {
            codigo: "libre",
            nombre: "Libre",
            tasa: None,
        },
    ];
    Perfil {
        pais: "XX",
        nombres: Nombres {
            identificador: "la clave fiscal",
            nombre: "el título",
            actividad: "la rama",
            localidad: "el distrito",
        },
        moneda: Moneda {
            codigo: "XTS",
            decimales: 2,
        },
        impuestos: IMPUESTOS,
        validar_identificador: |texto| Ok(texto.to_lowercase()),
    }
}

pub fn item(cantidad: &str, precio: &str, descuento: Option<Descuento>, impuesto: &str) -> Item {
    Item {
        descripcion: "Producto".to_string(),
        cantidad: d(cantidad),
        precio_unitario: d(precio),
        descuento,
        impuesto: impuesto.to_string(),
    }
}

pub fn contenido(items: Vec<Item>) -> Contenido {
    Contenido {
        cliente_id: None,
        fecha: None,
        notas: String::new(),
        descuento_global: None,
        items,
    }
}

pub fn ficha() -> Ficha {
    Ficha {
        identificador: "11111111-1".to_string(),
        nombre: "Panadería Ejemplo SpA".to_string(),
        actividad: "Panadería".to_string(),
        direccion: "Calle Inventada 123".to_string(),
        localidad: "Ñuñoa".to_string(),
        correo: String::new(),
        telefono: String::new(),
    }
}
