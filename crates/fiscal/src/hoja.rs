//! Hojas de un PDF con las letras estándar, que todo lector trae: no se mete ninguna.
//!
//! Todo se mide en centésimas de punto, con números enteros y desde arriba.

use pdf_writer::types::TextRenderingMode;
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};

use crate::xml::a_latin1;

const MARCA: &str = "DOCUMENTO DE PRUEBA, SIN VALIDEZ TRIBUTARIA";
/// Lo que la marca de fondo deja libre, para no cruzar la de arriba.
const AIRE: i32 = 11_000;
/// Coseno, seno y seno con el signo cambiado, de 0 y de 60 grados.
const DERECHO: [f32; 3] = [1.0, 0.0, 0.0];
const INCLINADO: [f32; 3] = [0.5, 0.866, -0.866];
/// El manual pide 5 mm sin letras en cada borde.
const BORDE: i32 = um(5_100);
/// Puntos de la imagen por cada módulo del timbre.
const PUNTOS: usize = 4;

/// Un punto a 300 por pulgada. El timbre parte en uno justo: si no, sus barras se emborronan.
pub(crate) const PUNTO_DE_IMPRESORA: i32 = 24;

/// Micrómetros a centésimas de punto.
pub(crate) const fn um(micrometros: i32) -> i32 {
    micrometros * 7200 / 25400
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Letra {
    Normal,
    Negrita,
}

impl Letra {
    fn nombre(self) -> Name<'static> {
        match self {
            Letra::Normal => Name(b"F1"),
            Letra::Negrita => Name(b"F2"),
        }
    }

    /// Lo que ocupa un texto de `tamano`.
    pub(crate) fn ancho(self, texto: &str, tamano: i32) -> i32 {
        let anchos = match self {
            Letra::Normal => &NORMAL,
            Letra::Negrita => &NEGRITA,
        };
        let letra = |letra: char| match u32::from(letra) as usize {
            n @ 0x20..=0x7E => i32::from(anchos[n - 0x20]),
            n @ 0xA0..=0xFF => i32::from(anchos[n - 0xA0 + 95]),
            _ => 0,
        };
        texto.chars().map(letra).sum::<i32>() * tamano / 1000
    }

    /// Corta un texto en líneas, por palabras. Una palabra más ancha que la línea se parte.
    pub(crate) fn lineas(self, texto: &str, tamano: i32, ancho: i32) -> Vec<String> {
        let mut lineas = Vec::new();
        let mut linea = String::new();
        for palabra in texto.split(' ').filter(|palabra| !palabra.is_empty()) {
            let junta = if linea.is_empty() {
                palabra.to_string()
            } else {
                format!("{linea} {palabra}")
            };
            if self.ancho(&junta, tamano) <= ancho {
                linea = junta;
                continue;
            }
            if !linea.is_empty() {
                lineas.push(std::mem::take(&mut linea));
            }
            for letra in palabra.chars() {
                linea.push(letra);
                if self.ancho(&linea, tamano) > ancho {
                    linea.pop();
                    lineas.push(std::mem::replace(&mut linea, letra.to_string()));
                }
            }
        }
        if !linea.is_empty() {
            lineas.push(linea);
        }
        lineas
    }
}

struct Dibujo {
    contenido: Content,
    /// En puntos enteros.
    alto: i32,
}

pub(crate) struct Hojas {
    /// En puntos enteros.
    ancho: i32,
    hechas: Vec<Dibujo>,
    actual: Content,
    /// Los módulos del timbre, que va una sola vez.
    timbre: Option<Vec<Vec<bool>>>,
}

impl Hojas {
    pub(crate) fn new(ancho: i32) -> Hojas {
        Hojas {
            ancho,
            hechas: Vec::new(),
            actual: Content::new(),
            timbre: None,
        }
    }

    pub(crate) fn texto(&mut self, x: i32, y: i32, letra: Letra, tamano: i32, texto: &str) {
        escribir(&mut self.actual, DERECHO, (x, -y), letra, tamano, texto);
    }

    pub(crate) fn a_la_derecha(&mut self, x: i32, y: i32, letra: Letra, tamano: i32, texto: &str) {
        let x = x - letra.ancho(texto, tamano);
        self.texto(x, y, letra, tamano, texto);
    }

    pub(crate) fn al_centro(&mut self, x: i32, y: i32, letra: Letra, tamano: i32, texto: &str) {
        let x = x - letra.ancho(texto, tamano) / 2;
        self.texto(x, y, letra, tamano, texto);
    }

    /// Un recuadro con esquina arriba a la izquierda en `x`, `y`.
    pub(crate) fn recuadro(&mut self, x: i32, y: i32, ancho: i32, alto: i32, grosor: i32) {
        self.actual
            .set_line_width(grosor as f32)
            .rect(x as f32, (-y - alto) as f32, ancho as f32, alto as f32)
            .stroke();
    }

    pub(crate) fn raya(&mut self, x: i32, y: i32, ancho: i32) {
        self.actual
            .set_line_width(50.0)
            .move_to(x as f32, -y as f32)
            .line_to((x + ancho) as f32, -y as f32)
            .stroke();
    }

    /// El timbre, sobre blanco y con `margen` blanco por los cuatro lados.
    pub(crate) fn timbre(
        &mut self,
        [x, y, ancho, alto]: [i32; 4],
        margen: i32,
        modulos: Vec<Vec<bool>>,
    ) {
        self.actual
            .save_state()
            .set_fill_gray(1.0)
            .rect(
                (x - margen) as f32,
                (-y - alto - margen) as f32,
                (ancho + 2 * margen) as f32,
                (alto + 2 * margen) as f32,
            )
            .fill_nonzero()
            // Una centésima hacia adentro: si termina justo en un punto de la grilla, poppler
            // la agranda en uno entero y las barras se emborronan.
            .transform([
                (ancho - 2) as f32,
                0.0,
                0.0,
                (alto - 2) as f32,
                (x + 1) as f32,
                (-y - alto + 1) as f32,
            ])
            .x_object(Name(b"T"))
            .restore_state();
        self.timbre = Some(modulos);
    }

    /// Cierra la hoja en `alto` y parte otra.
    pub(crate) fn cerrar(&mut self, alto: i32) {
        self.hechas.push(Dibujo {
            contenido: std::mem::replace(&mut self.actual, Content::new()),
            // De a 6 puntos, que son 25 de impresora.
            alto: (alto + 599) / 600 * 6,
        });
    }

    /// El PDF, con la marca en cada hoja: arriba y cruzada de fondo.
    pub(crate) fn terminar(self) -> Vec<u8> {
        let [catalogo, arbol, normal, negrita, imagen] = [1, 2, 3, 4, 5].map(Ref::new);
        let hoja = |n: usize| Ref::new(6 + 2 * n as i32);
        let contenido = |n: usize| Ref::new(7 + 2 * n as i32);
        let mut pdf = Pdf::new();
        pdf.catalog(catalogo).pages(arbol);
        pdf.pages(arbol)
            .kids((0..self.hechas.len()).map(hoja))
            .count(self.hechas.len() as i32);
        for (referencia, nombre) in [(normal, "Helvetica"), (negrita, "Helvetica-Bold")] {
            // De 0x20 a 0x7E y de 0xA0 a 0xFF es igual a ISO-8859-1.
            pdf.type1_font(referencia)
                .base_font(Name(nombre.as_bytes()))
                .encoding_predefined(Name(b"WinAnsiEncoding"));
        }
        let cuantas = self.hechas.len();
        for (n, dibujo) in self.hechas.into_iter().enumerate() {
            let mut pagina = pdf.page(hoja(n));
            pagina
                .media_box(Rect::new(0.0, 0.0, self.ancho as f32, dibujo.alto as f32))
                .parent(arbol)
                .contents(contenido(n));
            let mut recursos = pagina.resources();
            recursos
                .fonts()
                .pair(Letra::Normal.nombre(), normal)
                .pair(Letra::Negrita.nombre(), negrita);
            if self.timbre.is_some() {
                recursos.x_objects().pair(Name(b"T"), imagen);
            }
            recursos.finish();
            pagina.finish();
            let numero = (cuantas > 1).then(|| format!("Hoja {} de {cuantas}", n + 1));
            let mut fondo = marcas(self.ancho * 100, dibujo.alto * 100, numero.as_deref());
            fondo.push(b'\n');
            fondo.extend_from_slice(&dibujo.contenido.finish());
            pdf.stream(contenido(n), &fondo);
        }
        if let Some(modulos) = &self.timbre {
            let (ancho, alto, puntos) = imagen_de(modulos);
            let mut xobjeto = pdf.image_xobject(imagen, &puntos);
            xobjeto.width(ancho as i32).height(alto as i32);
            xobjeto.color_space().device_gray();
            xobjeto.bits_per_component(1);
        }
        pdf.finish()
    }
}

/// Pasa a centésimas de punto con el cero arriba, y dibuja lo que lleva toda hoja.
fn marcas(ancho: i32, alto: i32, numero: Option<&str>) -> Vec<u8> {
    let mut hoja = Content::new();
    hoja.transform([0.01, 0.0, 0.0, 0.01, 0.0, (alto / 100) as f32]);
    // Inclinada en 60 grados y sobre el timbre, que la taparía. En una hoja larga se repite.
    // De ancho toma la mitad de su largo, más lo que sube la letra.
    let largo = ((ancho - 2 * BORDE) * 100 / 56)
        .min(alto * 17 / 20)
        .min(alto - AIRE);
    let tamano = largo * 100 / Letra::Negrita.ancho(MARCA, 100);
    let veces = (alto / (largo + AIRE)).max(1);
    hoja.save_state().set_fill_gray(0.88);
    for vez in 0..veces {
        let centro = alto * (2 * vez + 1) / (2 * veces) - alto / (14 * veces);
        let lugar = (
            ancho / 2 - largo / 4 + tamano * 3 / 10,
            -centro - largo * 433 / 1000,
        );
        escribir(&mut hoja, INCLINADO, lugar, Letra::Negrita, tamano, MARCA);
    }
    hoja.restore_state();
    let tamano = ((ancho - 2 * BORDE) * 100 / Letra::Negrita.ancho(MARCA, 100)).min(1100);
    let x = (ancho - Letra::Negrita.ancho(MARCA, tamano)) / 2;
    escribir(
        &mut hoja,
        DERECHO,
        (x, -2600),
        Letra::Negrita,
        tamano,
        MARCA,
    );
    if let Some(numero) = numero {
        let x = (ancho - Letra::Normal.ancho(numero, 800)) / 2;
        escribir(
            &mut hoja,
            DERECHO,
            (x, 1700 - alto),
            Letra::Normal,
            800,
            numero,
        );
    }
    hoja.finish().into_vec()
}

fn escribir(
    hoja: &mut Content,
    [coseno, seno, menos_seno]: [f32; 3],
    (x, y): (i32, i32),
    letra: Letra,
    tamano: i32,
    texto: &str,
) {
    // Lo que se lee del XML ya es ISO-8859-1.
    let bytes = a_latin1(texto).unwrap_or_default();
    hoja.begin_text()
        .set_font(letra.nombre(), tamano as f32)
        .set_text_rendering_mode(TextRenderingMode::Fill)
        .set_text_matrix([coseno, seno, menos_seno, coseno, x as f32, y as f32])
        .show(Str(&bytes))
        .end_text();
}

/// Un bit por punto, con 1 en lo blanco. Cada fila del timbre mide 3 módulos de alto.
fn imagen_de(modulos: &[Vec<bool>]) -> (usize, usize, Vec<u8>) {
    let ancho = modulos.first().map_or(0, Vec::len) * PUNTOS;
    let alto_de_fila = 3 * PUNTOS;
    let mut puntos = Vec::new();
    for fila in modulos {
        let mut bytes = vec![0xFF_u8; ancho.div_ceil(8)];
        for x in (0..ancho).filter(|x| fila[x / PUNTOS]) {
            bytes[x / 8] &= !(0x80 >> (x % 8));
        }
        puntos.extend(bytes.repeat(alto_de_fila));
    }
    (ancho, modulos.len() * alto_de_fila, puntos)
}

/// Milésimas del tamaño que ocupa cada letra: de 0x20 a 0x7E y de 0xA0 a 0xFF. Medidas de
/// Liberation Sans, hecha para calzar con Helvetica. Sirven solo para cortar y alinear.
const NORMAL: [u16; 191] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 552, 400, 549, 333,
    333, 333, 576, 537, 333, 333, 333, 365, 556, 834, 834, 834, 611, 667, 667, 667, 667, 667, 667,
    1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778,
    722, 722, 722, 722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556,
    278, 278, 278, 278, 556, 556, 556, 556, 556, 556, 556, 549, 611, 556, 556, 556, 556, 500, 556,
    500,
];
const NEGRITA: [u16; 191] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 552, 400, 549, 333,
    333, 333, 576, 556, 333, 333, 333, 365, 556, 834, 834, 834, 611, 722, 722, 722, 722, 722, 722,
    1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778,
    722, 722, 722, 722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556,
    278, 278, 278, 278, 611, 611, 611, 611, 611, 611, 611, 549, 611, 611, 611, 611, 611, 556, 611,
    556,
];
