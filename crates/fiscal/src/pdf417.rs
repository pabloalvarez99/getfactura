//! PDF417 como lo pide el SII: modo binario, corrección de nivel 5 y sin truncar.

use crate::patrones::PATRONES;

const NIVEL: usize = 5;
/// Palabras de corrección del nivel 5.
const CORRECCION: usize = 64;
/// Las palabras van del 0 al 928.
const BASE: u32 = 929;
/// Pasan a modo binario: la primera, si los bytes son múltiplo de 6.
const BINARIO_JUSTO: u32 = 924;
const BINARIO: u32 = 901;
const RELLENO: u32 = 900;
/// Barra y espacio de los bordes, y su largo en módulos.
const INICIO: (u32, u32) = (0b1_1111_1110_1010_1000, 17);
const FIN: (u32, u32) = (0b11_1111_1010_0010_1001, 18);

/// Las filas del código, con `true` en los módulos negros. `None` si los datos no caben.
///
/// Se completa con relleno hasta `filas_minimas`.
pub(crate) fn codificar(
    datos: &[u8],
    columnas: usize,
    filas_minimas: usize,
) -> Option<Vec<Vec<bool>>> {
    let mut palabras = binario(datos);
    // Una más: la primera dice cuántas van antes de la corrección.
    let filas = (palabras.len() + 1 + CORRECCION)
        .div_ceil(columnas)
        .max(filas_minimas);
    let total = filas * columnas;
    if filas > 90 || total >= BASE as usize {
        return None;
    }
    let largo = total - CORRECCION;
    palabras.insert(0, u32::try_from(largo).ok()?);
    palabras.resize(largo, RELLENO);
    palabras.extend(correccion(&palabras));

    let armar = |(fila, palabras): (usize, &[u32])| {
        let grupo = fila % 3;
        let [izquierda, derecha] = indicadores(fila, filas, columnas);
        let mut modulos = Vec::with_capacity(17 * columnas + 69);
        let mut poner = |(patron, largo): (u32, u32)| {
            modulos.extend((0..largo).rev().map(|n| patron >> n & 1 == 1));
        };
        poner(INICIO);
        for palabra in [&[izquierda], palabras, &[derecha]].concat() {
            poner((PATRONES[grupo][palabra as usize], 17));
        }
        poner(FIN);
        modulos
    };
    Some(palabras.chunks(columnas).enumerate().map(armar).collect())
}

/// Cada 6 bytes, 5 palabras en base 900. Los que sobran, una palabra cada uno.
fn binario(datos: &[u8]) -> Vec<u32> {
    let justo = datos.len().is_multiple_of(6);
    let mut palabras = vec![if justo { BINARIO_JUSTO } else { BINARIO }];
    let grupos = datos.chunks_exact(6);
    let sobra = grupos.remainder();
    for grupo in grupos {
        let numero = grupo.iter().fold(0, |n, byte| n << 8 | u64::from(*byte));
        let cifra = |lugar| (numero / 900_u64.pow(lugar) % 900) as u32;
        palabras.extend((0..5).rev().map(cifra));
    }
    palabras.extend(sobra.iter().copied().map(u32::from));
    palabras
}

/// Reed-Solomon sobre los restos de 929, con raíces 3, 3², … 3⁶⁴.
fn correccion(palabras: &[u32]) -> Vec<u32> {
    // Coeficientes del polinomio generador, del mayor al menor y sin el primero, que es 1.
    let mut generador = vec![0; CORRECCION];
    let mut raiz = 1;
    for grado in 0..CORRECCION {
        raiz = raiz * 3 % BASE;
        for lugar in (0..=grado).rev() {
            let anterior = if lugar == 0 { 1 } else { generador[lugar - 1] };
            generador[lugar] = (generador[lugar] + (BASE - raiz) * anterior) % BASE;
        }
    }
    let mut resto = vec![0; CORRECCION];
    for palabra in palabras {
        let factor = (palabra + resto[0]) % BASE;
        resto.rotate_left(1);
        resto[CORRECCION - 1] = 0;
        for (valor, coeficiente) in resto.iter_mut().zip(&generador) {
            *valor = (*valor + (BASE - factor) * coeficiente) % BASE;
        }
    }
    resto.iter().map(|valor| (BASE - valor) % BASE).collect()
}

/// Las palabras de los lados: entre tres filas dicen cuántas filas, columnas y nivel hay.
fn indicadores(fila: usize, filas: usize, columnas: usize) -> [u32; 2] {
    let alto = (filas - 1) / 3;
    let nivel = NIVEL * 3 + (filas - 1) % 3;
    let ancho = columnas - 1;
    let lados = match fila % 3 {
        0 => [alto, ancho],
        1 => [nivel, alto],
        _ => [ancho, nivel],
    };
    lados.map(|lado| (fila / 3 * 30 + lado) as u32)
}

#[cfg(test)]
mod pruebas {
    use rxing::common::HybridBinarizer;
    use rxing::pdf417::PDF417Reader;
    use rxing::{BinaryBitmap, Luma8Source, Reader};

    use super::codificar;
    use crate::timbre::MAXIMO;
    use crate::xml::desde_latin1;

    /// Lo dibuja con 3 puntos por módulo y margen, y lo lee otro programa.
    fn leer(filas: &[Vec<bool>]) -> Result<String, String> {
        let (margen, punto) = (30, 3);
        let ancho = filas[0].len() * punto + 2 * margen;
        let alto = filas.len() * 3 * punto + 2 * margen;
        let mut imagen = vec![255; ancho * alto];
        for y in 0..alto - 2 * margen {
            for x in 0..ancho - 2 * margen {
                if filas[y / (3 * punto)][x / punto] {
                    imagen[(y + margen) * ancho + x + margen] = 0;
                }
            }
        }
        let fuente = Luma8Source::new(imagen, ancho as u32, alto as u32).expect("imagen");
        PDF417Reader::new()
            .decode(&mut BinaryBitmap::new(HybridBinarizer::new(fuente)))
            .map(|leido| leido.getText().to_string())
            .map_err(|error| error.to_string())
    }

    fn datos(largo: usize) -> Vec<u8> {
        (0..largo).map(|n| (n * 37 % 256) as u8).collect()
    }

    #[test]
    fn otro_programa_lee_cualquier_byte_y_largo() {
        let mut fallas = Vec::new();
        for (columnas, minimas) in [(21, 34), (13, 40)] {
            for largo in [1, 6, 255, 256, 257, 258, 259, 260, 834, 1028, MAXIMO] {
                let datos = datos(largo);
                let filas = codificar(&datos, columnas, minimas).expect("cabe");
                assert!(filas.len() >= minimas);
                assert!(filas.iter().all(|f| f.len() == 17 * columnas + 69));
                if leer(&filas) != Ok(desde_latin1(&datos)) {
                    fallas.push((columnas, largo, leer(&filas)));
                }
            }
        }
        // El tope lo pone el papel angosto.
        assert!(codificar(&datos(MAXIMO + 1), 13, 40).is_none());
        assert!(fallas.is_empty(), "{fallas:?}");
    }

    /// El nivel 5 repone hasta 32 palabras cambiadas.
    #[test]
    fn se_lee_aunque_este_manchado() {
        let datos = datos(900);
        let mut filas = codificar(&datos, 21, 34).expect("cabe");
        for fila in &mut filas[10..14] {
            // 7 palabras por fila, lejos de los bordes.
            fila[17 * 6..17 * 13].fill(false);
        }
        assert_eq!(leer(&filas), Ok(desde_latin1(&datos)));
    }
}
