//! Los errores que ve la persona. Sección 7 del contrato.
use getfactura_domain::ErrorValidacion;
use getfactura_storage::ErrorAlmacen;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{mensaje}")]
pub struct ErrorMotor {
    pub codigo: &'static str,
    pub mensaje: String,
    /// Solo para el registro: nunca se muestra a la persona.
    pub detalle: Option<String>,
}

/// Código y mensaje de los errores que siempre dicen lo mismo.
pub mod avisos {
    pub type Aviso = (&'static str, &'static str);

    pub const JSON_INVALIDO: Aviso = ("json_invalido", "Los datos llegaron mal escritos.");
    pub const FALTA_CLAVE_REPETICION: Aviso = (
        "falta_clave_repeticion",
        "Falta la clave que evita hacer esto dos veces.",
    );
    pub const CLAVE_REPETICION_INVALIDA: Aviso = (
        "clave_repeticion_invalida",
        "La clave que evita hacer esto dos veces debe tener de 1 a 64 caracteres, sin espacios ni tildes.",
    );
    pub const CONSULTA_INVALIDA: Aviso = (
        "consulta_invalida",
        "La búsqueda no se entiende. Revisa la página y los filtros.",
    );
    pub const ROL_INSUFICIENTE: Aviso = (
        "rol_insuficiente",
        "Tu rol en esta empresa no permite hacer eso.",
    );
    pub const NO_ENCONTRADO: Aviso = ("no_encontrado", "No se encontró.");
    pub const DATOS_INVALIDOS: Aviso = (
        "datos_invalidos",
        "Falta un dato, sobra uno o alguno no tiene la forma esperada.",
    );
    pub const ERROR_INTERNO: Aviso = (
        "error_interno",
        "Algo falló en getfactura. Inténtalo de nuevo.",
    );
}

const SIN_ESPACIO: &str = "sin_espacio";
const DISCO_NO_RESPONDE: &str = "disco_no_responde";

impl ErrorMotor {
    /// El disco se llenó o no responde.
    pub fn es_del_disco(&self) -> bool {
        [SIN_ESPACIO, DISCO_NO_RESPONDE].contains(&self.codigo)
    }

    /// Para un pedido que escribe: si falló el disco, dice además qué pasó con lo último. El
    /// motor no lo sabe solo, porque antes de escribir también se lee.
    pub fn al_guardar(mut self) -> ErrorMotor {
        self.mensaje += match self.codigo {
            SIN_ESPACIO => " Lo último no quedó guardado.",
            // Si falla el último paso, al abrir de nuevo puede estar.
            DISCO_NO_RESPONDE => " No se sabe si lo último quedó guardado: vuelve a intentarlo.",
            _ => "",
        };
        self
    }

    pub(crate) fn interno(detalle: impl Into<String>) -> ErrorMotor {
        ErrorMotor {
            detalle: Some(detalle.into()),
            ..avisos::ERROR_INTERNO.into()
        }
    }
}

impl From<avisos::Aviso> for ErrorMotor {
    fn from((codigo, mensaje): avisos::Aviso) -> ErrorMotor {
        ErrorMotor {
            codigo,
            mensaje: mensaje.to_string(),
            detalle: None,
        }
    }
}

impl From<ErrorValidacion> for ErrorMotor {
    fn from(error: ErrorValidacion) -> ErrorMotor {
        ErrorMotor {
            codigo: error.codigo,
            mensaje: error.mensaje,
            detalle: None,
        }
    }
}

impl From<ErrorAlmacen> for ErrorMotor {
    fn from(error: ErrorAlmacen) -> ErrorMotor {
        use ErrorAlmacen as E;
        // Sin comodín: una variante nueva no compila hasta tener su código.
        let codigo = match &error {
            E::NoEncontrado => "no_encontrado",
            E::YaConfigurado => "ya_configurado",
            E::UsuarioOcupado => "usuario_ocupado",
            E::UsuarioNoExiste => "usuario_invalido",
            E::ClienteRepetido => "cliente_repetido",
            E::ClienteInvalido => "cliente_invalido",
            E::UltimoDueno => "ultimo_dueno",
            E::VersionDesactualizada => "version_desactualizada",
            E::ClaveConOtroCuerpo => "clave_repetida_con_otro_cuerpo",
            E::OtroPais => "pais_no_soportado",
            E::NoEditable => "borrador_no_editable",
            E::SinEspacio(detalle) | E::DiscoNoResponde(detalle) => {
                let lleno = matches!(error, E::SinEspacio(_));
                return ErrorMotor {
                    codigo: if lleno {
                        SIN_ESPACIO
                    } else {
                        DISCO_NO_RESPONDE
                    },
                    mensaje: error.to_string(),
                    detalle: Some(detalle.clone()),
                };
            }
            E::PlanillaInvalida(_) => "planilla_invalida",
            E::PlanillaCambio => "planilla_cambio",
            E::PlanillaRepetida => "planilla_repetida",
            E::EnPausa => "en_pausa",
            E::SinTerminar(detalle) | E::TestigoNoSeEscribe(detalle) => {
                let codigo = match error {
                    E::SinTerminar(_) => "sin_terminar",
                    _ => "testigo_no_se_escribe",
                };
                return ErrorMotor {
                    codigo,
                    mensaje: error.to_string(),
                    detalle: Some(detalle.clone()),
                };
            }
            E::Invalido(dato) => return dato.clone().into(),
            E::BaseNormal => "base_normal",
            E::SinFolios(_) => "sin_folios",
            E::FoliosDeOtraEmpresa => "folios_de_otra_empresa",
            E::IdentificadorConFolios => "identificador_con_folios",
            E::TestigoNoSeLee => "testigo_no_se_lee",
            E::LlaveNoSirve(_) => "llave_no_sirve",
            E::NoSeEnvia(_) => "no_se_envia",
            E::MontoNoCalza(_) => "monto_no_calza",
            // Son de abrir o respaldar, y ahí se explican. `NoSePuede` puede traer una ruta.
            E::BaseMasNueva { .. }
            | E::NoEsGetfactura
            | E::EnUso
            | E::DestinoExiste
            | E::RespaldoDanado
            | E::NoSePuede(_)
            | E::Interno(_) => return ErrorMotor::interno(error.to_string()),
        };
        ErrorMotor {
            codigo,
            mensaje: error.to_string(),
            detalle: None,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use getfactura_fiscal::Tipo;

    /// Los que la persona puede resolver no quedan como falla interna.
    #[test]
    fn cada_error_de_un_documento_tiene_su_codigo() {
        use ErrorAlmacen as E;
        for (error, codigo) in [
            (
                E::PlanillaInvalida("Fila 7: falta.".into()),
                "planilla_invalida",
            ),
            (E::PlanillaCambio, "planilla_cambio"),
            (E::PlanillaRepetida, "planilla_repetida"),
            (E::EnPausa, "en_pausa"),
            (E::SinTerminar("x".into()), "sin_terminar"),
            (E::BaseNormal, "base_normal"),
            (E::SinFolios(Tipo::Boleta), "sin_folios"),
            (E::FoliosDeOtraEmpresa, "folios_de_otra_empresa"),
            (E::IdentificadorConFolios, "identificador_con_folios"),
            (E::TestigoNoSeLee, "testigo_no_se_lee"),
            (E::TestigoNoSeEscribe("x".into()), "testigo_no_se_escribe"),
            (E::LlaveNoSirve("La llave no sirve."), "llave_no_sirve"),
            (E::NoSeEnvia("Ya salió."), "no_se_envia"),
            (E::MontoNoCalza("No calza.".into()), "monto_no_calza"),
        ] {
            let mensaje = error.to_string();
            let error = ErrorMotor::from(error);
            assert_eq!((error.codigo, error.mensaje), (codigo, mensaje));
        }
        // Puede traer una ruta del equipo: va al registro y no a la persona.
        let error = ErrorMotor::from(E::NoSePuede("/casa/ana".into()));
        assert_eq!(error.codigo, "error_interno");
        assert!(!error.mensaje.contains("ana"));
        assert_eq!(error.detalle.as_deref(), Some("/casa/ana"));
    }
}
