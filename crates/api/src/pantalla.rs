//! La pantalla, dentro del binario. Solo la lista de la sección 8 del contrato.
use axum::http::header;
use axum::routing::get;

use crate::servidor::Ruta;

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const SVG: &str = "image/svg+xml";

const ARCHIVOS: [(&str, &str, &[u8]); 6] = [
    ("/", HTML, include_bytes!("../ui/index.html")),
    ("/estilos.css", CSS, include_bytes!("../ui/estilos.css")),
    ("/app.js", JS, include_bytes!("../ui/app.js")),
    ("/api.js", JS, include_bytes!("../ui/api.js")),
    ("/formato.js", JS, include_bytes!("../ui/formato.js")),
    ("/icono.svg", SVG, include_bytes!("../ui/icono.svg")),
];

pub fn rutas() -> impl Iterator<Item = Ruta> {
    ARCHIVOS.into_iter().map(|(ruta, tipo, contenido)| {
        let responder = move || async move { ([(header::CONTENT_TYPE, tipo)], contenido) };
        (ruta.to_string(), get(responder))
    })
}

pub fn es_de_pantalla(ruta: &str) -> bool {
    ARCHIVOS.iter().any(|(propia, ..)| *propia == ruta)
}
