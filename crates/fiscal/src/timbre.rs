use rsa::PrivateKey;
use rsa::rand_core::CryptoRng;

use crate::ErrorFiscal;
use crate::documento::MARCA_ITEM;
use crate::llave::firmar_sha1;
use crate::xml::{a_base64, a_latin1, escapar};

/// Los bytes que caben en el PDF417 de las dos hojas, con corrección de nivel 5.
pub(crate) const MAXIMO: usize = 1028;
/// Lo que rodea al `<DD>`: etiquetas y una firma de 512 bits en base64.
const ALREDEDOR: usize = 150;

/// Los datos del timbre. Los textos van sin escapar y ya cortados en 40 letras.
pub(crate) struct Datos<'a> {
    pub rut_emisor: &'a str,
    pub tipo: u32,
    pub folio: u32,
    pub fecha: &'a str,
    pub rut_receptor: &'a str,
    pub receptor: &'a str,
    pub total: &'a str,
    pub primer_item: &'a str,
    /// El `<CAF>` tal cual.
    pub caf: &'a str,
    pub ahora: &'a str,
}

impl Datos<'_> {
    /// El texto que se firma: sin nada entre las etiquetas.
    fn texto(&self) -> String {
        format!(
            "<DD><RE>{}</RE><TD>{}</TD><F>{}</F><FE>{}</FE><RR>{}</RR><RSR>{}</RSR>\
             <MNT>{}</MNT><IT1>{}</IT1>{}<TSTED>{}</TSTED></DD>",
            self.rut_emisor,
            self.tipo,
            self.folio,
            self.fecha,
            self.rut_receptor,
            escapar(self.receptor),
            self.total,
            escapar(self.primer_item),
            self.caf,
            self.ahora,
        )
    }

    /// Acorta el cliente y después el ítem, por letras enteras, solo si el timbre no cabe.
    /// La marca del ítem no se toca.
    ///
    /// SIN CONFIRMAR: que el SII admita menos de 40 letras cuando hay más.
    fn acortar(&mut self) -> Result<String, ErrorFiscal> {
        loop {
            let texto = self.texto();
            // Una letra es un byte en ISO-8859-1.
            if texto.chars().count() + ALREDEDOR <= MAXIMO {
                return Ok(texto);
            }
            if self.receptor.chars().count() > 1 {
                self.receptor = sin_la_ultima(self.receptor);
            } else if self.primer_item.len() > MARCA_ITEM.len() {
                self.primer_item = sin_la_ultima(self.primer_item);
            } else {
                return Err(ErrorFiscal::Documento("su timbre no cabe"));
            }
        }
    }

    /// El `<TED>`, en una sola línea para que se pueda revisar tal como está.
    pub(crate) fn timbrar(
        mut self,
        llave: &PrivateKey,
        azar: &mut impl CryptoRng,
    ) -> Result<String, ErrorFiscal> {
        let dd = self.acortar()?;
        let firma = firmar_sha1(llave, &a_latin1(&dd).ok_or(ErrorFiscal::Letras)?, azar)?;
        let firma = a_base64(&firma);
        Ok(format!(
            "<TED version=\"1.0\">{dd}<FRMT algoritmo=\"SHA1withRSA\">{firma}</FRMT></TED>"
        ))
    }
}

fn sin_la_ultima(texto: &str) -> &str {
    let mut letras = texto.chars();
    letras.next_back();
    letras.as_str()
}

#[cfg(test)]
mod pruebas {
    use rsa::{BoxedUint, PublicKey};

    use super::Datos;
    use crate::llave::calza_sha1;
    use crate::xml::{a_latin1, dentro, desde_base64, desde_latin1};

    /// Los archivos del SII no van en el repositorio: se bajan de su sitio y se comprueba su suma.
    fn bajar_del_sii() {
        static UNA_VEZ: std::sync::Once = std::sync::Once::new();
        UNA_VEZ.call_once(|| {
            let guion = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../herramientas/bajar-sii.py");
            let salida = std::process::Command::new("python3")
                .arg("-I")
                .arg(guion)
                .status();
            assert!(
                salida.is_ok_and(|s| s.success()),
                "faltan los archivos del SII y no se pudieron bajar (lo de arriba dice por qué): esta prueba no pasa sin ellos"
            );
        });
    }

    /// El ejemplo del SII: su firma calza con el texto que armamos nosotros.
    #[test]
    fn el_timbre_oficial_calza_con_nuestro_texto() {
        bajar_del_sii();
        let ruta = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/oficial/F60T33-timbre.xml"
        );
        let oficial = desde_latin1(&std::fs::read(ruta).expect("timbre del SII"));
        let plano: String = oficial.lines().map(str::trim).collect();
        let caf = dentro(&plano, "IT1").expect("primer ítem");
        assert_eq!(caf, "Parlantes Multimedia 180W.");
        let inicio = plano.find("<CAF").expect("caf");
        let fin = plano.find("</CAF>").expect("caf") + "</CAF>".len();
        let datos = Datos {
            rut_emisor: "97975000-5",
            tipo: 33,
            folio: 60,
            fecha: "2003-10-13",
            rut_receptor: "77777777-7",
            receptor: "EMPRESA  LTDA",
            total: "119000",
            primer_item: "Parlantes Multimedia 180W.",
            caf: &plano[inicio..fin],
            ahora: "2003-10-13T09:33:20",
        };
        let numero = |etiqueta| {
            let bytes = dentro(&plano, etiqueta).and_then(desde_base64);
            BoxedUint::from_be_slice_vartime(&bytes.expect("base64"))
        };
        // 512 bits: se lee solo para revisar este ejemplo.
        let llave = PublicKey::new_with_size_limits(numero("M"), numero("E"), 512..=512)
            .expect("llave del ejemplo");
        let (_, firma) = plano
            .split_once("<FRMT algoritmo=\"SHA1withRSA\">")
            .expect("firma");
        let firma = desde_base64(firma.split_once('<').expect("firma").0).expect("base64");
        let texto = a_latin1(&datos.texto()).expect("latin1");
        assert!(calza_sha1(&llave, &texto, &firma));

        let otro = Datos {
            total: "119001",
            ..datos
        };
        let texto = a_latin1(&otro.texto()).expect("latin1");
        assert!(!calza_sha1(&llave, &texto, &firma));
    }
}
