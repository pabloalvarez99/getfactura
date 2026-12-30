//! El documento impreso, siempre desde su XML. El orden y las medidas son los del «Manual de
//! muestras impresas» del SII, versión 3.0, y los de la Resolución 74 para las boletas.
//!
//! No lleva la unidad del SII bajo el recuadro: el XML no la trae.

use crate::hoja::{Hojas, Letra, PUNTO_DE_IMPRESORA, um};
use crate::sobre::revisar;
use crate::timbre::MAXIMO;
use crate::xml::{a_latin1, dentro, desde_latin1, sin_escapar};
use crate::{ErrorFiscal, Tipo, pdf417};

/// El papel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hoja {
    Carta,
    /// Papel continuo de 80 mm: una hoja del largo que haga falta.
    Rollo80,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copia {
    Normal,
    /// Solo para facturas: el manual la prohíbe en las notas y no la nombra en las boletas.
    Cedible,
}

/// El blanco alrededor del timbre: un cuarto de pulgada.
const BLANCO: i32 = 1800;
/// Lo que baja la leyenda desde ese blanco, para que sus letras no suban a él.
const LEYENDA: i32 = 600;
/// Lo que pide el manual desde el borde izquierdo hasta el timbre.
const DOS_CENTIMETROS: i32 = 237 * PUNTO_DE_IMPRESORA;
const ACUSE: &str = "El acuse de recibo que se declara en este acto, de acuerdo a lo dispuesto en \
    la letra b) del Art. 4°, y la letra c) del Art. 5° de la Ley 19.983, acredita que la entrega \
    de mercaderías o servicio(s) prestado(s) ha(n) sido recibido(s).";

/// Lo que cambia entre un papel y otro. En centésimas de punto, salvo `papel`.
struct Medidas {
    /// En puntos enteros.
    papel: i32,
    margen: i32,
    /// Hasta dónde se escribe en una hoja.
    fondo: i32,
    letra: i32,
    columnas: usize,
    /// Las que dan los 2 cm de alto mínimo.
    filas_minimas: usize,
    /// Lo que mide un módulo. El SII pide 6,7 milésimas de pulgada o más.
    modulo: i32,
}

impl Medidas {
    fn de(hoja: Hoja) -> Medidas {
        match hoja {
            // El timbre mide 8,5 cm de ancho y hasta 2,6 de alto.
            Hoja::Carta => Medidas {
                papel: 612,
                margen: 4250,
                fondo: 75_000,
                letra: 850,
                columnas: 21,
                filas_minimas: 34,
                modulo: 57,
            },
            // El timbre mide 5,2 cm de ancho y hasta 3,8 de alto.
            Hoja::Rollo80 => Medidas {
                papel: 227,
                margen: 1450,
                // Un PDF llega a 14.400 puntos de alto.
                fondo: 1_400_000,
                letra: 750,
                columnas: 13,
                filas_minimas: 40,
                // 7,08 milésimas. Con 13 columnas caben de 6,79 a 7,28: menos no da los 5 cm de
                // ancho, y más no deja el blanco. Se probaron 49, 50, 51 y 52: solo 51 se lee en
                // todas las pruebas, también a 203 puntos por pulgada.
                modulo: 51,
            },
        }
    }

    fn derecha(&self) -> i32 {
        self.papel * 100 - self.margen
    }

    fn ancho(&self) -> i32 {
        self.derecha() - self.margen
    }
}

/// Desde el XML guardado, para que siempre salga igual. Solo de lo que firmó este programa.
pub fn pdf(xml: &[u8], hoja: Hoja, copia: Copia) -> Result<Vec<u8>, ErrorFiscal> {
    revisar(xml)?;
    let texto = desde_latin1(xml);
    let impreso = Impreso::leer(&texto)?;
    let cedible = copia == Copia::Cedible;
    if cedible && !matches!(impreso.tipo, Tipo::Factura | Tipo::FacturaExenta) {
        return Err(ErrorFiscal::Documento("no lleva copia cedible"));
    }
    let medidas = Medidas::de(hoja);
    let modulos = a_latin1(impreso.timbre)
        .filter(|timbre| timbre.len() <= MAXIMO)
        .and_then(|t| pdf417::codificar(&t, medidas.columnas, medidas.filas_minimas))
        .ok_or(ErrorFiscal::Documento("su timbre no cabe"))?;
    let mut armado = Armado {
        hojas: Hojas::new(medidas.papel),
        y: 4000,
        medidas,
        impreso,
    };
    match hoja {
        Hoja::Carta => armado.carta(modulos, cedible),
        Hoja::Rollo80 => armado.rollo(modulos, cedible),
    }
    Ok(armado.hojas.terminar())
}

/// Una etiqueta y lo que trae adentro, todavía escapado.
struct Nodo<'a>(&'a str);

impl Nodo<'_> {
    /// Vacío si no está.
    fn dato(&self, etiqueta: &str) -> String {
        sin_escapar(dentro(self.0, etiqueta).unwrap_or_default())
    }
}

/// Lo que se imprime.
struct Impreso<'a> {
    tipo: Tipo,
    folio: String,
    identificacion: Nodo<'a>,
    emisor: Nodo<'a>,
    receptor: Nodo<'a>,
    totales: Nodo<'a>,
    detalle: Vec<Nodo<'a>>,
    descuento: Option<Nodo<'a>>,
    referencia: Option<Nodo<'a>>,
    /// El `<TED>` tal cual.
    timbre: &'a str,
}

impl<'a> Impreso<'a> {
    fn leer(xml: &'a str) -> Result<Impreso<'a>, ErrorFiscal> {
        let error = ErrorFiscal::Documento("no se entiende");
        let nodo = |etiqueta| dentro(xml, etiqueta).map(Nodo).ok_or(error.clone());
        let identificacion = nodo("IdDoc")?;
        let tipo = identificacion.dato("TipoDTE").parse().ok();
        let inicio = xml.find("<TED version=\"1.0\">").ok_or(error.clone())?;
        let fin = xml.find("</TED>").ok_or(error.clone())? + "</TED>".len();
        let mut detalle = Vec::new();
        let mut resto = xml;
        while let Some(linea) = dentro(resto, "Detalle") {
            detalle.push(Nodo(linea));
            resto = resto
                .split_once("</Detalle>")
                .map_or("", |(_, resto)| resto);
        }
        Ok(Impreso {
            tipo: tipo.and_then(Tipo::desde_codigo).ok_or(error.clone())?,
            folio: identificacion.dato("Folio"),
            identificacion,
            emisor: nodo("Emisor")?,
            receptor: nodo("Receptor")?,
            totales: nodo("Totales")?,
            detalle,
            descuento: nodo("DscRcgGlobal").ok(),
            referencia: nodo("Referencia").ok(),
            timbre: xml.get(inicio..fin).ok_or(error)?,
        })
    }

    fn precios_con_iva(&self) -> bool {
        self.tipo == Tipo::Boleta || self.identificacion.dato("MntBruto") == "1"
    }

    /// Nombre y valor de cada línea de los totales, en el orden del XML.
    fn lineas_de_totales(&self) -> Vec<(String, String)> {
        let mut lineas = Vec::new();
        if let Some(descuento) = &self.descuento {
            let valor = format!("{} %", numero(&descuento.dato("ValorDR")));
            lineas.push(("Descuento global".to_string(), valor));
        }
        let tasa = self.totales.dato("TasaIVA");
        let iva = if tasa.is_empty() {
            "IVA".to_string()
        } else {
            format!("IVA {} %", numero(&tasa))
        };
        for (nombre, etiqueta) in [
            ("Neto", "MntNeto"),
            ("Exento", "MntExe"),
            (iva.as_str(), "IVA"),
            ("TOTAL", "MntTotal"),
        ] {
            let monto = self.totales.dato(etiqueta);
            if !monto.is_empty() {
                lineas.push((nombre.to_string(), pesos(&monto)));
            }
        }
        lineas
    }
}

/// Los nombres que piden el manual y la Resolución 74.
fn nombre_impreso(tipo: Tipo) -> &'static str {
    match tipo {
        Tipo::Factura => "FACTURA ELECTRÓNICA",
        Tipo::FacturaExenta => "FACTURA NO AFECTA O EXENTA ELECTRÓNICA",
        Tipo::Boleta => "BOLETA ELECTRÓNICA",
        Tipo::BoletaExenta => "BOLETA NO AFECTA O EXENTA ELECTRÓNICA",
        Tipo::NotaDebito => "NOTA DE DÉBITO ELECTRÓNICA",
        Tipo::NotaCredito => "NOTA DE CRÉDITO ELECTRÓNICA",
    }
}

/// `1234.5` queda en `1.234,5`.
fn numero(texto: &str) -> String {
    let (entero, decimales) = texto.split_once('.').unwrap_or((texto, ""));
    let mut salida = String::new();
    for (posicion, cifra) in entero.chars().enumerate() {
        if posicion > 0 && (entero.len() - posicion).is_multiple_of(3) {
            salida.push('.');
        }
        salida.push(cifra);
    }
    if !decimales.is_empty() {
        salida.push(',');
        salida.push_str(decimales);
    }
    salida
}

fn pesos(texto: &str) -> String {
    format!("${}", numero(texto))
}

fn rut(texto: &str) -> String {
    texto
        .split_once('-')
        .map_or(texto.to_string(), |(n, digito)| {
            format!("{}-{digito}", numero(n))
        })
}

/// `2026-12-24` queda en `24-12-2026`.
fn fecha(texto: &str) -> String {
    let partes: Vec<_> = texto.split('-').rev().collect();
    partes.join("-")
}

/// Junta lo que haya con comas.
fn juntar(partes: [String; 2]) -> String {
    let llenas: Vec<_> = partes.into_iter().filter(|p| !p.is_empty()).collect();
    llenas.join(", ")
}

struct Armado<'a> {
    hojas: Hojas,
    /// Dónde va lo siguiente.
    y: i32,
    medidas: Medidas,
    impreso: Impreso<'a>,
}

impl Armado<'_> {
    fn carta(&mut self, modulos: Vec<Vec<bool>>, cedible: bool) {
        let Medidas { margen, fondo, .. } = self.medidas;
        let derecha = self.medidas.derecha();
        let ancho = um(70_000);
        let arriba = self.y;
        self.recuadro_del_tipo(derecha - ancho, ancho);
        let abajo = self.y;
        self.y = arriba;
        self.emisor(self.medidas.ancho() - ancho - 1500);
        self.y = self.y.max(abajo) + 800;
        self.fecha();
        self.receptor();
        self.referencia();
        self.titulos();
        for posicion in 0..self.impreso.detalle.len() {
            self.linea_de_carta(posicion);
        }

        // Totales, acuse y timbre van juntos, abajo en la última hoja.
        let totales = self.impreso.lineas_de_totales();
        let alto_de_totales = 1400 * (totales.len() as i32 + 1) + 400;
        let acuse = um(95_000);
        let primera = alto_de_totales.max(if cedible {
            self.alto_del_acuse(acuse)
        } else {
            0
        });
        let alto = primera + self.alto_del_timbre(&modulos);
        if self.y + alto > fondo {
            self.otra_hoja();
        }
        self.y = fondo - alto;
        let y = self.y;
        self.totales(derecha - um(75_000), &totales);
        if cedible {
            self.y = y;
            self.acuse(margen, acuse);
        }
        self.y = y + primera;
        self.timbre(modulos);
        if cedible {
            self.hojas
                .a_la_derecha(derecha, fondo, Letra::Negrita, 1400, "CEDIBLE");
        }
        self.hojas.cerrar(79_200);
    }

    fn rollo(&mut self, modulos: Vec<Vec<bool>>, cedible: bool) {
        let ancho = um(60_000);
        self.recuadro_del_tipo((self.medidas.papel * 100 - ancho) / 2, ancho);
        self.y += 1000;
        self.emisor(self.medidas.ancho());
        self.y += 400;
        self.receptor();
        self.fecha();
        self.referencia();
        self.hojas
            .raya(self.medidas.margen, self.y - 500, self.medidas.ancho());
        for posicion in 0..self.impreso.detalle.len() {
            self.linea_de_rollo(posicion);
        }
        let totales = self.impreso.lineas_de_totales();
        let acuse = if cedible {
            self.alto_del_acuse(self.medidas.ancho())
        } else {
            0
        };
        let alto = 1400 * totales.len() as i32 + acuse + self.alto_del_timbre(&modulos) + 5000;
        self.asegurar(alto);
        self.totales(self.medidas.margen, &totales);
        if cedible {
            self.acuse(self.medidas.margen, self.medidas.ancho());
        }
        self.timbre(modulos);
        if cedible {
            self.y += 1600;
            let derecha = self.medidas.derecha();
            self.hojas
                .a_la_derecha(derecha, self.y, Letra::Negrita, 1200, "CEDIBLE");
        }
        self.hojas.cerrar(self.y + 3000);
    }

    fn otra_hoja(&mut self) {
        // Deja el mismo margen de abajo que la carta para el número de hoja.
        self.hojas.cerrar(self.medidas.fondo + 4200);
        let titulo = format!(
            "{} N° {} - R.U.T.: {}",
            nombre_impreso(self.impreso.tipo),
            self.impreso.folio,
            rut(&self.impreso.emisor.dato("RUTEmisor")),
        );
        self.y = 4200;
        self.parrafo(self.medidas.margen, Letra::Negrita, &titulo);
        self.y += 600;
    }

    /// Pasa a otra hoja si no queda ese espacio.
    fn asegurar(&mut self, alto: i32) -> bool {
        let falta = self.y + alto > self.medidas.fondo;
        if falta {
            self.otra_hoja();
        }
        falta
    }

    fn salto(&self) -> i32 {
        self.medidas.letra * 5 / 4
    }

    /// Un texto en las líneas que ocupe, desde `x` hasta el borde.
    fn parrafo(&mut self, x: i32, letra: Letra, texto: &str) {
        let ancho = self.medidas.derecha() - x;
        self.bloque(x, ancho, letra, self.medidas.letra, texto);
    }

    fn bloque(&mut self, x: i32, ancho: i32, letra: Letra, tamano: i32, texto: &str) {
        for linea in letra.lineas(texto, tamano, ancho) {
            self.y += tamano * 5 / 4;
            self.hojas.texto(x, self.y, letra, tamano, &linea);
        }
    }

    /// Un nombre y su valor. Si no hay valor, nada.
    fn campo(&mut self, nombre: &str, valor: &str) {
        if valor.is_empty() {
            return;
        }
        let (margen, tamano) = (self.medidas.margen, self.medidas.letra);
        let y = self.y + self.salto();
        self.hojas.texto(margen, y, Letra::Negrita, tamano, nombre);
        self.parrafo(margen + tamano * 9, Letra::Normal, valor);
    }

    /// A la derecha hasta `x`. Se achica si no cabe en `ancho`.
    fn monto(&mut self, x: i32, ancho: i32, letra: Letra, texto: &str) {
        let mut tamano = self.medidas.letra;
        while letra.ancho(texto, tamano) > ancho && tamano > 300 {
            tamano -= 25;
        }
        self.hojas.a_la_derecha(x, self.y, letra, tamano, texto);
    }

    fn recuadro_del_tipo(&mut self, x: i32, ancho: i32) {
        let tipo = nombre_impreso(self.impreso.tipo);
        let mut lineas = vec![format!(
            "R.U.T.: {}",
            rut(&self.impreso.emisor.dato("RUTEmisor"))
        )];
        lineas.extend(Letra::Negrita.lineas(tipo, 1100, ancho - 1400));
        lineas.push(format!("N° {}", self.impreso.folio));
        let alto = 1600 * lineas.len() as i32 + 1200;
        // Un filete de 0,7 mm: el manual pide entre 0,5 y 1.
        self.hojas.recuadro(x, self.y, ancho, alto, 200);
        let arriba = self.y + 100;
        for (linea, n) in lineas.iter().zip(1..) {
            let y = arriba + 1600 * n;
            self.hojas
                .al_centro(x + ancho / 2, y, Letra::Negrita, 1100, linea);
        }
        self.y += alto;
    }

    fn emisor(&mut self, ancho: i32) {
        let emisor = &self.impreso.emisor;
        let boleta = self.impreso.tipo.es_boleta();
        let [nombre, giro] = if boleta {
            ["RznSocEmisor", "GiroEmisor"]
        } else {
            ["RznSoc", "GiroEmis"]
        }
        .map(|etiqueta| emisor.dato(etiqueta));
        let direccion = juntar([emisor.dato("DirOrigen"), emisor.dato("CmnaOrigen")]);
        let contacto = juntar([emisor.dato("Telefono"), emisor.dato("CorreoEmisor")]);
        let (margen, tamano) = (self.medidas.margen, self.medidas.letra);
        self.bloque(margen, ancho, Letra::Negrita, tamano + 250, &nombre);
        for texto in [giro, direccion, contacto] {
            self.bloque(margen, ancho, Letra::Normal, tamano, &texto);
        }
    }

    fn fecha(&mut self) {
        let emision = fecha(&self.impreso.identificacion.dato("FchEmis"));
        self.campo("Fecha emisión:", &emision);
        let pago = match self.impreso.identificacion.dato("FmaPago").as_str() {
            "1" => "Contado",
            "2" => "Crédito",
            "3" => "Sin costo",
            _ => "",
        };
        self.campo("Pago:", pago);
    }

    fn receptor(&mut self) {
        let receptor = &self.impreso.receptor;
        let direccion = juntar([receptor.dato("DirRecep"), receptor.dato("CmnaRecep")]);
        let datos = [
            ("Señor(es):", receptor.dato("RznSocRecep")),
            ("R.U.T.:", rut(&receptor.dato("RUTRecep"))),
            ("Giro:", receptor.dato("GiroRecep")),
            ("Dirección:", direccion),
            ("Correo:", receptor.dato("CorreoRecep")),
        ];
        for (nombre, valor) in datos {
            self.campo(nombre, &valor);
        }
    }

    fn referencia(&mut self) {
        if let Some(referencia) = &self.impreso.referencia {
            let tipo = referencia.dato("TpoDocRef").parse().ok();
            let documento = format!(
                "{} N° {} del {}",
                tipo.and_then(Tipo::desde_codigo).map_or("", nombre_impreso),
                referencia.dato("FolioRef"),
                fecha(&referencia.dato("FchRef")),
            );
            let motivo = match referencia.dato("CodRef").as_str() {
                "1" => "Anula el documento",
                "2" => "Corrige texto",
                "3" => "Corrige montos",
                _ => "",
            };
            let motivo = juntar([motivo.to_string(), referencia.dato("RazonRef")]);
            self.campo("Referencia:", &documento);
            self.campo("Motivo:", &motivo);
        }
        self.y += 1100;
    }

    /// Los títulos de la tabla de la carta.
    fn titulos(&mut self) {
        self.y += self.salto();
        let margen = self.medidas.margen;
        let tamano = self.medidas.letra;
        for (borde, titulo) in
            COLUMNAS
                .into_iter()
                .zip(["Cantidad", "Precio", "Descuento", "Total"])
        {
            self.monto(borde.0, borde.1, Letra::Negrita, titulo);
        }
        self.hojas
            .texto(DESCRIPCION.0, self.y, Letra::Negrita, tamano, "Descripción");
        self.y += 400;
        self.hojas.raya(margen, self.y, self.medidas.ancho());
        self.y += 200;
    }

    fn linea_de_carta(&mut self, posicion: usize) {
        let Some(linea) = self.impreso.detalle.get(posicion).map(Linea::leer) else {
            return;
        };
        let descripcion =
            Letra::Normal.lineas(&linea.descripcion, self.medidas.letra, DESCRIPCION.1);
        let alto = self.salto() * (descripcion.len().max(2) as i32) + 300;
        if self.asegurar(alto) {
            self.titulos();
        }
        let arriba = self.y;
        self.y += self.salto();
        let montos = [
            &linea.cantidad,
            &linea.precio,
            &linea.descuento,
            &linea.total,
        ];
        for (borde, monto) in COLUMNAS.into_iter().zip(montos) {
            self.monto(borde.0, borde.1, Letra::Normal, monto);
        }
        self.y += self.salto();
        let [_, _, descuento, total] = COLUMNAS;
        self.monto(descuento.0, descuento.1, Letra::Normal, &linea.porcentaje);
        self.monto(total.0, total.1, Letra::Normal, linea.exento);
        let abajo = if linea.porcentaje.is_empty() && linea.exento.is_empty() {
            self.y - self.salto()
        } else {
            self.y
        };
        self.y = arriba;
        self.bloque(
            DESCRIPCION.0,
            DESCRIPCION.1,
            Letra::Normal,
            self.medidas.letra,
            &linea.descripcion,
        );
        self.y = self.y.max(abajo) + 300;
    }

    fn linea_de_rollo(&mut self, posicion: usize) {
        let Some(linea) = self.impreso.detalle.get(posicion).map(Linea::leer) else {
            return;
        };
        let (margen, tamano) = (self.medidas.margen, self.medidas.letra);
        let (derecha, ancho) = (self.medidas.derecha(), self.medidas.ancho());
        let lineas = Letra::Normal
            .lineas(&linea.descripcion, tamano, ancho)
            .len() as i32;
        self.asegurar(self.salto() * (lineas + 3) + 300);
        self.parrafo(margen, Letra::Normal, &linea.descripcion);
        self.y += self.salto();
        let mut cuenta = linea.cantidad;
        if !linea.precio.is_empty() {
            cuenta = format!("{cuenta} x {}", linea.precio);
        }
        self.hojas
            .texto(margen, self.y, Letra::Normal, tamano, &cuenta);
        self.monto(derecha, ancho / 2, Letra::Normal, &linea.total);
        let descuento = match (linea.descuento.is_empty(), linea.porcentaje.is_empty()) {
            (true, _) => String::new(),
            (false, true) => format!("Descuento {}", linea.descuento),
            (false, false) => format!("Descuento {} ({})", linea.descuento, linea.porcentaje),
        };
        if !descuento.is_empty() || !linea.exento.is_empty() {
            self.y += self.salto();
            self.hojas
                .texto(margen, self.y, Letra::Normal, tamano, &descuento);
            self.monto(derecha, ancho / 2, Letra::Normal, linea.exento);
        }
        self.y += 300;
    }

    fn totales(&mut self, x: i32, lineas: &[(String, String)]) {
        let derecha = self.medidas.derecha();
        self.hojas.raya(x, self.y + 200, derecha - x);
        self.y += 200;
        for (nombre, valor) in lineas {
            let letra = if nombre == "TOTAL" {
                Letra::Negrita
            } else {
                Letra::Normal
            };
            self.y += 1400;
            self.hojas
                .texto(x, self.y, letra, self.medidas.letra, nombre);
            self.monto(derecha, (derecha - x) * 3 / 5, letra, valor);
        }
        if self.impreso.precios_con_iva() {
            self.y += 1200;
            let aviso = "Los precios incluyen el IVA.";
            self.monto(derecha, derecha - x, Letra::Normal, aviso);
        }
        self.y += 1000;
    }

    fn alto_del_acuse(&self, ancho: i32) -> i32 {
        let lineas = Letra::Normal.lineas(ACUSE, 650, ancho - 1000).len() as i32;
        1600 + 1500 * 5 + 812 * lineas + 1200
    }

    /// El recuadro de la Ley 19.983. No dice «Recibí conforme»: el manual lo prohíbe.
    fn acuse(&mut self, x: i32, ancho: i32) {
        let alto = self.alto_del_acuse(ancho) - 600;
        self.hojas.recuadro(x, self.y, ancho, alto, 50);
        let final_ = self.y + alto + 600;
        self.y += 1300;
        self.hojas
            .texto(x + 500, self.y, Letra::Negrita, 850, "Acuse de recibo");
        for campo in ["Nombre:", "R.U.T.:", "Fecha:", "Recinto:", "Firma:"] {
            self.y += 1500;
            self.hojas.texto(x + 500, self.y, Letra::Normal, 800, campo);
            self.hojas.raya(x + 4500, self.y + 100, ancho - 5000);
        }
        self.y += 300;
        self.bloque(x + 500, ancho - 1000, Letra::Normal, 650, ACUSE);
        self.y = final_;
    }

    fn alto_del_timbre(&self, modulos: &[Vec<bool>]) -> i32 {
        2 * BLANCO + modulos.len() as i32 * 3 * self.medidas.modulo + LEYENDA + PUNTO_DE_IMPRESORA
    }

    /// El timbre y lo que va debajo, que no es lo que pide el manual para uno del SII.
    fn timbre(&mut self, modulos: Vec<Vec<bool>>) {
        let ancho = modulos.first().map_or(0, Vec::len) as i32 * self.medidas.modulo;
        let alto = modulos.len() as i32 * 3 * self.medidas.modulo;
        let y =
            (self.y + BLANCO + PUNTO_DE_IMPRESORA - 1) / PUNTO_DE_IMPRESORA * PUNTO_DE_IMPRESORA;
        let lugar = [DOS_CENTIMETROS, y, ancho, alto];
        self.hojas.timbre(lugar, BLANCO, modulos);
        self.y = y + alto + BLANCO + LEYENDA;
        let centro = DOS_CENTIMETROS + ancho / 2;
        let leyenda = "Timbre de prueba. No existe en el SII.";
        self.hojas
            .al_centro(centro, self.y, Letra::Normal, 800, leyenda);
    }
}

/// Borde derecho y ancho de cantidad, precio, descuento y total, en la carta.
const COLUMNAS: [(i32, i32); 4] = [(9300, 5050), (40_300, 7600), (48_300, 7600), (56_950, 8200)];
/// Borde izquierdo y ancho.
const DESCRIPCION: (i32, i32) = (10_000, 22_300);

/// Un ítem, listo para imprimir.
struct Linea {
    descripcion: String,
    cantidad: String,
    precio: String,
    descuento: String,
    porcentaje: String,
    total: String,
    exento: &'static str,
}

impl Linea {
    fn leer(nodo: &Nodo<'_>) -> Linea {
        let si_hay = |etiqueta: &str, escribir: fn(&str) -> String| {
            let valor = nodo.dato(etiqueta);
            if valor.is_empty() {
                valor
            } else {
                escribir(&valor)
            }
        };
        Linea {
            // El nombre se corta en 80 letras y sigue en la descripción.
            descripcion: nodo.dato("NmbItem") + &nodo.dato("DscItem"),
            cantidad: si_hay("QtyItem", numero),
            precio: si_hay("PrcItem", pesos),
            descuento: si_hay("DescuentoMonto", |monto| format!("-{}", pesos(monto))),
            porcentaje: si_hay("DescuentoPct", |tasa| format!("{} %", numero(tasa))),
            total: si_hay("MontoItem", pesos),
            exento: if nodo.dato("IndExe") == "1" {
                "Exento"
            } else {
                ""
            },
        }
    }
}
