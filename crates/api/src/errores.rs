//! La única forma de error de la API. Sección 7 del contrato.
use std::borrow::Cow;
use std::time::Duration;

use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use getfactura_motor::ErrorMotor;
use getfactura_motor::avisos::{self, Aviso};
use serde::Serialize;

pub struct ErrorApi {
    codigo: &'static str,
    mensaje: Cow<'static, str>,
    /// Segundos para `Retry-After`.
    espera: Option<u64>,
    del_disco: Option<DelDisco>,
}

/// Va con la respuesta, sin salir a la red: si el pedido escribía, falta decir si quedó guardado.
#[derive(Clone)]
struct DelDisco(ErrorMotor);

/// Para las rutas que cambian los datos.
pub async fn decir_si_quedo_guardado(peticion: Request, siguiente: Next) -> Response {
    let mut respuesta = siguiente.run(peticion).await;
    match respuesta.extensions_mut().remove::<DelDisco>() {
        Some(DelDisco(error)) => ErrorApi::del_motor(error.al_guardar()).into_response(),
        None => respuesta,
    }
}

impl ErrorApi {
    const fn nuevo((codigo, mensaje): Aviso) -> ErrorApi {
        ErrorApi {
            codigo,
            mensaje: Cow::Borrowed(mensaje),
            espera: None,
            del_disco: None,
        }
    }

    pub fn con_mensaje(codigo: &'static str, mensaje: String) -> ErrorApi {
        ErrorApi {
            codigo,
            mensaje: Cow::Owned(mensaje),
            espera: None,
            del_disco: None,
        }
    }

    /// El detalle no sigue de aquí: ya se registró.
    pub fn del_motor(error: ErrorMotor) -> ErrorApi {
        let del_disco = error.es_del_disco().then(|| DelDisco(error.clone()));
        ErrorApi {
            del_disco,
            ..ErrorApi::con_mensaje(error.codigo, error.mensaje)
        }
    }

    pub fn demasiados_intentos(falta: Duration) -> ErrorApi {
        let segundos = falta.as_millis().div_ceil(1000) as u64;
        ErrorApi {
            espera: Some(segundos),
            ..ErrorApi::con_mensaje(
                "demasiados_intentos",
                format!("Demasiados intentos seguidos. Espera {segundos} segundos."),
            )
        }
    }

    pub const JSON_INVALIDO: ErrorApi = ErrorApi::nuevo(avisos::JSON_INVALIDO);
    pub const HOST_NO_PERMITIDO: ErrorApi = ErrorApi::nuevo((
        "host_no_permitido",
        "Abre getfactura con la dirección que muestra el programa.",
    ));
    pub const ORIGEN_NO_PERMITIDO: ErrorApi = ErrorApi::nuevo((
        "origen_no_permitido",
        "Esta acción solo se puede hacer desde la pantalla de getfactura.",
    ));
    pub const RUTA_NO_EXISTE: ErrorApi =
        ErrorApi::nuevo(("ruta_no_existe", "Esta dirección no existe en getfactura."));
    pub const METODO_NO_PERMITIDO: ErrorApi = ErrorApi::nuevo((
        "metodo_no_permitido",
        "Esta dirección no acepta esa acción.",
    ));
    pub const CUERPO_MUY_GRANDE: ErrorApi = ErrorApi::nuevo((
        "cuerpo_muy_grande",
        "Son demasiados datos juntos. El máximo es 256 KiB.",
    ));
    pub const PLANILLA_MUY_GRANDE: ErrorApi = ErrorApi::nuevo((
        "cuerpo_muy_grande",
        "La planilla es demasiado grande. El máximo es 2 MB.",
    ));
    pub const CONSULTA_INVALIDA: ErrorApi = ErrorApi::nuevo(avisos::CONSULTA_INVALIDA);
    pub const SESION_REQUERIDA: ErrorApi = ErrorApi::nuevo((
        "sesion_requerida",
        "Entra con tu usuario y tu clave para seguir.",
    ));
    pub const CREDENCIALES_INVALIDAS: ErrorApi = ErrorApi::nuevo((
        "credenciales_invalidas",
        "El usuario o la clave no son correctos.",
    ));
    pub const NO_ENCONTRADO: ErrorApi = ErrorApi::nuevo(avisos::NO_ENCONTRADO);
    pub const TIPO_NO_SOPORTADO: ErrorApi = ErrorApi::nuevo((
        "tipo_no_soportado",
        "Los datos deben enviarse como application/json.",
    ));
    pub const ERROR_INTERNO: ErrorApi = ErrorApi::nuevo(avisos::ERROR_INTERNO);
    pub const BASE_NO_DISPONIBLE: ErrorApi = ErrorApi::nuevo((
        "base_no_disponible",
        "No se puede usar la base de datos. Cierra getfactura y vuelve a abrirlo.",
    ));
}

/// El único lugar que da su número a cada código. Los que no están son datos por corregir.
fn estado_de(codigo: &str) -> StatusCode {
    match codigo {
        "json_invalido"
        | "falta_clave_repeticion"
        | "clave_repeticion_invalida"
        | "consulta_invalida" => StatusCode::BAD_REQUEST,
        "sesion_requerida" | "credenciales_invalidas" => StatusCode::UNAUTHORIZED,
        "host_no_permitido"
        | "origen_no_permitido"
        | "rol_insuficiente"
        | "reanudar_en_el_equipo" => StatusCode::FORBIDDEN,
        "ruta_no_existe" | "no_encontrado" => StatusCode::NOT_FOUND,
        "metodo_no_permitido" => StatusCode::METHOD_NOT_ALLOWED,
        "ya_configurado"
        | "usuario_ocupado"
        | "cliente_repetido"
        | "version_desactualizada"
        | "clave_repetida_con_otro_cuerpo"
        | "transicion_no_permitida"
        | "borrador_no_editable"
        | "borrador_incompleto"
        | "ultimo_dueno"
        | "clave_repetida"
        | "en_pausa"
        | "base_normal"
        | "sin_folios"
        | "folios_de_otra_empresa"
        | "llave_no_sirve"
        | "testigo_no_se_lee"
        | "testigo_no_se_escribe"
        | "identificador_con_folios"
        | "planilla_cambio"
        | "planilla_repetida" => StatusCode::CONFLICT,
        "cuerpo_muy_grande" => StatusCode::PAYLOAD_TOO_LARGE,
        "tipo_no_soportado" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "demasiados_intentos" => StatusCode::TOO_MANY_REQUESTS,
        "error_interno" => StatusCode::INTERNAL_SERVER_ERROR,
        "base_no_disponible" => StatusCode::SERVICE_UNAVAILABLE,
        "sin_espacio" | "disco_no_responde" | "sin_terminar" => StatusCode::INSUFFICIENT_STORAGE,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

#[derive(Serialize)]
struct Cuerpo {
    error: Detalle,
}

#[derive(Serialize)]
struct Detalle {
    code: &'static str,
    message: Cow<'static, str>,
}

impl IntoResponse for ErrorApi {
    fn into_response(self) -> Response {
        let del_disco = self.del_disco.map(Extension);
        let error = Detalle {
            code: self.codigo,
            message: self.mensaje,
        };
        let espera = self
            .espera
            .map(|segundos| [(header::RETRY_AFTER, segundos.to_string())]);
        (
            estado_de(self.codigo),
            del_disco,
            espera,
            Json(Cuerpo { error }),
        )
            .into_response()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// La tabla de la sección 7 del contrato, código por código.
    #[test]
    fn cada_codigo_lleva_el_numero_del_contrato() {
        let contrato = include_str!("../../../docs/contrato.md");
        let mut vistos = 0;
        for linea in contrato.lines() {
            let partes: Vec<_> = linea.split('|').map(str::trim).collect();
            let [_, numero, codigos, _] = partes[..] else {
                continue;
            };
            let Ok(numero) = numero.parse::<u16>() else {
                continue;
            };
            // Entre paréntesis hay aclaraciones, no códigos.
            for trozo in codigos.split(", ") {
                let Some(codigo) = trozo.strip_prefix('`').and_then(|t| t.split('`').next()) else {
                    continue;
                };
                assert_eq!(estado_de(codigo), numero, "{codigo}");
                vistos += 1;
            }
        }
        assert_eq!(vistos, 50);
    }

    /// Los de la sección 2 del contrato de planillas.
    #[test]
    fn cada_error_de_una_planilla_tiene_su_numero() {
        let contrato = include_str!("../../../docs/contrato-planillas.md");
        let nuevos = "Errores nuevos: `planilla_invalida` (422, el primero de la lista, al crear), \
                      `planilla_cambio` y `planilla_repetida` (409).";
        assert!(contrato.contains(nuevos), "cambió el contrato");
        for (codigo, numero) in [
            ("planilla_invalida", 422),
            ("planilla_cambio", 409),
            ("planilla_repetida", 409),
        ] {
            assert_eq!(estado_de(codigo), numero, "{codigo}");
        }
    }

    /// Los de la sección 9 del contrato fiscal, que da el número de algunos.
    #[test]
    fn cada_error_de_los_documentos_tiene_su_numero() {
        let contrato = include_str!("../../../docs/contrato-fiscal.md");
        let (_, propios) = contrato.split_once("**Errores propios:**").expect("lista");
        let (propios, _) = propios.split_once('\n').expect("lista");
        let del_contrato = propios.split('`').skip(1).step_by(2);
        // También nombra un campo, `confirmar: false`.
        let del_contrato = del_contrato
            .filter(|nombre| !nombre.contains(':'))
            .collect::<Vec<_>>();
        let numeros = [
            ("base_normal", 409),
            ("sin_folios", 409),
            ("folios_de_otra_empresa", 409),
            ("llave_no_sirve", 409),
            ("en_pausa", 409),
            ("reanudar_en_el_equipo", 403),
            ("folios_sin_responder", 422),
            ("testigo_no_se_lee", 409),
            ("testigo_no_se_escribe", 409),
            ("clave_repetida", 409),
            ("identificador_con_folios", 409),
            ("sin_terminar", 507),
            ("monto_no_calza", 422),
        ];
        assert_eq!(numeros.map(|(codigo, _)| codigo).to_vec(), del_contrato);
        for (codigo, numero) in numeros {
            assert_eq!(estado_de(codigo), numero, "{codigo}");
        }
    }
}
