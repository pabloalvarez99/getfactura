//! Leer una planilla: contrato de la tanda B, sección 2, y las pruebas 2, 3, 4, 5 y 10.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use getfactura_domain::planilla::{BORRADORES, BYTES, FILAS, Lectura, leer_planilla};
use getfactura_domain::{leer_decimal, perfil};
use time::macros::date;

const TITULOS: &str = "documento;rut;fecha;descripcion;cantidad;exento;notas;precio";

fn leer(texto: &str) -> Lectura {
    leer_bytes(texto.as_bytes())
}

fn leer_bytes(bytes: &[u8]) -> Lectura {
    leer_planilla(perfil("CL").unwrap(), bytes)
}

fn buena(texto: &str) -> Lectura {
    let lectura = leer(texto);
    assert_eq!(lectura.errores, [], "{texto}");
    assert!(!lectura.documentos.is_empty());
    lectura
}

/// Fila, columna y si el mensaje trae `pista`, del único error.
#[track_caller]
fn un_error(texto: &str, fila: Option<u32>, columna: Option<&str>, pista: &str) {
    let lectura = leer(texto);
    let [error] = &lectura.errores[..] else {
        panic!("{:?} en {texto}", lectura.errores);
    };
    assert_eq!(
        (error.fila, error.columna.as_deref()),
        (fila, columna),
        "{error:?}"
    );
    assert!(error.mensaje.contains(pista), "{error:?}");
}

/// Una planilla con esa celda, y nada más raro.
fn con(columna: &str, valor: &str) -> String {
    let valores = TITULOS.split(';').map(|titulo| match titulo {
        _ if titulo == columna => valor,
        "documento" => "A-1",
        "rut" => "76123456-0",
        "descripcion" => "Pan",
        "precio" => "1500",
        _ => "",
    });
    format!("{TITULOS}\n{}\n", valores.collect::<Vec<_>>().join(";"))
}

#[test]
fn una_planilla_completa() {
    let texto = "Precio;NOTAS;Descripción;cantidad;exento;Fecha;RUT;Documento;\r\n\
         $ 1.500;Para el lunes;\"Pan \"\"amasado\"\"; grande\";2,5;;24-12-2026;76.123.456-0; 12 ;\r\n\
         300;;=1+1;;SÍ;;;12;\r\n\
         ;;;;;;;;\r\n\
         0;\"uno\r\ndos\";Ñandú;1;no;;77654321-7;13;\r\n";
    let lectura = buena(texto);
    assert_eq!((lectura.filas, lectura.documentos.len()), (3, 2));
    let uno = &lectura.documentos[0];
    assert_eq!((uno.nombre.as_str(), uno.desde, uno.hasta), ("12", 2, 3));
    assert_eq!((uno.rut.as_str(), uno.fila_rut), ("76123456-0", 2));
    assert_eq!(uno.fila_fecha, Some(2));
    assert_eq!(uno.fecha, Some(date!(2026 - 12 - 24)));
    assert_eq!(uno.notas, "Para el lunes");
    let items: Vec<_> = uno
        .items
        .iter()
        .map(|i| {
            let (cantidad, precio) = (i.cantidad.to_string(), i.precio_unitario.to_string());
            (
                i.descripcion.as_str(),
                cantidad,
                precio,
                i.impuesto.as_str(),
            )
        })
        .collect();
    assert_eq!(
        items,
        [
            (
                "Pan \"amasado\"; grande",
                "2.5".into(),
                "1500".into(),
                "iva"
            ),
            ("=1+1", "1".into(), "300".into(), "exento"),
        ]
    );
    let dos = &lectura.documentos[1];
    // La fila vacía cuenta para el número, y la de dos renglones es una sola.
    assert_eq!((dos.desde, dos.hasta, dos.fecha), (5, 5, None));
    assert_eq!(dos.notas, "uno\ndos");
}

/// Con BOM, con cada separador y con cada final de línea, da lo mismo.
#[test]
fn separadores_finales_y_bom() {
    let base = "documento;rut;descripcion;precio\n1;76123456-0;\"Pan; rico, bueno\";1500\n";
    let espera = buena(base);
    for separador in [';', ',', '\t'] {
        let otro = format!(
            "documento{0}rut{0}descripcion{0}precio\n1{0}76123456-0{0}\"Pan; rico, bueno\"{0}1500\n",
            separador
        );
        for texto in [
            otro.clone(),
            format!("\u{FEFF}{otro}"),
            format!("\u{FEFF}\"documento\"{}", &otro["documento".len()..]),
            otro.replace('\n', "\r\n"),
            otro.trim_end().to_string(),
        ] {
            let lectura = leer(&texto);
            assert_eq!(lectura, espera);
        }
    }
    assert_eq!(espera.filas, 1);
}

#[test]
fn numeros_que_valen() {
    for (texto, valor) in [
        ("1500", "1500"),
        ("0", "0"),
        ("1.500", "1500"),
        ("1.234.567", "1234567"),
        ("12.345", "12345"),
        ("1,5", "1.5"),
        ("1.500,25", "1500.25"),
        ("0,500", "0.5"),
        ("0,1234", "0.1234"),
        ("1,2550", "1.255"),
        ("1500,25", "1500.25"),
        ("$1500", "1500"),
        (" $ 1.500 ", "1500"),
        ("$\u{A0}1.500", "1500"),
        ("\u{200E}1500", "1500"),
    ] {
        let lectura = buena(&con("precio", texto));
        let precio = lectura.documentos[0].items[0].precio_unitario;
        assert_eq!(precio, leer_decimal(valor).unwrap(), "{texto}");
    }
}

#[test]
fn numeros_que_no() {
    for texto in [
        "1.5",
        "1,500.00",
        "0.500",
        "00.500",
        "1,23E+13",
        "1E5",
        "1,500",
        "12,345",
        "1.500,250",
        "1500,250",
        "1.50",
        "1.5000",
        "12.34.567",
        "1234.567",
        ".500",
        "1.",
        "1,",
        ",5",
        "1,5,5",
        "1.500.",
        "-1500",
        "+1500",
        "(1500)",
        "1 500",
        "1'500",
        "1500 $",
        "$$1500",
        "$",
        "$-5",
        "0150",
        "01,5",
        "00",
        "uno",
        "1500.-",
        "1500 pesos",
        "１５００",
        "1\u{A0}500",
        "NaN",
        "inf",
        "1,23456",
        "10000000000",
        "99999999999999999999999999999999999999",
        "1/2",
        "50%",
        "=1500",
    ] {
        un_error(&con("precio", texto), Some(2), Some("precio"), "");
    }
    un_error(
        &con("precio", "1,500"),
        Some(2),
        Some("precio"),
        "escribe 1,5000",
    );
    un_error(
        &con("precio", "1.500,250"),
        Some(2),
        Some("precio"),
        "escribe 1500,2500",
    );
    un_error(
        &con("precio", "1.5"),
        Some(2),
        Some("precio"),
        "escribe 1500 o 1,5",
    );
    un_error(&con("precio", ""), Some(2), Some("precio"), "falta");
    un_error(
        &con("cantidad", "0"),
        Some(2),
        Some("cantidad"),
        "mayor que cero",
    );
    un_error(
        &con("cantidad", "1,500"),
        Some(2),
        Some("cantidad"),
        "escribe 1,5000",
    );
}

/// Todo lo que se puede escribir con estas letras, hasta seis: o vale lo que dice la regla, o error.
#[test]
fn cada_numero_corto() {
    let letras = ['0', '1', '5', '.', ','];
    let mut textos = vec![String::new()];
    for _ in 0..6 {
        let mas: Vec<String> = textos
            .iter()
            .filter(|t| t.len() + 1 > textos.last().map_or(0, String::len))
            .flat_map(|t| letras.map(|c| format!("{t}{c}")))
            .collect();
        textos.extend(mas);
    }
    textos.sort();
    textos.dedup();
    let mut valen = 0;
    // De a muchos, con un documento cada cien.
    let buenos: Vec<&String> = textos.iter().filter(|t| !t.is_empty()).collect();
    for grupo in buenos.chunks(4000) {
        let mut planilla = String::from("documento;rut;descripcion;precio\n");
        for (i, texto) in grupo.iter().enumerate() {
            planilla += &format!("{};76123456-0;Pan;{texto}\n", i / 100);
        }
        let lectura = leer(&planilla);
        let malas: Vec<u32> = lectura.errores.iter().map(|e| e.fila.unwrap()).collect();
        let mut leidos = lectura.documentos.iter().flat_map(|d| &d.items);
        for (fila, texto) in (2..).zip(grupo) {
            let espera = segun_la_regla(texto);
            assert_eq!(malas.contains(&fila), espera.is_none(), "{texto}");
            if let Some(espera) = espera {
                valen += 1;
                let item = leidos.next().unwrap();
                assert_eq!(
                    item.precio_unitario,
                    leer_decimal(&espera).unwrap(),
                    "{texto}"
                );
            }
        }
    }
    assert!(
        textos.len() > 19_000 && valen > 1000,
        "{} {valen}",
        textos.len()
    );
}

/// La regla, escrita de otra forma: con un punto cada tres desde el final y la coma al último.
fn segun_la_regla(texto: &str) -> Option<String> {
    let (entero, decimales) = match texto.matches(',').count() {
        0 => (texto, ""),
        1 => texto.split_once(',').filter(|(_, d)| !d.is_empty())?,
        _ => return None,
    };
    let limpio = entero.replace('.', "");
    let n: u64 = limpio.parse().ok()?;
    let con_puntos = {
        let mut al_reves = String::new();
        for (i, c) in n.to_string().chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                al_reves.push('.');
            }
            al_reves.push(c);
        }
        al_reves.chars().rev().collect::<String>()
    };
    if entero != n.to_string() && entero != con_puntos {
        return None;
    }
    if decimales.contains('.') || decimales.len() > 4 || decimales.len() == 3 && n != 0 {
        return None;
    }
    let decimales = if decimales.is_empty() { "0" } else { decimales };
    Some(format!("{n}.{decimales}"))
}

#[test]
fn fechas() {
    for (texto, fecha) in [
        ("2026-12-24", date!(2026 - 12 - 24)),
        ("24-12-2026", date!(2026 - 12 - 24)),
        ("24/12/2026", date!(2026 - 12 - 24)),
        ("05/03/2026", date!(2026 - 03 - 05)),
        ("5-3-2026", date!(2026 - 03 - 05)),
        ("29/02/2028", date!(2028 - 02 - 29)),
    ] {
        let lectura = buena(&con("fecha", texto));
        assert_eq!(lectura.documentos[0].fecha, Some(fecha), "{texto}");
    }
    for texto in [
        "12/24/2026",
        "24-12-26",
        "24/12/26",
        "2026/12/24",
        "2026-1-5",
        "2026-13-01",
        "31-02-2026",
        "29/02/2026",
        "24-12/2026",
        "24.12.2026",
        "24 dic 2026",
        "46380",
        "24-12-2026 10:00",
        "+5-3-2026",
        "005-3-2026",
        "0-1-2026",
        "24--2026",
        "24-12-20261",
        "hoy",
        "2026-12",
    ] {
        un_error(&con("fecha", texto), Some(2), Some("fecha"), "24-12-2026");
    }
}

#[test]
fn exento() {
    for (texto, impuesto) in [
        ("sí", "exento"),
        ("SI", "exento"),
        ("no", "iva"),
        ("", "iva"),
    ] {
        let lectura = buena(&con("exento", texto));
        assert_eq!(lectura.documentos[0].items[0].impuesto, impuesto, "{texto}");
    }
    for texto in ["x", "s", "1", "exento", "verdadero"] {
        un_error(&con("exento", texto), Some(2), Some("exento"), "sí o no");
    }
}

#[test]
fn juntar_filas() {
    let planilla = |filas: &[&str]| {
        format!(
            "documento;rut;fecha;notas;descripcion;precio\n{}\n",
            filas.join("\n")
        )
    };
    let lectura = buena(&planilla(&[
        "1;;;;Pan;100",
        "1;76123456-0;;;Queso;200",
        "1;76.123.456-0;24-12-2026;Hola;Vino;300",
        "1;;2026-12-24;;Sal;400",
        "2;76123456-0;;;Pan;100",
    ]));
    let uno = &lectura.documentos[0];
    assert_eq!(
        (uno.items.len(), uno.fila_rut, uno.notas.as_str()),
        (4, 3, "Hola")
    );
    assert_eq!(uno.fecha, Some(date!(2026 - 12 - 24)));

    let error = |filas: &[&str], fila, columna, pista| {
        un_error(&planilla(filas), Some(fila), Some(columna), pista);
    };
    let (a, b) = ("1;76123456-0;;;Pan;100", "2;76123456-0;;;Pan;100");
    error(&[a, b, a, a], 4, "documento", "fila 2");
    error(&[a, "01;76123456-0;;;Pan;100"], 3, "documento", "fila 2");
    error(
        &["a;76123456-0;;;Pan;1", "A;76123456-0;;;Pan;1"],
        3,
        "documento",
        "fila 2",
    );
    error(&["1,23E+13;76123456-0;;;Pan;1"], 2, "documento", "E+");
    error(&[";76123456-0;;;Pan;1"], 2, "documento", "falta");
    error(&[a, "1;77654321-7;;;Pan;1"], 3, "rut", "fila 2");
    error(&["3;;;;Pan;1"], 2, "rut", "falta");
    error(&["3;76123456-1;;;Pan;1"], 2, "rut", "no es válido");
    error(
        &["3;76123456-0;1-1-2026;;Pan;1", "3;;2-1-2026;;Pan;1"],
        3,
        "fecha",
        "fila 2",
    );
    error(
        &["3;76123456-0;;a;Pan;1", "3;;;b;Pan;1"],
        3,
        "notas",
        "fila 2",
    );
    error(&["3;76123456-0;;;;1"], 2, "descripcion", "falta");
    let muchos = vec!["1;76123456-0;;;Pan;1"; 101];
    error(&muchos, 102, "documento", "100 ítems");
}

/// Dos nombres que se ven iguales, o casi, pueden ser el mismo escrito dos veces.
#[test]
fn nombres_casi_iguales() {
    let con_nombres = |uno: &str, dos: &str| {
        let fila = "76123456-0;Pan;1";
        leer(&format!(
            "documento;rut;descripcion;precio\n{uno};{fila}\n{dos};{fila}\n"
        ))
    };
    for (uno, dos) in [
        ("Ana", "ANA"),
        ("CAFÉ", "café"),
        ("7", "007"),
        ("0", "00"),
        ("F-01", "F-1"),
        ("1-11", "1\u{2013}11"),
        ("1-11", "01 - 011"),
        ("1-11", "1--11"),
        ("2026-1", "2026-01"),
        ("A 1", "A\u{A0}1"),
        ("A 1", "A  1"),
        ("A 1", "A\u{2009}1"),
        ("A 1", "A1"),
        ("A-1", "A\u{2013}1"),
        ("A-1", "A\u{2011}1"),
        ("A-1", "A\u{2212}1"),
        ("A-1", "A1"),
        ("A - 1", "a\u{2014}01"),
        ("Café", "Cafe\u{301}"),
        ("Ñandú", "N\u{303}andu\u{301}"),
        ("PINGÜINO", "pingu\u{308}ino"),
        ("A1", "A\u{200D}1"),
    ] {
        for (uno, dos) in [(uno, dos), (dos, uno)] {
            let lectura = con_nombres(uno, dos);
            let [error] = &lectura.errores[..] else {
                panic!("{uno:?} {dos:?}: {:?}", lectura.errores);
            };
            let dicho = error.to_string();
            assert!(
                dicho.starts_with("Fila 3, documento: es casi igual"),
                "{dicho}"
            );
            assert!(
                dicho.contains("fila 2") && lectura.avisos.is_empty(),
                "{dicho}"
            );
        }
    }
    for (uno, dos) in [("Café", "Cafe"), ("JOSÉ-1", "jose 01"), ("Peña", "Pena")] {
        for (uno, dos) in [(uno, dos), (dos, uno)] {
            let lectura = con_nombres(uno, dos);
            assert_eq!(lectura.errores, [], "{uno} {dos}");
            assert_eq!(lectura.documentos.len(), 2);
            let [aviso] = &lectura.avisos[..] else {
                panic!("{uno} {dos}: {:?}", lectura.avisos);
            };
            let dicho = aviso.to_string();
            assert!(dicho.starts_with("Fila 3, documento: "), "{dicho}");
            assert!(
                dicho.contains("fila 2") && dicho.contains("tilde"),
                "{dicho}"
            );
        }
    }
    for (uno, dos) in [
        ("1", "10"),
        ("10", "100"),
        ("105", "1005"),
        ("A1", "A2"),
        ("A0", "A"),
        ("A/1", "A1"),
        ("10-1", "1-01"),
        ("1-11", "11-1"),
        ("1-11", "111"),
        ("2026-1-12", "2026-11-2"),
        ("1 - 11", "11 – 1"),
    ] {
        let lectura = con_nombres(uno, dos);
        assert!(
            lectura.errores.is_empty() && lectura.avisos.is_empty(),
            "{uno} {dos}"
        );
    }
}

#[test]
fn varios_errores_a_la_vez_y_en_orden() {
    let lectura =
        leer("documento;rut;descripcion;precio;cantidad\n1;malo;;1.5;0\n2;76123456-0;Pan;x;1\n");
    let donde: Vec<_> = lectura
        .errores
        .iter()
        .map(|e| (e.fila.unwrap(), e.columna.as_deref().unwrap()))
        .collect();
    let dicho = lectura.errores[2].to_string();
    assert_eq!(dicho, "Fila 2, precio: escribe 1500 o 1,5.");
    assert_eq!(
        donde,
        [
            (2, "rut"),
            (2, "descripcion"),
            (2, "precio"),
            (2, "cantidad"),
            (3, "precio")
        ]
    );
}

#[test]
fn errores_de_excel() {
    for texto in [
        "#N/A",
        "#N/D",
        "#¡REF!",
        "#REF!",
        "#VALOR!",
        "#¡VALOR!",
        "#VALUE!",
        "#¡DIV/0!",
        "#DIV/0!",
        "#¿NOMBRE?",
        "#NAME?",
        "#¡NUM!",
        "#NUM!",
        "#¡NULO!",
        "#NULL!",
        "#DERRAME!",
        "#SPILL!",
        "#CALC!",
        "########",
        "Err:502",
    ] {
        for columna in ["descripcion", "documento", "notas", "precio", "cantidad"] {
            un_error(
                &con(columna, texto),
                Some(2),
                Some(columna),
                "error de la planilla",
            );
        }
    }
    buena(&con("descripcion", "#1 en ventas"));
}

#[test]
fn titulos() {
    let fila = "1;76123456-0;Pan;1500";
    un_error(
        &format!("documento;rut;descripcion\n{fila}\n"),
        Some(1),
        Some("precio"),
        "falta",
    );
    un_error("hola\n", None, None, "documento, rut");
    un_error("", None, None, "vacío");
    un_error("\n\n", None, None, "documento, rut");
    un_error(
        &format!("{}\n", "documento;rut;descripcion;precio"),
        None,
        None,
        "ninguna fila",
    );
    un_error(
        &format!("documento;rut;descripcion;precio;Precio\n{fila};1\n"),
        Some(1),
        Some("precio"),
        "dos veces",
    );
    un_error(
        &format!("documento;rut;descripcion;precio;descuento\n{fila};\n{fila};5\n"),
        Some(3),
        Some("descuento"),
        "documento, rut",
    );
    un_error(
        &format!("documento;rut;descripcion;precio;\n{fila};5\n"),
        Some(2),
        None,
        "sin título",
    );
    buena(&format!(
        "documento;rut;descripcion;precio;descuento;\n{fila};;\n"
    ));
    // Con los dos aparecen las cuatro: no se adivina.
    un_error(
        "documento,rut,descripcion,precio,x;documento;rut;descripcion;precio;x,\n",
        None,
        None,
        "separador",
    );
}

#[test]
fn comillas_y_celdas() {
    let titulos = "documento;rut;descripcion;precio";
    for (fila, pista) in [
        ("1;76123456-0;\"Pan;1500", "sin cerrar"),
        ("1;76123456-0;\"Pan\" rico;1500", "después de cerrar"),
        ("1;76123456-0;Pan \"rico\";1500", "comilla suelta"),
    ] {
        un_error(
            &format!("{titulos}\n{fila}\n"),
            Some(2),
            Some("descripcion"),
            pista,
        );
    }
    un_error(
        &format!("{titulos}\n1;76123456-0;Pan\n"),
        Some(2),
        None,
        "4",
    );
    un_error(
        &format!("{titulos}\n1;76123456-0;Pan;1;500\n"),
        Some(2),
        None,
        "última columna",
    );
    let lectura = leer(&format!("{titulos};notas\n1;76123456-0;\"a\nb\";1;\n"));
    assert_eq!(lectura.errores[0].columna.as_deref(), Some("descripcion"));
    // Dos comillas sueltas: queda una nota rara, y se avisa.
    let lectura = buena(&format!("{titulos};notas\n1;76123456-0;Pan;1;\"a;b\nc\"\n"));
    assert_eq!(lectura.avisos[0].fila, Some(2));
    assert_eq!(lectura.avisos[0].columna.as_deref(), Some("notas"));
}

#[test]
fn otra_codificacion() {
    let latin1 = b"documento;rut;descripci\xF3n;precio\n1;76123456-0;Pan;1\n";
    for bytes in [&latin1[..], b"\xFF\xFEd\0o\0c\0", b"\x89PNG\r\n\x1a\n\0\0"] {
        let errores = leer_bytes(bytes).errores;
        assert_eq!(errores.len(), 1);
        assert!(errores[0].fila.is_none() && errores[0].mensaje.contains("CSV UTF-8"));
    }
}

const BUENA: &str = "documento;rut;fecha;descripcion;cantidad;exento;notas;precio\n\
    A-1;76123456-0;24-12-2026;Pan amasado;2,5;no;Para el lunes;1.500\n\
    A-1;;;\"Queso; de cabra\";1;sí;;12345\n\
    A-2;77654321-7;5/3/2026;Vino \u{F1}and\u{FA};10;;Otra;0,500\n";

/// Prueba 4: cada letra de cada título, cambiada, quitada o doble.
#[test]
fn un_titulo_con_una_letra_cambiada() {
    let (titulos, filas) = BUENA.split_once('\n').unwrap();
    let espera = buena(BUENA);
    let mut errores = 0;
    for i in 0..titulos.len() {
        if titulos.as_bytes()[i] == b';' {
            continue;
        }
        let (antes, desde) = titulos.split_at(i);
        for otro in ["", "x", " ", "e", "a", &titulos[i..=i].repeat(2)] {
            let cambiado = format!("{antes}{otro}{}", &desde[1..]);
            let lectura = leer(&format!("{cambiado}\n{filas}"));
            if lectura.errores.is_empty() {
                assert_eq!(cambiado, titulos);
                assert_eq!(lectura, espera);
            } else {
                errores += 1;
            }
        }
    }
    assert!(errores > 250, "{errores}");
}

/// La misma, con otro separador: entre comillas lo que lo lleva adentro.
fn buena_con(separador: char) -> String {
    let celdas = |linea: &str| {
        let linea = linea.replace("\"Queso; de cabra\"", "Queso| de cabra");
        let celdas = linea.split(';').map(|celda| {
            // Un tabulador no se admite dentro de un ítem.
            let adentro = if separador == '\t' { ';' } else { separador };
            let comillas = celda.contains(['|', separador]);
            let celda = celda.replace('|', &adentro.to_string());
            if comillas {
                format!("\"{celda}\"")
            } else {
                celda
            }
        });
        celdas.collect::<Vec<_>>().join(&separador.to_string()) + "\n"
    };
    BUENA.lines().map(celdas).collect()
}

/// Prueba 5: en cada lugar del archivo, una comilla o un separador de más o de menos.
#[test]
fn algo_suelto_en_cualquier_parte() {
    assert_eq!(buena_con(';'), BUENA);
    for separador in [';', ',', '\t'] {
        let texto = buena_con(separador);
        let espera = buena(&texto);
        let mut adentro = false;
        for i in (0..=texto.len()).filter(|i| texto.is_char_boundary(*i)) {
            let (antes, despues) = texto.split_at(i);
            let que = despues.chars().next();
            let lectura = leer(&format!("{antes}\"{despues}"));
            assert!(!lectura.errores.is_empty(), "comilla en {i}");

            // Entre comillas es parte del texto, y se ve al revisar: el monto no cambia.
            let lectura = leer(&format!("{antes}{separador}{despues}"));
            if lectura.errores.is_empty() && lectura != espera {
                assert!(adentro, "{separador:?} en {i}");
                assert_eq!(montos(&lectura), montos(&espera), "{separador:?} en {i}");
            }
            if que == Some('"') || que == Some(separador) && !adentro {
                let lectura = leer(&format!("{antes}{}", &despues[1..]));
                assert!(!lectura.errores.is_empty(), "falta {que:?} en {i}");
            }
            adentro ^= que == Some('"');
        }
    }
}

fn montos(lectura: &Lectura) -> Vec<String> {
    let items = lectura.documentos.iter().flat_map(|d| &d.items);
    items
        .map(|i| format!("{} {}", i.cantidad, i.precio_unitario))
        .collect()
}

/// Un azar que se repite con la misma semilla.
struct Azar(u64);

impl Azar {
    fn hasta(&mut self, tope: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % tope as u64) as usize
    }
}

/// Prueba 10, y todo lo que se arma con pedazos de una planilla: nunca se cae ni se cuelga, y lo
/// que se acepta cumple los límites.
#[test]
fn entradas_al_azar() {
    let semilla =
        std::env::var("GETFACTURA_SEMILLA").map_or(20_261_225, |texto| texto.parse().unwrap());
    let mut azar = Azar(semilla);
    let pedazos = [
        ";",
        ";",
        ",",
        "\t",
        "\"",
        "\"\"",
        "\n",
        "\n",
        "\r\n",
        "\r",
        " ",
        "1",
        "A-1",
        "76123456-0",
        "Pan",
        "1.500",
        "1,5",
        "24-12-2026",
        "sí",
        "$",
        "#N/A",
        "\0",
        "\u{FEFF}",
        "ñ",
        "documento",
        "1;76123456-0;Pan;1500\n",
        "2;76123456-0;Pan;1500\n",
        "\u{200D}",
        "\u{1F600}",
    ];
    let mut buenas = 0;
    for _ in 0..20_000 {
        let mut texto = String::from("documento;rut;descripcion;precio\n");
        for _ in 0..azar.hasta(12) {
            texto += pedazos[azar.hasta(pedazos.len())];
        }
        let lectura = leer(&texto);
        if lectura.errores.is_empty() {
            buenas += 1;
            assert!(
                lectura
                    .documentos
                    .iter()
                    .all(|d| !d.items.is_empty() && !d.rut.is_empty())
            );
            let items: usize = lectura.documentos.iter().map(|d| d.items.len()).sum();
            assert_eq!(items, lectura.filas, "{texto:?}");
        }
        let mut bytes = texto.into_bytes();
        let lugar = azar.hasta(bytes.len());
        bytes[lugar] = azar.hasta(256) as u8;
        leer_bytes(&bytes);
    }
    assert!(buenas > 200, "{buenas}");
}

/// Lo que trabajó este hilo: en Linux no cuenta mientras espera su turno. En otros, el reloj.
fn trabajado(inicio: Instant) -> Duration {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|texto| texto.split(' ').next()?.parse().ok())
        .map_or_else(|| inicio.elapsed(), Duration::from_nanos)
}

/// Con cuatro veces más texto trabaja unas cuatro veces más; si el lector se vuelve lento de
/// verdad, dieciséis. Se comparan dos medidas de aquí mismo, y no segundos: así no importa la carga
/// del equipo. Parte de a poco para que un lector malo se note sin esperar el archivo entero.
#[test]
fn enormes() {
    let titulos = "documento;rut;descripcion;precio\n";
    let casos = [
        ("", "\""),
        (titulos, "\""),
        (titulos, "\"\";"),
        (titulos, ";"),
        (titulos, "\n"),
        (titulos, ";\n"),
        (titulos, "a"),
        (titulos, "\"a\"b\n"),
        (titulos, "1;1;1;1\n"),
        (titulos, "\0"),
        ("", ";"),
        ("", "\t,;"),
    ];
    let revisar = |(inicio, pedazo): (&str, &str)| {
        let de_largo = |largo: usize| {
            let veces = (largo - inicio.len()) / pedazo.len();
            format!("{inicio}{}", pedazo.repeat(veces))
        };
        let demora = |texto: &str| {
            let inicio = Instant::now();
            let antes = trabajado(inicio);
            assert!(!leer(texto).errores.is_empty(), "{pedazo:?}");
            trabajado(inicio).saturating_sub(antes)
        };
        for parte in [16, 4, 1] {
            let (corto, largo) = (de_largo(BYTES / parte / 4), de_largo(BYTES / parte));
            let (mut poco, mut mucho) = (Duration::MAX, Duration::MAX);
            // La mejor de varias: otro programa puede atravesarse en una.
            let crece_bien = (0..5).any(|_| {
                poco = poco.min(demora(&corto));
                mucho = mucho.min(demora(&largo));
                mucho < Duration::from_millis(50) || mucho < poco * 8
            });
            assert!(
                crece_bien,
                "{pedazo:?}: {poco:?} y, con cuatro veces más, {mucho:?}"
            );
        }
    };
    std::thread::scope(|hilos| {
        for parte in casos.chunks(3) {
            hilos.spawn(|| parte.iter().copied().for_each(revisar));
        }
    });
    un_error(&"a".repeat(BYTES + 1), None, None, "2 MB");
}

#[test]
fn justo_en_los_limites() {
    let titulos = "documento;rut;descripcion;precio\n";
    let filas = |cuantas: usize, por_documento: usize| {
        let filas = (0..cuantas).map(|i| format!("{};76123456-0;Pan;1500\n", i / por_documento));
        format!("{titulos}{}", filas.collect::<String>())
    };
    let lectura = buena(&filas(FILAS, 10));
    assert_eq!(
        (lectura.filas, lectura.documentos.len()),
        (FILAS, BORRADORES)
    );
    un_error(&filas(FILAS + 1, 50), None, None, "5.000 filas");
    un_error(&filas(BORRADORES + 1, 1), None, None, "500 borradores");
}

/// Prueba 2: la misma hoja, con montos, fechas y decimales de Chile, guardada por LibreOffice
/// 26.8 con cada separador. De Excel no hay ninguna todavía.
#[test]
fn guardadas_por_libreoffice() {
    let todas = [
        include_str!("planillas/libreoffice-punto-y-coma.csv"),
        include_str!("planillas/libreoffice-coma.csv"),
        include_str!("planillas/libreoffice-tabulador.csv"),
    ];
    for texto in todas {
        let lectura = buena(texto);
        assert_eq!(lectura.filas, 3);
        let [uno, dos] = &lectura.documentos[..] else {
            panic!("{lectura:?}");
        };
        assert_eq!(uno.items[0].descripcion, "Piñón \"rico\", 3 kg; bolsa");
        assert_eq!(uno.items[1].descripcion, "=no es fórmula");
        assert_eq!(uno.notas, "Entregar\nel lunes, temprano; gracias");
        assert_eq!(uno.fecha, Some(date!(2026 - 12 - 24)));
        assert_eq!((dos.nombre.as_str(), dos.desde), ("12", 5));
        assert_eq!(dos.fecha, Some(date!(2026 - 03 - 05)));
        assert_eq!(montos(&lectura), ["2.50 1500", "1 1234567", "10 0.50"]);
    }
}
