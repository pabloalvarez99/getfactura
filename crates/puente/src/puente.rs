//! Lo que hace el puente, sin punteros: entiende el pedido, llama al motor y escribe el JSON.
use std::cell::Cell;
use std::ffi::CStr;
use std::fmt::Display;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};
use std::time::{SystemTime, UNIX_EPOCH};

use getfactura_domain::Accion::Ver;
use getfactura_motor::{
    self as motor, Acceso, Archivo, Clave, ErrorMotor, Motor, a_base64, ahora_local, avisos,
    leer_json, presente,
};
use getfactura_storage::{Almacen, ErrorAlmacen, Llavero};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Number, json};

/// Una base abierta con su cuenta local. La cuenta nunca sale de aquí.
pub struct Getfactura {
    motor: Motor,
    usuario: String,
    /// Si es la base de los documentos de prueba.
    prueba: bool,
}

// Swift la usa desde varios hilos y el compilador no lo ve a través de un puntero.
const _: fn() = || {
    fn entre_hilos<T: Send + Sync>() {}
    entre_hilos::<Getfactura>();
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pedido<'a> {
    accion: String,
    #[serde(borrow)]
    datos: &'a RawValue,
}

/// Los `datos` de cada acción: justo esos campos, ni más ni menos.
macro_rules! datos_de {
    ($($nombre:ident $(<$vida:lifetime>)? {
        $($(#[$nota:meta])* $campo:ident: $tipo:ty),*
    })*) => {
        $(
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct $nombre $(<$vida>)? {
                $($(#[$nota])* $campo: $tipo,)*
            }
        )*
    };
}

datos_de! {
    Inicio {}
    Calcular<'a> { pais: String, #[serde(borrow)] borrador: &'a RawValue }
    QuitarIva { pais: String, con_iva: String }
    Guardar<'a> {
        pais: String,
        #[serde(borrow)] borrador: &'a RawValue,
        #[serde(deserialize_with = "presente")] version: Option<i64>
    }
    Empezar<'a> { #[serde(borrow)] empresa: &'a RawValue, clave: String }
    VerEmpresa { empresa_id: String }
    EditarEmpresa<'a> { empresa_id: String, #[serde(borrow)] empresa: &'a RawValue }
    Clientes { empresa_id: String, buscar: String, pagina: Number }
    VerCliente { empresa_id: String, cliente_id: String }
    CrearCliente<'a> { empresa_id: String, #[serde(borrow)] cliente: &'a RawValue, clave: String }
    EditarCliente<'a> {
        empresa_id: String,
        cliente_id: String,
        #[serde(borrow)] cliente: &'a RawValue
    }
    CalcularBorrador<'a> { empresa_id: String, #[serde(borrow)] borrador: &'a RawValue }
    Borradores {
        empresa_id: String,
        #[serde(deserialize_with = "presente")] estado: Option<String>,
        buscar: String,
        pagina: Number
    }
    VerBorrador { empresa_id: String, borrador_id: String }
    CrearBorrador<'a> { empresa_id: String, #[serde(borrow)] borrador: &'a RawValue, clave: String }
    EditarBorrador<'a> {
        empresa_id: String,
        borrador_id: String,
        #[serde(borrow)] borrador: &'a RawValue
    }
    CambiarEstado<'a> {
        empresa_id: String,
        borrador_id: String,
        #[serde(borrow)] cambio: &'a RawValue
    }
    DeLaEmpresa { empresa_id: String }
    PedirFolios<'a> { empresa_id: String, #[serde(borrow)] pedido: &'a RawValue }
    GuardarActividades<'a> { empresa_id: String, #[serde(borrow)] actividades: &'a RawValue }
    Emitir<'a> { empresa_id: String, #[serde(borrow)] documento: &'a RawValue, clave: String }
    Documentos { empresa_id: String, pagina: Number }
    VerDocumento { empresa_id: String, documento_id: String }
    DocumentoPdf { empresa_id: String, documento_id: String, hoja: String, cedible: bool }
    Reanudar<'a> { empresa_id: String, #[serde(borrow)] reanudacion: &'a RawValue }
    RevisarPlanilla<'a> { empresa_id: String, #[serde(borrow)] planilla: &'a RawValue }
    CrearDePlanilla<'a> {
        empresa_id: String,
        #[serde(borrow)] planilla: &'a RawValue,
        clave: String
    }
    DescartarPlanilla { empresa_id: String, planilla_id: String }
    Respaldar { archivo: PathBuf }
    VerResumen {}
}

/// Las acciones que cambian los datos.
const ESCRIBEN: [&str; 15] = [
    "guardar",
    "empezar",
    "editar_empresa",
    "crear_cliente",
    "editar_cliente",
    "crear_borrador",
    "editar_borrador",
    "cambiar_estado",
    "crear_de_planilla",
    "descartar_planilla",
    "pedir_folios",
    "crear_certificado",
    "guardar_actividades",
    "emitir",
    "reanudar",
];

/// Las que existen solo en una base de prueba.
const DE_PRUEBA: [&str; 11] = [
    "folios",
    "pedir_folios",
    "crear_certificado",
    "actividades",
    "guardar_actividades",
    "emitir",
    "documentos",
    "documento",
    "documento_xml",
    "documento_pdf",
    "reanudar",
];

/// El error ya viene en JSON.
pub fn abrir(base: Option<&CStr>) -> Result<Getfactura, String> {
    abrir_con(base, false, Almacen::abrir)
}

/// Sin las dos funciones del llavero no hay llavero.
pub fn abrir_prueba(
    base: Option<&CStr>,
    llavero: Option<Box<dyn Llavero>>,
) -> Result<Getfactura, String> {
    let Some(llavero) = llavero else {
        return Err(escribir_error(avisos::JSON_INVALIDO.into()));
    };
    abrir_con(base, true, |ruta| Almacen::abrir_prueba(ruta, llavero))
}

fn abrir_con(
    base: Option<&CStr>,
    prueba: bool,
    abrir: impl FnOnce(&Path) -> Result<Almacen, ErrorAlmacen>,
) -> Result<Getfactura, String> {
    let abierta = atrapar(|| {
        let ruta = Path::new(texto(base)?);
        let ahora = ahora();
        let almacen = abrir(ruta).map_err(no_abrio)?;
        // Lo vencido ya no vale aunque siga guardado: no poder borrarlo no impide abrir.
        if let Err(error) = almacen.limpiar(ahora) {
            registrar(format_args!("no se pudo borrar lo vencido: {error}"));
        }
        let motor = Motor::nuevo(Arc::new(almacen));
        let usuario = motor.cuenta_local(ahora)?.id;
        Ok(Getfactura {
            motor,
            usuario,
            prueba,
        })
    });
    abierta.map_err(|error| {
        let codigo = if error.es_del_disco() {
            "base_no_disponible"
        } else {
            error.codigo
        };
        escribir_error(ErrorMotor { codigo, ..error })
    })
}

pub fn pedir(app: Option<&Getfactura>, pedido: Option<&CStr>) -> String {
    let respuesta = atrapar(|| {
        let app = app.ok_or(avisos::JSON_INVALIDO)?;
        let pedido: Pedido = leer_json(texto(pedido)?.as_bytes())?;
        let guarda = ESCRIBEN.contains(&&*pedido.accion);
        let respuesta = app.atender(pedido);
        respuesta.map_err(|error| if guarda { error.al_guardar() } else { error })
    });
    respuesta.unwrap_or_else(escribir_error)
}

pub fn revisar_respaldo(base: Option<&CStr>, respaldo: Option<&CStr>) -> String {
    let respuesta = atrapar(|| {
        let (base, respaldo) = (texto(base)?, texto(respaldo)?);
        bien(motor::revisar_respaldo(respaldo.as_ref(), base.as_ref())?)
    });
    respuesta.unwrap_or_else(escribir_error)
}

pub fn recuperar_respaldo(base: Option<&CStr>, respaldo: Option<&CStr>) -> String {
    let respuesta = atrapar(|| {
        let (base, respaldo) = (texto(base)?, texto(respaldo)?);
        let hecho = motor::recuperar_respaldo(respaldo.as_ref(), base.as_ref(), ahora());
        bien(hecho?)
    });
    respuesta.unwrap_or_else(escribir_error)
}

#[allow(clippy::boxed_local)] // Llega de C en una caja y aquí se suelta.
pub fn cerrar(app: Box<Getfactura>) {
    let _ = atrapar(|| {
        drop(app);
        Ok(())
    });
}

impl Getfactura {
    fn atender(&self, pedido: Pedido) -> Result<String, ErrorMotor> {
        let (motor, yo) = (&self.motor, &*self.usuario);
        if !self.prueba && DE_PRUEBA.contains(&&*pedido.accion) {
            return Err(ErrorAlmacen::BaseNormal.into());
        }
        match &*pedido.accion {
            "inicio" => {
                let Inicio {} = datos(pedido.datos)?;
                let empresas = motor.empresas(yo)?.datos;
                let inicial = motor.borrador_inicial(yo)?;
                bien(json!({ "empresas": empresas, "inicial": inicial }))
            }
            "calcular" => {
                let Calcular { pais, borrador } = datos(pedido.datos)?;
                bien(motor.calcular_sin_empresa(&pais, cuerpo(borrador))?)
            }
            "quitar_iva" => {
                let QuitarIva { pais, con_iva } = datos(pedido.datos)?;
                bien(motor.quitar_iva(&pais, &con_iva)?)
            }
            "guardar" => {
                let pedido: Guardar = datos(pedido.datos)?;
                let cuerpo = cuerpo(pedido.borrador);
                bien(motor.guardar_inicial(yo, &pedido.pais, cuerpo, pedido.version, ahora())?)
            }
            "empezar" => {
                let Empezar { empresa, clave } = datos(pedido.datos)?;
                let empezado = motor.empezar(yo, cuerpo(empresa), Some(&clave), ahora())?;
                bien(empezado.valor)
            }
            "empresa" => {
                let VerEmpresa { empresa_id } = datos(pedido.datos)?;
                bien(motor.empresa(&self.acceso(&empresa_id)?)?)
            }
            "editar_empresa" => {
                let pedido: EditarEmpresa = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.editar_empresa(&acceso, cuerpo(pedido.empresa), ahora())?)
            }
            "clientes" => {
                let pedido: Clientes = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.clientes(&acceso, &pedido.buscar, pagina(pedido.pagina)?)?)
            }
            "cliente" => {
                let pedido: VerCliente = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.cliente(&acceso, &pedido.cliente_id)?)
            }
            "crear_cliente" => {
                let pedido: CrearCliente = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let clave = Clave {
                    ruta: &ruta(&pedido.empresa_id, "clientes"),
                    clave: Some(&pedido.clave),
                };
                let cliente = cuerpo(pedido.cliente);
                bien(motor.crear_cliente(&acceso, cliente, clave, ahora())?.valor)
            }
            "editar_cliente" => {
                let pedido: EditarCliente = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let cliente = cuerpo(pedido.cliente);
                bien(motor.editar_cliente(&acceso, &pedido.cliente_id, cliente, ahora())?)
            }
            "calcular_borrador" => {
                let pedido: CalcularBorrador = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.calcular(&acceso, cuerpo(pedido.borrador))?)
            }
            "borradores" => {
                let pedido: Borradores = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let estado = pedido.estado.as_deref();
                bien(motor.borradores(&acceso, estado, &pedido.buscar, pagina(pedido.pagina)?)?)
            }
            "borrador" => {
                let pedido: VerBorrador = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.borrador(&acceso, &pedido.borrador_id)?)
            }
            "crear_borrador" => {
                let pedido: CrearBorrador = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let clave = Clave {
                    ruta: &ruta(&pedido.empresa_id, "borradores"),
                    clave: Some(&pedido.clave),
                };
                let borrador = cuerpo(pedido.borrador);
                bien(
                    motor
                        .crear_borrador(&acceso, borrador, clave, ahora())?
                        .valor,
                )
            }
            "editar_borrador" => {
                let pedido: EditarBorrador = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let borrador = cuerpo(pedido.borrador);
                bien(motor.editar_borrador(&acceso, &pedido.borrador_id, borrador, ahora())?)
            }
            "cambiar_estado" => {
                let pedido: CambiarEstado = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let cambio = cuerpo(pedido.cambio);
                bien(motor.cambiar_estado(&acceso, &pedido.borrador_id, cambio, ahora())?)
            }
            "planilla_de_ejemplo" => {
                let DeLaEmpresa { empresa_id } = datos(pedido.datos)?;
                let ejemplo = motor.planilla_de_ejemplo(&self.acceso(&empresa_id)?)?;
                let Archivo { nombre, contenido } = ejemplo.archivo;
                bien(json!({
                    "nombre": nombre,
                    "contenido": a_base64(&contenido),
                    "rut_inventados": ejemplo.rut_inventados,
                }))
            }
            "revisar_planilla" => {
                let pedido: RevisarPlanilla = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.revisar_planilla(&acceso, cuerpo(pedido.planilla), ahora_local()?)?)
            }
            "crear_de_planilla" => {
                let pedido: CrearDePlanilla = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let clave = Clave {
                    ruta: &ruta(&pedido.empresa_id, "planilla"),
                    clave: Some(&pedido.clave),
                };
                let planilla = cuerpo(pedido.planilla);
                bien(
                    motor
                        .crear_de_planilla(&acceso, planilla, clave, ahora_local()?)?
                        .valor,
                )
            }
            "descartar_planilla" => {
                let pedido: DescartarPlanilla = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.descartar_planilla(&acceso, &pedido.planilla_id, ahora())?)
            }
            "folios" => {
                let DeLaEmpresa { empresa_id } = datos(pedido.datos)?;
                // Quien usa la app tiene el archivo de la base: ve y levanta la pausa entera, como
                // con la orden del equipo. Por la ruta podría quedar sin salida.
                bien(motor.folios_del_equipo(&self.acceso(&empresa_id)?)?)
            }
            "pedir_folios" => {
                let PedirFolios { empresa_id, pedido } = datos(pedido.datos)?;
                let acceso = self.acceso(&empresa_id)?;
                bien(motor.pedir_folios(&acceso, cuerpo(pedido), ahora_local()?)?)
            }
            "crear_certificado" => {
                let DeLaEmpresa { empresa_id } = datos(pedido.datos)?;
                motor.crear_certificado(&self.acceso(&empresa_id)?, ahora_local()?)?;
                bien(json!({}))
            }
            "actividades" => {
                let DeLaEmpresa { empresa_id } = datos(pedido.datos)?;
                bien(motor.actividades(&self.acceso(&empresa_id)?)?)
            }
            "guardar_actividades" => {
                let pedido: GuardarActividades = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let codigos = format!("{{\"actividades\":{}}}", pedido.actividades);
                bien(motor.guardar_actividades(&acceso, codigos.as_bytes())?)
            }
            "emitir" => {
                let pedido: Emitir = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let clave = Clave {
                    ruta: &ruta(&pedido.empresa_id, "documentos"),
                    clave: Some(&pedido.clave),
                };
                let documento = cuerpo(pedido.documento);
                bien(motor.emitir(&acceso, documento, clave, ahora_local)?.valor)
            }
            "documentos" => {
                let Documentos {
                    empresa_id,
                    pagina: numero,
                } = datos(pedido.datos)?;
                bien(motor.documentos(&self.acceso(&empresa_id)?, None, "", pagina(numero)?)?)
            }
            "documento" => {
                let pedido: VerDocumento = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                bien(motor.documento(&acceso, &pedido.documento_id)?)
            }
            "documento_xml" => {
                let pedido: VerDocumento = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                entregar(motor.documento_xml(&acceso, &pedido.documento_id)?)
            }
            "documento_pdf" => {
                let pedido: DocumentoPdf = datos(pedido.datos)?;
                let acceso = self.acceso(&pedido.empresa_id)?;
                let copia = pedido.cedible.then_some("cedible");
                let (id, hoja) = (&pedido.documento_id, Some(&*pedido.hoja));
                entregar(motor.documento_pdf(&acceso, id, hoja, copia)?)
            }
            "reanudar" => {
                let pedido: Reanudar = datos(pedido.datos)?;
                self.acceso(&pedido.empresa_id)?;
                let (dichos, confirmar) = motor::leer_reanudacion(cuerpo(pedido.reanudacion))?;
                bien(motor.reanudar_en_el_equipo(&dichos, confirmar, ahora_local()?)?)
            }
            "respaldar" => {
                let Respaldar { archivo } = datos(pedido.datos)?;
                motor.respaldar(&archivo)?;
                bien(json!({}))
            }
            "resumen" => {
                let VerResumen {} = datos(pedido.datos)?;
                bien(motor.resumen()?)
            }
            #[cfg(test)]
            "panico" => panic!("{}", pedido.datos),
            _ => Err(("ruta_no_existe", "Esa acción no existe en getfactura.").into()),
        }
    }

    /// Si la cuenta es de esa empresa. Para cambiar algo, el motor además revisa el rol.
    fn acceso(&self, empresa_id: &str) -> Result<Acceso, ErrorMotor> {
        self.motor.acceso(&self.usuario, empresa_id, Ver)
    }
}

/// Una página que no puede existir es una consulta mala, como en la API.
fn pagina(numero: Number) -> Result<u32, ErrorMotor> {
    let numero = numero.as_u64().and_then(|n| u32::try_from(n).ok());
    Ok(numero.ok_or(avisos::CONSULTA_INVALIDA)?)
}

/// La de la API: una clave de repetición vale lo mismo por los dos lados.
fn ruta(empresa_id: &str, que: &str) -> String {
    format!("/api/v1/empresas/{empresa_id}/{que}")
}

fn texto(texto: Option<&CStr>) -> Result<&str, ErrorMotor> {
    let texto = texto.and_then(|texto| texto.to_str().ok());
    Ok(texto.ok_or(avisos::JSON_INVALIDO)?)
}

/// Con las mismas reglas de lectura que el motor.
fn datos<'a, T: Deserialize<'a>>(datos: &'a RawValue) -> Result<T, ErrorMotor> {
    leer_json(cuerpo(datos))
}

/// Tal como lo mandó la app: lo revisa el motor.
fn cuerpo(json: &RawValue) -> &[u8] {
    json.get().as_bytes()
}

/// Un archivo entero cabe en el JSON solo como base64.
fn entregar(archivo: Archivo) -> Result<String, ErrorMotor> {
    bien(json!({ "nombre": archivo.nombre, "contenido": a_base64(&archivo.contenido) }))
}

fn bien(ok: impl Serialize) -> Result<String, ErrorMotor> {
    Ok(json!({ "ok": ok }).to_string())
}

/// El detalle va a la salida de errores; a la app, solo el mensaje.
fn escribir_error(error: ErrorMotor) -> String {
    if let Some(detalle) = &error.detalle {
        registrar(detalle);
    }
    json!({ "error": { "code": error.codigo, "message": error.mensaje } }).to_string()
}

/// Lo que la persona puede arreglar se le dice; el resto es una falla interna.
fn no_abrio(error: ErrorAlmacen) -> ErrorMotor {
    use ErrorAlmacen as E;
    match error {
        E::NoSePuede(_) | E::EnUso | E::BaseMasNueva { .. } | E::NoEsGetfactura => ErrorMotor {
            codigo: "base_no_disponible",
            mensaje: error.to_string(),
            detalle: None,
        },
        otro => otro.into(),
    }
}

fn ahora() -> i64 {
    let desde_1970 = SystemTime::now().duration_since(UNIX_EPOCH);
    desde_1970.map_or(0, |tiempo| tiempo.as_secs().cast_signed())
}

/// Que nadie lea la salida de errores no es una falla: `eprintln!` caería.
fn registrar(detalle: impl Display) {
    let _ = writeln!(std::io::stderr(), "getfactura: {detalle}");
}

thread_local! {
    /// Si este hilo está dentro del puente.
    static ADENTRO: Cell<bool> = const { Cell::new(false) };
}

/// Un pánico no puede cruzar a Swift.
fn atrapar<T>(tarea: impl FnOnce() -> Result<T, ErrorMotor>) -> Result<T, ErrorMotor> {
    static CALLAR: Once = Once::new();
    CALLAR.call_once(callar_panicos);
    ADENTRO.set(true);
    // La base deshace lo que quedó a medias y el resto no se comparte: se puede seguir usando.
    let resultado = catch_unwind(AssertUnwindSafe(tarea));
    ADENTRO.set(false);
    resultado.unwrap_or_else(|_| Err(avisos::ERROR_INTERNO.into()))
}

/// El texto de un pánico del puente puede llevar datos: se registra solo el lugar. Los demás
/// siguen como estaban.
fn callar_panicos() {
    let antes = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panico| match panico.location() {
        _ if !ADENTRO.get() => antes(panico),
        Some(lugar) => registrar(format_args!("falla interna en {lugar}")),
        None => registrar("falla interna"),
    }));
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::ffi::CString;

    /// Se corre a sí misma en otro proceso para mirar su salida de errores.
    #[test]
    fn un_panico_se_atrapa_y_no_muestra_datos() {
        let carpeta = tempfile::tempdir().expect("carpeta");
        if std::env::var_os("GETFACTURA_PRUEBA_PANICO").is_some() {
            let base = carpeta.path().join("getfactura.db");
            let base = CString::new(base.to_str().expect("ruta")).expect("ruta");
            let Ok(app) = abrir(Some(&base)) else {
                panic!("no abrió");
            };
            let panico = pedir(
                Some(&app),
                Some(cr#"{"accion":"panico","datos":"Rosa Secreta"}"#),
            );
            assert!(panico.contains(r#""code":"error_interno""#));
            assert!(!panico.contains("Secreta"));
            // Después sigue sirviendo.
            let inicio = pedir(Some(&app), Some(cr#"{"accion":"inicio","datos":{}}"#));
            assert_eq!(inicio, r#"{"ok":{"empresas":[],"inicial":null}}"#);
            return;
        }
        let hijo = std::process::Command::new(std::env::current_exe().expect("prueba"))
            .args(["--exact", "--nocapture"])
            .arg("puente::pruebas::un_panico_se_atrapa_y_no_muestra_datos")
            .env("GETFACTURA_PRUEBA_PANICO", "1")
            .output()
            .expect("hijo");
        let escrito = [hijo.stdout, hijo.stderr].concat();
        let escrito = String::from_utf8_lossy(&escrito);
        assert!(hijo.status.success(), "{escrito}");
        assert!(
            escrito.contains("getfactura: falla interna en crates/puente/src/puente.rs"),
            "{escrito}"
        );
        assert!(!escrito.contains("Secreta"), "{escrito}");
    }
}
