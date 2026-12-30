#![allow(clippy::unwrap_used)]

use std::cell::Cell;

use super::*;

type Falla = fn() -> Result<(), ErrorAlmacen>;

thread_local! {
    /// Qué pasa al llegar a un paso. Cada prueba corre en su hilo.
    static CORTE: Cell<Option<(Paso, Falla)>> = const { Cell::new(None) };
}

pub(crate) fn en_el_paso(paso: Paso) -> Result<(), ErrorAlmacen> {
    match CORTE.get() {
        Some((donde, falla)) if donde == paso => falla(),
        _ => Ok(()),
    }
}

/// Hace `tarea`, con esa falla cada vez que llega a ese paso.
pub(crate) fn fallando<T>(paso: Paso, falla: Falla, tarea: impl FnOnce() -> T) -> T {
    CORTE.set(Some((paso, falla)));
    let hecho = tarea();
    CORTE.set(None);
    hecho
}

const PROPIO: Propio = Propio {
    inodo: 88,
    creado: Some(1_798_170_051_086_669_342),
};

fn ejemplo() -> Testigo {
    Testigo {
        propio: PROPIO,
        numero: [1; 16],
        marca: [2; 16],
        prepara: Some([3; 16]),
        envio: false,
        archivo: 77,
        equipo: Some([4; 32]),
        folios: vec![
            UltimoFolio {
                rut: "76123456-0".into(),
                tipo: Tipo::Factura,
                folio: 12,
            },
            UltimoFolio {
                rut: "76123456-0".into(),
                tipo: Tipo::Boleta,
                folio: 4_000_000_000,
            },
        ],
    }
}

#[test]
fn se_lee_lo_que_se_escribe_y_cualquier_cambio_se_nota() {
    let sin_nada = Testigo {
        propio: Propio {
            creado: None,
            ..PROPIO
        },
        prepara: None,
        equipo: None,
        folios: vec![],
        ..ejemplo()
    };
    let de_envio = Testigo {
        envio: true,
        ..ejemplo()
    };
    for testigo in [ejemplo(), sin_nada, de_envio] {
        let texto = redactar(&testigo);
        assert_eq!(entender(&texto), Some(testigo));
        for i in 0..texto.len() {
            assert_eq!(entender(&texto[..i]), None, "cortado en {i}");
            let mut bytes = texto.clone().into_bytes();
            bytes[i] ^= 1;
            let cambiado = String::from_utf8(bytes).unwrap();
            assert_eq!(entender(&cambiado), None, "byte {i}");
        }
        assert_eq!(entender(&(texto + "\n")), None);
    }
}

fn ultimo(tipo: Tipo, folio: u32) -> UltimoFolio {
    UltimoFolio {
        rut: "76123456-0".into(),
        tipo,
        folio,
    }
}

const AQUI: Aqui = Aqui {
    propio: PROPIO,
    archivo: 77,
    equipo: Some([4; 32]),
};

/// La tabla «Al abrir» del contrato, fila por fila.
#[test]
fn la_tabla_del_contrato() {
    use Motivo::{BaseVieja, OtroArchivo, OtroEquipo};
    use Situacion::{Pausa, PorTerminar, Sigue};
    use Tipo::{Boleta, Factura};
    let (a, b, otra) = ([2; 16], [3; 16], [9; 16]);
    // Se está emitiendo la factura 12.
    let con_ella = vec![ultimo(Factura, 12), ultimo(Boleta, 5)];
    let sin_ella = vec![ultimo(Factura, 11), ultimo(Boleta, 5)];
    let preparando = Testigo {
        folios: con_ella.clone(),
        ..ejemplo()
    };
    let listo = Testigo {
        prepara: None,
        ..preparando.clone()
    };
    fn base(marca: Marca, folios: &[UltimoFolio]) -> Base {
        Base {
            numero: [1; 16],
            marca,
            pausa: false,
            folios: folios.to_vec(),
            en_documentos: folios.to_vec(),
        }
    }
    fn mira(testigo: &Testigo, marca: Marca, folios: &[UltimoFolio]) -> Situacion {
        comparar(testigo, &base(marca, folios), AQUI)
    }
    assert_eq!(mira(&listo, a, &con_ella), Sigue);
    assert_eq!(mira(&preparando, a, &sin_ella), Sigue);
    assert_eq!(
        mira(&preparando, b, &con_ella),
        PorTerminar { envio: false }
    );
    assert_eq!(mira(&preparando, otra, &con_ella), Pausa(BaseVieja));
    // Un envío no toma folio: no se admite ninguna diferencia.
    let enviando = Testigo {
        envio: true,
        ..preparando.clone()
    };
    assert_eq!(mira(&enviando, a, &con_ella), Sigue);
    assert_eq!(mira(&enviando, a, &sin_ella), Pausa(BaseVieja));
    assert_eq!(mira(&enviando, b, &con_ella), PorTerminar { envio: true });
    assert_eq!(mira(&enviando, b, &sin_ella), Pausa(BaseVieja));
    assert_eq!(mira(&enviando, otra, &con_ella), Pausa(BaseVieja));
    assert_eq!(mira(&listo, b, &con_ella), Pausa(BaseVieja));

    // La marca calza y los folios no.
    let vieja = Pausa(BaseVieja);
    assert_eq!(mira(&listo, a, &sin_ella), vieja);
    assert_eq!(mira(&preparando, a, &con_ella), vieja);
    assert_eq!(mira(&preparando, b, &sin_ella), vieja);
    for folios in [
        vec![ultimo(Factura, 10), ultimo(Boleta, 5)],
        vec![ultimo(Factura, 11), ultimo(Boleta, 4)],
        vec![ultimo(Factura, 11), ultimo(Boleta, 6)],
        vec![ultimo(Factura, 11)],
        vec![ultimo(Boleta, 5)],
        vec![ultimo(Factura, 11), ultimo(Tipo::NotaCredito, 1)],
        vec![
            ultimo(Factura, 11),
            ultimo(Boleta, 5),
            ultimo(Tipo::NotaCredito, 1),
        ],
        vec![],
    ] {
        for (testigo, marca) in [(&listo, a), (&preparando, a), (&preparando, b)] {
            assert_eq!(mira(testigo, marca, &folios), vieja, "{folios:?}");
        }
    }
    // El primer folio de un tipo.
    let primera = Testigo {
        folios: vec![ultimo(Factura, 1), ultimo(Boleta, 5)],
        ..preparando.clone()
    };
    assert_eq!(mira(&primera, a, &[ultimo(Boleta, 5)]), Sigue);

    for (testigo, marca, folios) in [
        (&listo, a, &con_ella),
        (&preparando, a, &sin_ella),
        (&preparando, b, &con_ella),
    ] {
        let en = |aqui| comparar(testigo, &base(marca, folios), aqui);
        assert_eq!(
            en(Aqui {
                archivo: 78,
                ..AQUI
            }),
            Pausa(OtroArchivo)
        );
        for equipo in [Some([5; 32]), None] {
            assert_eq!(en(Aqui { equipo, ..AQUI }), Pausa(OtroEquipo));
        }
        let con_propio = |inodo, creado| {
            let propio = Propio { inodo, creado };
            en(Aqui { propio, ..AQUI })
        };
        assert_eq!(con_propio(89, PROPIO.creado), Pausa(OtroArchivo));
        assert_eq!(con_propio(88, Some(1)), Pausa(OtroArchivo));
        assert_eq!(con_propio(88, None), Pausa(OtroArchivo));
        // Un disco que no da la fecha: queda el inodo.
        let sin_fecha = Testigo {
            propio: Propio {
                creado: None,
                ..PROPIO
            },
            ..testigo.clone()
        };
        let en_ese_disco = |inodo| {
            let propio = Propio {
                inodo,
                creado: None,
            };
            comparar(&sin_fecha, &base(marca, folios), Aqui { propio, ..AQUI })
        };
        assert!(!matches!(en_ese_disco(88), Pausa(_)));
        assert_eq!(en_ese_disco(89), Pausa(OtroArchivo));

        let ajena = Base {
            numero: [6; 16],
            ..base(marca, folios)
        };
        assert_eq!(comparar(testigo, &ajena, AQUI), vieja);
        let mezclada = Base {
            en_documentos: vec![ultimo(Factura, 99), ultimo(Boleta, 5)],
            ..base(marca, folios)
        };
        assert_eq!(comparar(testigo, &mezclada, AQUI), vieja);
    }
}

/// Reescribe el testigo de una base, para dejarlo como de otro lugar.
pub(crate) fn como_de_otro_equipo(ruta: &Path) {
    let Leido::Esta { testigo, .. } = leer(ruta) else {
        panic!("no hay testigo");
    };
    let equipo = Some([5; 32]);
    escribir(ruta, &Testigo { equipo, ..testigo }).unwrap();
}

/// Lo que dice el testigo, en corto: si es el de este archivo y si está preparando.
pub(crate) fn mirar_testigo(ruta: &Path) -> Option<(bool, bool, Vec<u32>)> {
    let Leido::Esta { testigo, propio } = leer(ruta) else {
        return None;
    };
    let folios = testigo.folios.iter().map(|u| u.folio).collect();
    let suyo = testigo.archivo == inodo(ruta).unwrap() && testigo.propio == propio;
    Some((suyo, testigo.prepara.is_some(), folios))
}

/// Para el modelo: el testigo tal como está, sin saber en qué archivo quedó cada uno.
#[derive(Clone, PartialEq)]
pub(crate) struct Foto {
    testigo: Testigo,
    /// Si dice bien qué archivo es la base, y cuál es él.
    de_la_base: bool,
    propio: bool,
}

pub(crate) fn sacar_foto(ruta: &Path) -> Option<Foto> {
    let Leido::Esta { testigo, propio } = leer(ruta) else {
        return None;
    };
    Some(Foto {
        de_la_base: testigo.archivo == inodo(ruta).unwrap(),
        propio: testigo.propio == propio,
        testigo,
    })
}

/// Lo deja como en la foto. La base puede ser hoy otro archivo.
pub(crate) fn poner_foto(ruta: &Path, foto: &Foto) {
    let archivo = inodo(ruta).unwrap() + u64::from(!foto.de_la_base);
    let testigo = Testigo {
        archivo,
        ..foto.testigo.clone()
    };
    escribir(ruta, &testigo).unwrap();
    if !foto.propio {
        let Leido::Esta { mut testigo, .. } = leer(ruta) else {
            panic!("no hay testigo");
        };
        testigo.propio.inodo += 1;
        fs::write(carpeta(ruta).join("testigo"), redactar(&testigo)).unwrap();
    }
}

impl Foto {
    /// Copiada encima de `actual`: es la misma solo si nadie la había cambiado.
    pub(crate) fn encima_de(&self, actual: &Foto) -> Foto {
        let igual = |foto: &Foto| {
            let testigo = &foto.testigo;
            (testigo.marca, testigo.prepara, testigo.folios.clone())
        };
        Foto {
            propio: self.propio && actual.propio && igual(self) == igual(actual),
            de_la_base: self.de_la_base && actual.de_la_base,
            ..self.clone()
        }
    }

    /// Todo lo que decide qué pasa después, con las marcas en orden de aparición.
    pub(crate) fn resumen(&self, marca: &mut impl FnMut(Marca) -> usize) -> String {
        let testigo = &self.testigo;
        let folios: Vec<_> = testigo.folios.iter().map(|u| (u.tipo, u.folio)).collect();
        let (vigente, prepara) = (marca(testigo.marca), testigo.prepara.map(&mut *marca));
        let (base, propio) = (self.de_la_base, self.propio);
        format!("{vigente} {prepara:?} {base} {propio} {folios:?}")
    }
}
