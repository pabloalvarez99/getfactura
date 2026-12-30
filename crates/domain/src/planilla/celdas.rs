//! Del texto a filas y celdas, con las comillas como en Excel.

use std::borrow::Cow;

pub(super) struct Fila<'a> {
    /// Contada como en Excel: una fila con saltos de línea adentro es una sola.
    pub numero: u32,
    pub celdas: Vec<Cow<'a, str>>,
    /// La primera celda con las comillas malas, y qué tiene.
    pub mala: Option<(usize, &'static str)>,
}

pub(super) struct Filas<'a> {
    resto: &'a str,
    separador: char,
    numero: u32,
}

impl<'a> Filas<'a> {
    pub fn nuevas(texto: &'a str, separador: char) -> Self {
        Filas {
            resto: texto,
            separador,
            numero: 0,
        }
    }

    /// Lo que hay hasta el próximo separador o fin de línea, sin sacarlo.
    fn hasta_el_corte(&self) -> &'a str {
        let corte = self.resto.find([self.separador, '\n']);
        &self.resto[..corte.unwrap_or(self.resto.len())]
    }

    fn celda(&mut self) -> (Cow<'a, str>, Option<&'static str>) {
        if let Some(adentro) = self.resto.strip_prefix('"') {
            return self.con_comillas(adentro);
        }
        let celda = self.hasta_el_corte();
        self.resto = &self.resto[celda.len()..];
        let problema = celda.contains('"').then_some(
            "hay una comilla suelta. Guarda la planilla otra vez desde Excel, o quítala.",
        );
        (celda.into(), problema)
    }

    fn con_comillas(&mut self, adentro: &'a str) -> (Cow<'a, str>, Option<&'static str>) {
        let mut desde = 0;
        let cierre = loop {
            let Some(comilla) = adentro[desde..].find('"').map(|i| desde + i) else {
                self.resto = "";
                let problema = "hay una comilla sin cerrar. Guarda la planilla otra vez desde \
                                Excel, o quítala.";
                return ("".into(), Some(problema));
            };
            if !adentro[comilla + 1..].starts_with('"') {
                break comilla;
            }
            desde = comilla + 2;
        };
        let mut celda = Cow::from(&adentro[..cierre]);
        for (viejo, nuevo) in [("\"\"", "\""), ("\r\n", "\n")] {
            if celda.contains(viejo) {
                celda = celda.replace(viejo, nuevo).into();
            }
        }
        self.resto = &adentro[cierre + 1..];
        let sobra = self.hasta_el_corte();
        self.resto = &self.resto[sobra.len()..];
        let problema = (!matches!(sobra, "" | "\r")).then_some(
            "hay texto después de cerrar las comillas. Guarda la planilla otra vez desde Excel, \
             o quita la comilla.",
        );
        (celda, problema)
    }
}

impl<'a> Iterator for Filas<'a> {
    type Item = Fila<'a>;

    fn next(&mut self) -> Option<Fila<'a>> {
        if self.resto.is_empty() {
            return None;
        }
        self.numero += 1;
        let mut fila = Fila {
            numero: self.numero,
            celdas: Vec::new(),
            mala: None,
        };
        loop {
            let (celda, problema) = self.celda();
            if let (None, Some(problema)) = (fila.mala, problema) {
                fila.mala = Some((fila.celdas.len(), problema));
            }
            fila.celdas.push(celda);
            let Some(resto) = self.resto.strip_prefix(self.separador) else {
                break;
            };
            self.resto = resto;
        }
        self.resto = self.resto.strip_prefix('\n').unwrap_or(self.resto);
        Some(fila)
    }
}
