//! El PDF se mira con otros programas: poppler lo dibuja y lo lee, y rxing lee el timbre.

mod comun;

use comun::programas::correr;
use comun::{casos, entre, firmado, item, latin1, pedido, texto};
use getfactura_fiscal::{Copia, ErrorFiscal, Hoja, Pedido, Tipo, pdf};
use rxing::common::HybridBinarizer;
use rxing::pdf417::PDF417Reader;
use rxing::{BinaryBitmap, Luma8Source, Reader};

const MARCA: &str = "DOCUMENTO DE PRUEBA, SIN VALIDEZ TRIBUTARIA";
const HOJAS: [Hoja; 2] = [Hoja::Carta, Hoja::Rollo80];

fn poppler(programa: &str, opciones: &[&str], pdf: &[u8]) -> Vec<u8> {
    let (bien, salida, avisos) = correr(programa, opciones, pdf);
    assert!(bien && avisos.is_empty(), "{programa}: {avisos}");
    salida
}

/// El texto de cada hoja, con los espacios seguidos como uno.
fn textos(pdf: &[u8]) -> Vec<String> {
    let todo = poppler("pdftotext", &["-raw", "-enc", "UTF-8", "-", "-"], pdf);
    let todo = String::from_utf8(todo).expect("utf-8");
    let hojas = todo.trim_end_matches('\u{C}').split('\u{C}');
    hojas.map(juntar).collect()
}

/// Las hojas que no llevan la marca en sus 36 puntos de arriba. Se mira solo esa franja,
/// así que la de fondo no cuenta.
fn sin_marca_arriba(pdf: &[u8]) -> Vec<usize> {
    let franja = "-raw -enc UTF-8 -x 0 -y 0 -W 612 -H 36";
    let mut opciones: Vec<&str> = franja.split(' ').collect();
    opciones.extend(["-", "-"]);
    let todo = texto(&poppler("pdftotext", &opciones, pdf));
    let hojas = todo.trim_end_matches('\u{C}').split('\u{C}');
    let sin = |(n, hoja): (usize, &str)| (juntar(hoja) != MARCA).then_some(n + 1);
    hojas.enumerate().filter_map(sin).collect()
}

fn juntar(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sin ningún espacio, porque un texto largo se corta en varias líneas.
fn pegado(texto: &str) -> String {
    texto.split_whitespace().collect()
}

/// La última hoja a tamaño real, con esos puntos por pulgada: ancho, alto y grises.
fn imagen(pdf: &[u8], por_pulgada: &str) -> (u32, u32, Vec<u8>) {
    let ultima = textos(pdf).len().to_string();
    let opciones = [
        "-gray",
        "-r",
        por_pulgada,
        "-f",
        &ultima,
        "-l",
        &ultima,
        "-",
    ];
    let salida = poppler("pdftoppm", &opciones, pdf);
    let mut partes = salida.splitn(4, |byte| *byte == b'\n');
    assert_eq!(partes.next(), Some(&b"P5"[..]));
    let medidas = texto(partes.next().expect("medidas"));
    let (ancho, alto) = medidas.split_once(' ').expect("medidas");
    assert_eq!(partes.next(), Some(&b"255"[..]));
    let grises = partes.next().expect("puntos").to_vec();
    (
        ancho.parse().expect("ancho"),
        alto.parse().expect("alto"),
        grises,
    )
}

fn leer_timbre(pdf: &[u8]) -> Result<Vec<u8>, String> {
    leer_timbre_a(pdf, "300")
}

fn leer_timbre_a(pdf: &[u8], por_pulgada: &str) -> Result<Vec<u8>, String> {
    let (ancho, alto, grises) = imagen(pdf, por_pulgada);
    let fuente = Luma8Source::new(grises, ancho, alto).expect("imagen");
    PDF417Reader::new()
        .decode(&mut BinaryBitmap::new(HybridBinarizer::new(fuente)))
        .map(|leido| latin1(leido.getText()))
        .map_err(|error| error.to_string())
}

fn hacer(xml: &[u8], hoja: Hoja, copia: Copia) -> Vec<u8> {
    pdf(xml, hoja, copia).expect("pdf")
}

fn lleno(tipo: Tipo) -> Pedido {
    let nombre = format!("lleno {tipo:?}");
    let mut todos = casos().into_iter();
    todos.find(|(n, _)| *n == nombre).expect("caso").1
}

/// Corre cada caso en su hilo, de a pocos, y junta las fallas.
fn en_todos(revisar: impl Fn(&str, &[u8]) -> Vec<String> + Sync) {
    let casos: Vec<_> = casos()
        .into_iter()
        .map(|(nombre, pedido)| (nombre, firmado(pedido, 7).xml))
        .collect();
    let revisar = &revisar;
    let fallas: Vec<String> = std::thread::scope(|hilos| {
        let hilos: Vec<_> = casos
            .chunks(casos.len().div_ceil(4))
            .map(|parte| {
                hilos.spawn(move || {
                    let mut fallas = Vec::new();
                    for (nombre, xml) in parte {
                        let nuevas = revisar(nombre, xml);
                        fallas.extend(nuevas.into_iter().map(|f| format!("{nombre}: {f}")));
                    }
                    fallas
                })
            })
            .collect();
        hilos
            .into_iter()
            .flat_map(|hilo| hilo.join().expect("hilo"))
            .collect()
    });
    assert!(fallas.is_empty(), "{} fallas: {fallas:#?}", fallas.len());
}

#[test]
fn otro_programa_lee_el_mismo_timbre_en_las_dos_hojas() {
    en_todos(|_, xml| {
        let xml_en_texto = texto(xml);
        let dentro = entre(&xml_en_texto, "<TED version=\"1.0\">", "</TED>");
        let ted = latin1(&format!("<TED version=\"1.0\">{dentro}</TED>"));
        let mut fallas = Vec::new();
        // Las impresoras de boletas tienen 203 puntos por pulgada.
        for (hoja, por_pulgada) in [
            (Hoja::Carta, "300"),
            (Hoja::Rollo80, "300"),
            (Hoja::Rollo80, "203"),
        ] {
            let leido = leer_timbre_a(&hacer(xml, hoja, Copia::Normal), por_pulgada);
            if leido.as_ref() != Ok(&ted) {
                let leido = leido.map(|bytes| texto(&bytes));
                fallas.push(format!("{hoja:?} a {por_pulgada}: {leido:?}"));
            }
        }
        fallas
    });
}

fn sin_escapar(texto: &str) -> String {
    let pares = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ];
    pares
        .iter()
        .fold(texto.to_string(), |t, (de, a)| t.replace(de, a))
}

/// `1234567.5` como se escribe en Chile.
fn chileno(numero: &str) -> String {
    let (entero, decimales) = numero.split_once('.').unwrap_or((numero, ""));
    let al_reves: Vec<char> = entero.chars().rev().collect();
    let miles: Vec<String> = al_reves.chunks(3).map(|c| c.iter().collect()).collect();
    let entero: String = miles.join(".").chars().rev().collect();
    if decimales.is_empty() {
        entero
    } else {
        format!("{entero},{decimales}")
    }
}

/// Si la línea se repite y esta es la segunda.
fn linea_repetida(documento: &str, linea: &str) -> bool {
    let primera = documento.find(linea).expect("línea");
    !std::ptr::eq(linea.as_ptr(), documento[primera..].as_ptr())
}

/// Cada dato del XML que se imprime, como tiene que verse. En el orden del XML.
fn esperados(xml: &str) -> Vec<String> {
    let documento = entre(xml, "<Encabezado>", "<TED ");
    let mut esperados = Vec::new();
    for linea in documento.lines() {
        let Some((etiqueta, resto)) = linea.trim_start_matches('<').split_once('>') else {
            continue;
        };
        let Some((valor, _)) = resto.split_once("</") else {
            continue;
        };
        // El descuento global viene para lo afecto y para lo exento, y se imprime una vez.
        if etiqueta == "ValorDR" && linea_repetida(documento, linea) {
            continue;
        }
        let valor = sin_escapar(valor);
        esperados.push(match etiqueta {
            "RUTEmisor" | "RUTRecep" => {
                let (numero, digito) = valor.split_once('-').expect("rut");
                format!("{}-{digito}", chileno(numero))
            }
            "FchEmis" | "FchRef" => {
                format!("{}-{}-{}", &valor[8..], &valor[5..7], &valor[..4])
            }
            "MntNeto" | "MntExe" | "IVA" | "MntTotal" | "PrcItem" | "MontoItem" => {
                format!("${}", chileno(&valor))
            }
            "DescuentoMonto" => format!("-${}", chileno(&valor)),
            "DescuentoPct" | "ValorDR" | "TasaIVA" => format!("{} %", chileno(&valor)),
            "QtyItem" => chileno(&valor),
            "Folio" => format!("N° {valor}"),
            "FolioRef" => format!("N° {valor} del"),
            "RznSoc" | "RznSocEmisor" | "GiroEmis" | "GiroEmisor" | "Telefono" | "CorreoEmisor"
            | "DirOrigen" | "CmnaOrigen" | "RznSocRecep" | "GiroRecep" | "CorreoRecep"
            | "DirRecep" | "CmnaRecep" | "NmbItem" | "DscItem" | "RazonRef" => valor,
            "TipoDTE" | "IndServicio" | "MntBruto" | "FmaPago" | "Acteco" | "NroLinDet"
            | "IndExe" | "NroLinDR" | "TpoMov" | "TpoValor" | "IndExeDR" | "NroLinRef"
            | "TpoDocRef" | "CodRef" => continue,
            otra => panic!("la prueba no conoce {otra}"),
        });
    }
    esperados
}

#[test]
fn los_textos_y_montos_son_los_del_xml() {
    en_todos(|_, xml| {
        let esperados = esperados(&texto(xml));
        let mut fallas = Vec::new();
        for hoja in HOJAS {
            let mut visto = pegado(&textos(&hacer(xml, hoja, Copia::Normal)).join(" "));
            // La marca de fondo puede quedar entre dos trozos de un texto.
            visto = visto.replace(&pegado(MARCA), "");
            for esperado in &esperados {
                let cuantas = esperados.iter().filter(|e| *e == esperado).count();
                if visto.matches(&pegado(esperado)).count() < cuantas {
                    fallas.push(format!("{hoja:?}: falta «{esperado}» {cuantas} veces"));
                }
            }
        }
        fallas.truncate(6);
        fallas
    });
}

#[test]
fn la_marca_va_en_cada_hoja_y_nada_parece_del_sii() {
    for tipo in Tipo::TODOS {
        for pedido in [pedido(tipo), lleno(tipo)] {
            let largo = pedido.items.len() > 1;
            let xml = firmado(pedido, 7).xml;
            let mut copias = vec![Copia::Normal];
            if matches!(tipo, Tipo::Factura | Tipo::FacturaExenta) {
                copias.push(Copia::Cedible);
            }
            for (hoja, copia) in HOJAS
                .iter()
                .flat_map(|h| copias.iter().map(move |c| (*h, *c)))
            {
                let pdf = hacer(&xml, hoja, copia);
                let hojas = textos(&pdf);
                let caso = format!("{tipo:?} {hoja:?} {copia:?}");
                assert_eq!(hojas.len() > 1, largo && hoja == Hoja::Carta, "{caso}");
                for texto in &hojas {
                    // Arriba y de fondo.
                    assert!(
                        pegado(texto).matches(&pegado(MARCA)).count() >= 2,
                        "{caso}: {texto}"
                    );
                }
                assert!(sin_marca_arriba(&pdf).is_empty(), "{caso}: falta arriba");
                let todo = hojas.join(" ");
                let leyenda = "Timbre de prueba. No existe en el SII.";
                assert_eq!(todo.matches(leyenda).count(), 1, "{caso}");
                let minusculas = todo.to_lowercase();
                for ajeno in ["timbre electr", "sii.cl", "resoluci", "verifique", "s.i.i."] {
                    assert!(!minusculas.contains(ajeno), "{caso}: {ajeno}");
                }
                let cedible = copia == Copia::Cedible;
                assert_eq!(todo.contains("CEDIBLE"), cedible, "{caso}");
                assert_eq!(todo.contains("Acuse de recibo"), cedible, "{caso}");
                assert_eq!(todo.contains("Ley 19.983"), cedible, "{caso}");
                assert!(!minusculas.contains("conforme"), "{caso}");
            }
        }
    }
}

#[test]
fn la_cedible_es_solo_de_las_facturas() {
    for tipo in Tipo::TODOS {
        let xml = firmado(pedido(tipo), 7).xml;
        for hoja in HOJAS {
            let resultado = pdf(&xml, hoja, Copia::Cedible);
            if matches!(tipo, Tipo::Factura | Tipo::FacturaExenta) {
                assert!(leer_timbre(&resultado.expect("cedible")).is_ok());
            } else {
                let error = ErrorFiscal::Documento("no lleva copia cedible");
                assert_eq!(resultado, Err(error), "{tipo:?}");
            }
        }
    }
}

#[test]
fn el_mismo_xml_da_los_mismos_bytes() {
    let xml = firmado(lleno(Tipo::Factura), 7).xml;
    for hoja in HOJAS {
        for copia in [Copia::Normal, Copia::Cedible] {
            assert!(hacer(&xml, hoja, copia) == hacer(&xml, hoja, copia));
        }
    }
}

#[test]
fn las_medidas_son_las_del_sii() {
    en_todos(|_, xml| {
        let mut fallas = Vec::new();
        for hoja in HOJAS {
            let pdf = hacer(xml, hoja, Copia::Normal);
            let lista = texto(&poppler("pdfimages", &["-list", "-"], &pdf));
            let fila: Vec<&str> = lista
                .lines()
                .last()
                .expect("imagen")
                .split_whitespace()
                .collect();
            // Columnas: ancho y alto en puntos, y puntos por pulgada en cada sentido.
            let numero = |n: usize| fila[n].parse::<u32>().expect("número");
            let milimetros = |puntos: u32, por_pulgada: u32| puntos * 254 / por_pulgada / 10;
            let (x, y) = (numero(12), numero(13));
            let (ancho, alto) = (milimetros(numero(3), x), milimetros(numero(4), y));
            if x < 300 || y < 300 || !(50..=90).contains(&ancho) || !(20..=40).contains(&alto) {
                fallas.push(format!("{hoja:?}: {ancho} x {alto} mm, {x} x {y} ppp"));
            }
            // 4 puntos de la imagen por módulo, y 6,7 milésimas de pulgada o más.
            if 40_000 < 67 * x {
                fallas.push(format!(
                    "{hoja:?}: módulo de {} centésimas de milésima",
                    400_000 / x
                ));
            }
            if pdf.len() > 500 * 1024 {
                fallas.push(format!("{hoja:?}: pesa {}", pdf.len()));
            }
        }
        fallas
    });
}

/// Un cuarto de pulgada sin tinta arriba y abajo del timbre.
#[test]
fn el_timbre_lleva_blanco_arriba_y_abajo() {
    const PPP: usize = 600;
    en_todos(|_, xml| {
        let mut fallas = Vec::new();
        for hoja in HOJAS {
            let pdf = hacer(xml, hoja, Copia::Normal);
            let (ancho, alto, grises) = imagen(&pdf, &PPP.to_string());
            let (ancho, alto) = (ancho as usize, alto as usize);
            // La primera barra parte a 2 cm del borde y va de arriba a abajo del timbre.
            let izquierda = PPP * 200 / 254;
            let negro = |x: usize, y: usize| grises[y * ancho + x] < 128;
            let (mut desde, mut hasta, mut largo) = (0, 0, 0);
            for y in 0..alto {
                largo = if negro(izquierda + PPP / 50, y) {
                    largo + 1
                } else {
                    0
                };
                if largo > hasta - desde {
                    (desde, hasta) = (y + 1 - largo, y + 1);
                }
            }
            assert!(hasta - desde > PPP * 20 * 10 / 254, "no se ve el timbre");
            let con_tinta = |y: &usize| (izquierda..izquierda + 2 * PPP).any(|x| negro(x, *y));
            let arriba = desde - (0..desde).rev().find(con_tinta).map_or(0, |y| y + 1);
            let abajo = (hasta..alto).find(con_tinta).unwrap_or(alto) - hasta;
            if arriba < PPP / 4 || abajo < PPP / 4 {
                fallas.push(format!(
                    "{hoja:?}: {arriba} arriba y {abajo} abajo, a {PPP} ppp"
                ));
            }
        }
        fallas
    });
}

/// El manual pide 5 mm sin letras en los cuatro bordes.
#[test]
fn ningun_texto_queda_a_menos_de_5_mm_del_borde() {
    const MINIMO: f64 = 5.0 / 25.4 * 72.0;
    for tipo in [Tipo::Factura, Tipo::Boleta, Tipo::NotaCredito] {
        let xml = firmado(lleno(tipo), 7).xml;
        for hoja in HOJAS {
            let pdf = hacer(&xml, hoja, Copia::Normal);
            let cajas = texto(&poppler("pdftotext", &["-bbox", "-", "-"], &pdf));
            let numero = |linea: &str, nombre: &str| -> f64 {
                let valor = linea.split_once(&format!("{nombre}=\"")).expect("caja").1;
                valor
                    .split('"')
                    .next()
                    .and_then(|n| n.parse().ok())
                    .expect("número")
            };
            let (mut ancho, mut alto, mut palabras) = (0.0, 0.0, 0);
            for linea in cajas.lines().map(str::trim) {
                if linea.starts_with("<page ") {
                    (ancho, alto) = (numero(linea, "width"), numero(linea, "height"));
                } else if linea.starts_with("<word ") {
                    palabras += 1;
                    let dentro = numero(linea, "xMin") >= MINIMO
                        && numero(linea, "yMin") >= MINIMO
                        && numero(linea, "xMax") <= ancho - MINIMO
                        && numero(linea, "yMax") <= alto - MINIMO;
                    assert!(dentro, "{tipo:?} {hoja:?} de {ancho} x {alto}: {linea}");
                }
            }
            assert!(palabras > 50, "{palabras}");
        }
    }
}

/// Solo se imprime lo que firmó este programa: es la misma revisión de los sobres.
#[test]
fn lo_que_no_firmo_este_programa_se_rechaza() {
    let bueno = texto(&firmado(pedido(Tipo::Factura), 7).xml);
    assert!(pdf(&latin1(&bueno), Hoja::Carta, Copia::Normal).is_ok());
    let sin_marcas = bueno
        .replace("DOCUMENTO DE PRUEBA - ", "")
        .replace("PRUEBA SIN VALIDEZ - ", "");
    let total = entre(&bueno, "<MntTotal>", "</MntTotal>");
    let otro_total = bueno.replace(&format!("<MntTotal>{total}<"), "<MntTotal>99999999<");
    let firma = entre(&bueno, "<Signature", "</Signature>");
    let sin_firma = bueno.replace(&format!("<Signature{firma}</Signature>"), "");
    let ajeno = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<DTE version=\"1.0\">\
        <Documento ID=\"F1T33\"><Encabezado><IdDoc><TipoDTE>33</TipoDTE><Folio>1</Folio></IdDoc>\
        <Emisor><RznSoc>Empresa de Verdad</RznSoc></Emisor><Receptor></Receptor>\
        <Totales><MntTotal>1000</MntTotal></Totales></Encabezado>\
        <TED version=\"1.0\"><DD></DD></TED></Documento></DTE>";
    let sin_timbre = bueno.replace("<TED version=\"1.0\">", "<TED>");
    let otro_tipo = bueno.replace("<TipoDTE>33<", "<TipoDTE>52<");
    let al_reves = bueno.replacen("<Encabezado>", "</TED><Encabezado>", 1);
    let casos = [
        (
            "sin las marcas",
            sin_marcas.as_str(),
            "no lleva la marca de prueba",
        ),
        ("con otro total", &otro_total, "cambió después de firmarlo"),
        ("sin firma", &sin_firma, "cambió después de firmarlo"),
        ("de otro programa", ajeno, "no se entiende"),
        ("vacío", "", "no se entiende"),
        ("cualquier texto", "hola", "no se entiende"),
        ("sin timbre", &sin_timbre, "cambió después de firmarlo"),
        ("de un tipo que no se hace", &otro_tipo, "no se entiende"),
        (
            "con el timbre al revés",
            &al_reves,
            "cambió después de firmarlo",
        ),
    ];
    let mut fallas = Vec::new();
    for (nombre, malo, motivo) in casos {
        assert_ne!(malo, bueno, "{nombre}");
        for hoja in HOJAS {
            let dio = pdf(&latin1(malo), hoja, Copia::Normal).map(|pdf| pdf.len());
            if dio != Err(ErrorFiscal::Documento(motivo)) {
                fallas.push(format!("{nombre}, {hoja:?}: {dio:?}"));
            }
        }
    }
    assert!(fallas.is_empty(), "{fallas:#?}");
}

/// Deja muestras para mirar en la carpeta que diga `MUESTRAS`: el PDF, sus hojas en PNG y los
/// bytes del timbre.
#[test]
#[ignore = "escribe archivos; se corre a mano"]
fn muestras() {
    let carpeta = std::path::PathBuf::from(std::env::var("MUESTRAS").expect("MUESTRAS"));
    let mut lista: Vec<(String, Pedido, Copia)> = Vec::new();
    for tipo in Tipo::TODOS {
        let mut varios = pedido(tipo);
        let impuesto = varios.items[0].impuesto.clone();
        varios.items = vec![
            item(
                "Caño de cobre de ½ pulgada, tira de 6 metros",
                "3",
                "12990",
                &impuesto,
            ),
            item("Codo de 90° para soldar", "12", "790.5", &impuesto),
            item(
                "Instalación en Ñuñoa, con traslado y materiales menores",
                "1",
                "45000",
                &impuesto,
            ),
        ];
        let codigo = tipo.codigo();
        if matches!(tipo, Tipo::Factura | Tipo::FacturaExenta) {
            lista.push((format!("{codigo}-cedible"), varios.clone(), Copia::Cedible));
        }
        lista.push((codigo.to_string(), varios, Copia::Normal));
    }
    lista.push((
        "33-60-items".to_string(),
        lleno(Tipo::Factura),
        Copia::Normal,
    ));
    for (nombre, pedido, copia) in lista {
        let xml = firmado(pedido, 7).xml;
        let en_texto = texto(&xml);
        let dentro = entre(&en_texto, "<TED version=\"1.0\">", "</TED>");
        let ted = latin1(&format!("<TED version=\"1.0\">{dentro}</TED>"));
        for (hoja, papel) in HOJAS.into_iter().zip(["carta", "80mm"]) {
            let ruta = carpeta.join(format!("{nombre}-{papel}"));
            let pdf = hacer(&xml, hoja, copia);
            assert!(sin_marca_arriba(&pdf).is_empty(), "{nombre}-{papel}");
            assert_eq!(leer_timbre(&pdf).as_ref(), Ok(&ted), "{nombre}-{papel}");
            std::fs::write(ruta.with_extension("ted"), &ted).expect("escribir");
            std::fs::write(ruta.with_extension("pdf"), &pdf).expect("escribir");
            let destino = ruta.to_str().expect("ruta");
            poppler("pdftoppm", &["-png", "-r", "300", "-", destino], &pdf);
        }
    }
}
