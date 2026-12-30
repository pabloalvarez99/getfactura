//! Los documentos de prueba. Contrato fiscal, secciones 3, 4, 6 y 9.
use getfactura_domain::Accion::Editar;
use getfactura_domain::ErrorValidacion;
use getfactura_fiscal::{Copia, Correccion, ErrorFiscal, FormaDePago, Hoja, Tipo, pdf};
use getfactura_storage::{Corrige, Creado, Documento, Emision, ErrorAlmacen};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::borradores::{
    ItemRecibido, escribir_fecha, invalido, leer_cliente, leer_descuento_global, leer_fecha,
    leer_items,
};
use crate::entrada::{Objeto, leer_json, presente};
use crate::folios::aviso_de_huso;
use crate::formas::{ListaPaginada, instante};
use crate::{Acceso, Clave, ErrorMotor, Motor, avisos};

// ---- Lo que llega ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentoNuevo {
    /// El número del SII.
    tipo: u32,
    fecha: String,
    #[serde(deserialize_with = "presente")]
    cliente_id: Option<String>,
    #[serde(deserialize_with = "presente")]
    forma_de_pago: Option<String>,
    #[serde(deserialize_with = "presente")]
    descuento_global: Option<String>,
    items: Vec<Objeto<ItemRecibido>>,
    /// De dónde salió, si salió de uno. Lo que vale es lo que llega aquí.
    #[serde(deserialize_with = "presente")]
    borrador_id: Option<String>,
    /// Solo en notas.
    #[serde(deserialize_with = "presente")]
    corrige: Option<Objeto<CorrigeRecibido>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrigeRecibido {
    documento_id: String,
    correccion: String,
    razon: String,
}

pub(crate) fn leer_tipo(codigo: u32) -> Result<Tipo, ErrorValidacion> {
    Tipo::desde_codigo(codigo)
        .ok_or_else(|| invalido("tipo", "Ese tipo de documento no se puede hacer."))
}

fn leer_pago(texto: String) -> Result<FormaDePago, ErrorValidacion> {
    match texto.as_str() {
        "contado" => Ok(FormaDePago::Contado),
        "credito" => Ok(FormaDePago::Credito),
        _ => Err(invalido(
            "forma_de_pago",
            "La forma de pago debe ser contado o crédito.",
        )),
    }
}

fn leer_corrige(Objeto(corrige): Objeto<CorrigeRecibido>) -> Result<Corrige, ErrorValidacion> {
    let correccion = match corrige.correccion.as_str() {
        "anula" => Correccion::Anula,
        "texto" => Correccion::Texto,
        "montos" => Correccion::Montos,
        _ => {
            let mensaje = "Falta decir si la nota anula, corrige un texto o corrige montos.";
            return Err(invalido("referencia", mensaje));
        }
    };
    Ok(Corrige {
        documento_id: corrige.documento_id,
        correccion,
        razon: corrige.razon,
    })
}

// ---- Lo que sale ----

const AVISO: &str = "Documento de prueba, firmado en este equipo. Sin enviar.";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentoVisto {
    id: String,
    tipo: u32,
    nombre: &'static str,
    folio: u32,
    /// El único que hay: nada sale de este equipo.
    estado: &'static str,
    aviso: &'static str,
    fecha: Option<String>,
    borrador_id: Option<String>,
    cliente: Option<ClienteDelDocumento>,
    moneda: &'static str,
    neto: String,
    exento: String,
    iva: String,
    total: String,
    anulado_por: Option<NotaVista>,
    creado_en: String,
}

/// Como quedó en el documento, aunque después se edite el cliente.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct ClienteDelDocumento {
    identificador: String,
    nombre: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct NotaVista {
    tipo: u32,
    nombre: &'static str,
    folio: u32,
    /// Si a esta nota también la anularon.
    anulada: bool,
    /// Si después la rebajaron: el documento se debe de nuevo por esa parte.
    rebajada: bool,
}

impl DocumentoVisto {
    fn nuevo(documento: Documento) -> Result<DocumentoVisto, ErrorMotor> {
        Ok(DocumentoVisto {
            id: documento.id,
            tipo: documento.tipo.codigo(),
            nombre: documento.tipo.nombre(),
            folio: documento.folio,
            estado: "firmado",
            aviso: AVISO,
            fecha: escribir_fecha(Some(documento.fecha))?,
            borrador_id: documento.borrador_id,
            cliente: documento
                .receptor
                .map(|(identificador, nombre)| ClienteDelDocumento {
                    identificador,
                    nombre,
                }),
            moneda: "CLP",
            neto: documento.neto.to_string(),
            exento: documento.exento.to_string(),
            iva: documento.iva.to_string(),
            total: documento.total.to_string(),
            anulado_por: documento.anulado_por.map(|nota| NotaVista {
                tipo: nota.tipo.codigo(),
                nombre: nota.tipo.nombre(),
                folio: nota.folio,
                anulada: nota.anulada,
                rebajada: nota.rebajada,
            }),
            creado_en: instante(documento.creado_en)?,
        })
    }
}

// ---- Lo que hace ----

impl Motor {
    /// `ahora` va con la hora del lugar: de ella sale qué día es hoy. Con la misma clave sale
    /// siempre el mismo documento, lo pida quien lo pida en la empresa, y sin mirar la hora.
    pub fn emitir(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        clave: Clave,
        ahora: impl FnOnce() -> Result<OffsetDateTime, ErrorAlmacen>,
    ) -> Result<Creado<DocumentoVisto>, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: DocumentoNuevo = leer_json(cuerpo)?;
        let repeticion = clave.repeticion(&acceso.usuario, cuerpo)?;
        let (base, empresa) = (&self.almacen, &acceso.empresa);
        let tipo = leer_tipo(datos.tipo)?;
        let fecha = leer_fecha(datos.fecha)?;
        let cliente = datos.cliente_id.map(leer_cliente).transpose()?;
        let forma_de_pago = datos.forma_de_pago.map(leer_pago).transpose()?;
        let descuento_global = leer_descuento_global(datos.descuento_global)?;
        let items = leer_items(datos.items)?;
        let corrige = datos.corrige.map(leer_corrige).transpose()?;
        let receptor = cliente.map(|id| base.cliente(empresa, &id)).transpose();
        let receptor = receptor.map_err(|error| match error {
            ErrorAlmacen::NoEncontrado => ErrorAlmacen::ClienteInvalido,
            otro => otro,
        })?;
        if let Some(id) = &datos.borrador_id {
            base.borrador(empresa, id).map_err(|error| match error {
                ErrorAlmacen::NoEncontrado => {
                    invalido("borrador", "Ese borrador no está en esta empresa.").into()
                }
                otro => ErrorMotor::from(otro),
            })?;
        }
        let emision = Emision {
            clave: repeticion.clave,
            pedido_hash: repeticion.cuerpo_hash,
            borrador_id: datos.borrador_id,
            tipo,
            fecha,
            receptor: receptor.map(|cliente| cliente.ficha),
            forma_de_pago,
            items,
            descuento_global,
            corrige,
        };
        let con_su_codigo = |error| match error {
            ErrorAlmacen::ClaveConOtroCuerpo => ErrorMotor {
                codigo: "clave_repetida",
                ..error.into()
            },
            otro => ErrorMotor::from(otro),
        };
        let hecho = base.ya_emitido(empresa, &emision);
        if let Some(valor) = hecho.map_err(con_su_codigo)? {
            return Ok(Creado {
                valor: DocumentoVisto::nuevo(valor)?,
                repetido: true,
            });
        }
        let ahora = ahora()?;
        let hecho = base.emitir(empresa, &emision, ahora).map_err(|error| {
            let mut error = con_su_codigo(error);
            if error.codigo == "fecha"
                && let Some(aviso) = aviso_de_huso(ahora)
            {
                error.mensaje += &format!(" {aviso}");
            }
            error
        })?;
        Ok(Creado {
            valor: DocumentoVisto::nuevo(hecho.valor)?,
            repetido: hecho.repetido,
        })
    }

    /// Del último al primero. Se busca por cliente o por el folio exacto.
    pub fn documentos(
        &self,
        acceso: &Acceso,
        tipo: Option<u32>,
        buscar: &str,
        pagina: u32,
    ) -> Result<ListaPaginada<DocumentoVisto>, ErrorMotor> {
        let tipo = tipo
            .map(|codigo| Tipo::desde_codigo(codigo).ok_or(avisos::CONSULTA_INVALIDA))
            .transpose()?;
        if pagina == 0 {
            return Err(avisos::CONSULTA_INVALIDA.into());
        }
        let lista = self
            .almacen
            .documentos(&acceso.empresa, tipo, buscar, pagina)?;
        let datos: Result<_, _> = lista.datos.into_iter().map(DocumentoVisto::nuevo).collect();
        Ok(ListaPaginada {
            datos: datos?,
            pagina,
            hay_mas: lista.hay_mas,
        })
    }

    pub fn documento(&self, acceso: &Acceso, id: &str) -> Result<DocumentoVisto, ErrorMotor> {
        DocumentoVisto::nuevo(self.almacen.documento(&acceso.empresa, id)?)
    }

    /// Los bytes firmados, tal como se guardaron.
    pub fn documento_xml(&self, acceso: &Acceso, id: &str) -> Result<Archivo, ErrorMotor> {
        let documento = self.almacen.documento(&acceso.empresa, id)?;
        Ok(Archivo {
            nombre: format!("{}.xml", nombre_de_archivo(&documento)),
            contenido: self.almacen.documento_xml(&acceso.empresa, id)?,
        })
    }

    /// `hoja` es `carta`, que es la de siempre, u `80mm`. `copia` solo puede ser `cedible`.
    pub fn documento_pdf(
        &self,
        acceso: &Acceso,
        id: &str,
        hoja: Option<&str>,
        copia: Option<&str>,
    ) -> Result<Archivo, ErrorMotor> {
        let (hoja, papel) = match hoja {
            None | Some("carta") => (Hoja::Carta, ""),
            Some("80mm") => (Hoja::Rollo80, "-80mm"),
            Some(_) => return Err(avisos::CONSULTA_INVALIDA.into()),
        };
        let (copia, cual) = match copia {
            None => (Copia::Normal, ""),
            Some("cedible") => (Copia::Cedible, "-cedible"),
            Some(_) => return Err(avisos::CONSULTA_INVALIDA.into()),
        };
        let documento = self.almacen.documento(&acceso.empresa, id)?;
        if copia == Copia::Cedible && !matches!(documento.tipo, Tipo::Factura | Tipo::FacturaExenta)
        {
            let mensaje = "Solo las facturas llevan copia cedible.";
            return Err((avisos::CONSULTA_INVALIDA.0, mensaje).into());
        }
        let xml = self.almacen.documento_xml(&acceso.empresa, id)?;
        // El XML es nuestro: si no se puede dibujar, la falla no es de la persona.
        let interno = |error: ErrorFiscal| ErrorMotor::interno(error.to_string());
        Ok(Archivo {
            nombre: format!("{}{cual}{papel}.pdf", nombre_de_archivo(&documento)),
            contenido: pdf(&xml, hoja, copia).map_err(interno)?,
        })
    }
}

/// Para guardar o entregar.
#[derive(Debug, Clone, PartialEq)]
pub struct Archivo {
    pub nombre: String,
    pub contenido: Vec<u8>,
}

fn nombre_de_archivo(documento: &Documento) -> String {
    let (tipo, folio) = (documento.tipo.codigo(), documento.folio);
    format!("documento-de-prueba-{tipo}-{folio}")
}
