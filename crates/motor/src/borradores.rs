//! Borradores y cálculo.
use getfactura_domain::Accion::Editar;
use getfactura_domain::{
    Contenido, Descuento, ErrorValidacion, Estado, Faltante, Item, Moneda, OpcionDePrecio, Perfil,
    Totales, escribir_decimal, faltantes, leer_decimal,
};
use getfactura_storage::{Almacen, Borrador, Cliente, Creado, ErrorAlmacen, calza};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use time::Date;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;
use uuid::Uuid;

use crate::entrada::{Objeto, leer_json, presente};
use crate::formas::{FichaVista, ListaPaginada, instante};
use crate::{Acceso, Clave, ErrorMotor, Motor, avisos};

const FECHA: &[BorrowedFormatItem] = format_description!("[year]-[month]-[day]");

// ---- Lo que llega: primero la estructura, después los textos ----

macro_rules! con_contenido {
    ($nombre:ident { $($campo:ident: $tipo:ty),* }) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $nombre {
            #[serde(deserialize_with = "presente")]
            cliente_id: Option<String>,
            #[serde(deserialize_with = "presente")]
            fecha: Option<String>,
            notas: String,
            #[serde(deserialize_with = "presente")]
            descuento_global: Option<String>,
            items: Vec<Objeto<ItemRecibido>>,
            $($campo: $tipo,)*
        }

        impl $nombre {
            pub fn contenido(self) -> Result<Contenido, ErrorValidacion> {
                Ok(Contenido {
                    cliente_id: self.cliente_id.map(leer_cliente).transpose()?,
                    fecha: self.fecha.map(leer_fecha).transpose()?,
                    notas: self.notas,
                    descuento_global: leer_descuento_global(self.descuento_global)?,
                    items: leer_items(self.items)?,
                })
            }
        }
    };
}

con_contenido!(BorradorNuevo {});
con_contenido!(BorradorEditado { version: i64 });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ItemRecibido {
    descripcion: String,
    cantidad: String,
    precio_unitario: String,
    #[serde(deserialize_with = "presente")]
    descuento: Option<Objeto<DescuentoRecibido>>,
    impuesto: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DescuentoRecibido {
    tipo: String,
    valor: String,
}

pub(crate) fn invalido(codigo: &'static str, mensaje: impl Into<String>) -> ErrorValidacion {
    ErrorValidacion {
        codigo,
        mensaje: mensaje.into(),
    }
}

/// Solo la forma con guiones de un UUID.
pub(crate) fn leer_cliente(texto: String) -> Result<String, ErrorValidacion> {
    Uuid::try_parse(&texto)
        .ok()
        .filter(|_| texto.len() == 36)
        .map(|id| id.to_string())
        .ok_or(ErrorAlmacen::ClienteInvalido)
        .map_err(|error| invalido("cliente_invalido", error.to_string()))
}

pub(crate) fn leer_fecha(texto: String) -> Result<Date, ErrorValidacion> {
    Date::parse(&texto, FECHA)
        .ok()
        .filter(|_| texto.len() == 10)
        .ok_or_else(|| {
            let mensaje = "La fecha no existe o no tiene la forma 2026-12-23.";
            invalido("fecha_invalida", mensaje)
        })
}

pub(crate) fn leer_descuento_global(
    texto: Option<String>,
) -> Result<Option<Decimal>, ErrorValidacion> {
    let Some(texto) = texto else { return Ok(None) };
    let valor = leer_decimal(&texto).ok_or_else(|| {
        let mensaje = "El descuento global debe ser un número.";
        invalido("descuento_global_invalido", mensaje)
    })?;
    Ok(Some(valor))
}

pub(crate) fn leer_items(items: Vec<Objeto<ItemRecibido>>) -> Result<Vec<Item>, ErrorValidacion> {
    let numerados = (1..).zip(items);
    numerados
        .map(|(numero, Objeto(item))| {
            leer_item(item)
                .map_err(|(codigo, mensaje)| invalido(codigo, format!("Ítem {numero}: {mensaje}")))
        })
        .collect()
}

fn leer_item(item: ItemRecibido) -> Result<Item, (&'static str, &'static str)> {
    let cantidad = leer_decimal(&item.cantidad)
        .ok_or(("cantidad_invalida", "la cantidad debe ser un número."))?;
    let precio_unitario = leer_decimal(&item.precio_unitario)
        .ok_or(("precio_invalido", "el precio debe ser un número."))?;
    let descuento = match item.descuento {
        None => None,
        Some(Objeto(DescuentoRecibido { tipo, valor })) => {
            let tipo = match tipo.as_str() {
                "porcentaje" => Descuento::Porcentaje,
                "monto" => Descuento::Monto,
                _ => {
                    let mensaje = "el descuento debe ser un porcentaje o un monto.";
                    return Err(("descuento_invalido", mensaje));
                }
            };
            let valor = leer_decimal(&valor)
                .ok_or(("descuento_invalido", "el descuento debe ser un número."))?;
            Some(tipo(valor))
        }
    };
    Ok(Item {
        descripcion: item.descripcion,
        cantidad,
        precio_unitario,
        descuento,
        impuesto: item.impuesto,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calculo {
    items: Vec<Objeto<ItemRecibido>>,
    #[serde(deserialize_with = "presente")]
    descuento_global: Option<String>,
}

impl Calculo {
    pub fn totales(self, perfil: &Perfil) -> Result<TotalesVistos, ErrorMotor> {
        // En el ejemplo de esta ruta, los ítems van antes que el descuento.
        let items = leer_items(self.items)?;
        let descuento_global = leer_descuento_global(self.descuento_global)?;
        let totales = getfactura_domain::calcular(perfil, &items, descuento_global)?;
        Ok(TotalesVistos::nuevos(totales, &perfil.moneda))
    }
}

/// Un precio neto y el total que da.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct OpcionVista {
    precio: String,
    total: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NetoVisto {
    exacto: Option<OpcionVista>,
    cercanos: Vec<OpcionVista>,
}

impl NetoVisto {
    pub fn buscar(perfil: &Perfil, con_iva: &str) -> Result<NetoVisto, ErrorMotor> {
        let con_iva = leer_decimal(con_iva)
            .ok_or_else(|| invalido("precio_invalido", "El precio debe ser un número."))?;
        let neto = getfactura_domain::quitar_impuesto(perfil, con_iva)?;
        let ver = |opcion: OpcionDePrecio| OpcionVista {
            precio: monto(opcion.precio, &perfil.moneda),
            total: monto(opcion.total, &perfil.moneda),
        };
        Ok(NetoVisto {
            exacto: neto.exacto.map(ver),
            cercanos: neto.cercanos.into_iter().map(ver).collect(),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CambioDeEstado {
    estado: String,
    version: i64,
}

// ---- Lo que sale ----

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TotalesVistos {
    moneda: &'static str,
    lineas: Vec<LineaVista>,
    subtotal: String,
    descuento_global: String,
    neto: String,
    exento: String,
    impuestos: Vec<ImpuestoVisto>,
    total: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct LineaVista {
    bruto: String,
    descuento: String,
    importe: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct ImpuestoVisto {
    codigo: &'static str,
    nombre: &'static str,
    tasa: String,
    base: String,
    monto: String,
}

/// Un monto calculado lleva siempre los decimales de la moneda.
pub(crate) fn monto(mut valor: Decimal, moneda: &Moneda) -> String {
    valor.rescale(moneda.decimales);
    valor.to_string()
}

impl TotalesVistos {
    pub fn nuevos(totales: Totales, moneda: &Moneda) -> TotalesVistos {
        let monto = |valor| monto(valor, moneda);
        let lineas = totales.lineas.into_iter().map(|linea| LineaVista {
            bruto: monto(linea.bruto),
            descuento: monto(linea.descuento),
            importe: monto(linea.importe),
        });
        let impuestos = totales.impuestos.into_iter().map(|impuesto| ImpuestoVisto {
            codigo: impuesto.codigo,
            nombre: impuesto.nombre,
            tasa: escribir_decimal(impuesto.tasa),
            base: monto(impuesto.base),
            monto: monto(impuesto.monto),
        });
        TotalesVistos {
            moneda: moneda.codigo,
            lineas: lineas.collect(),
            subtotal: monto(totales.subtotal),
            descuento_global: monto(totales.descuento_global),
            neto: monto(totales.neto),
            exento: monto(totales.exento),
            impuestos: impuestos.collect(),
            total: monto(totales.total),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BorradorVisto {
    id: String,
    estado: &'static str,
    version: i64,
    creado_en: String,
    actualizado_en: String,
    cliente_id: Option<String>,
    cliente: Option<ClienteDelBorrador>,
    fecha: Option<String>,
    notas: String,
    descuento_global: Option<String>,
    items: Vec<ItemVisto>,
    totales: TotalesVistos,
    faltantes: Vec<FaltanteVisto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct ClienteDelBorrador {
    id: String,
    #[serde(flatten)]
    ficha: FichaVista,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct ItemVisto {
    descripcion: String,
    cantidad: String,
    precio_unitario: String,
    descuento: Option<DescuentoVisto>,
    impuesto: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct DescuentoVisto {
    tipo: &'static str,
    valor: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct FaltanteVisto {
    campo: &'static str,
    mensaje: String,
}

impl From<Item> for ItemVisto {
    fn from(item: Item) -> Self {
        let descuento = item.descuento.map(|descuento| {
            let (tipo, valor) = match descuento {
                Descuento::Porcentaje(valor) => ("porcentaje", valor),
                Descuento::Monto(valor) => ("monto", valor),
            };
            let valor = escribir_decimal(valor);
            DescuentoVisto { tipo, valor }
        });
        ItemVisto {
            descripcion: item.descripcion,
            cantidad: escribir_decimal(item.cantidad),
            precio_unitario: escribir_decimal(item.precio_unitario),
            descuento,
            impuesto: item.impuesto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BorradorResumido {
    id: String,
    estado: &'static str,
    cliente: Option<ClienteResumido>,
    fecha: Option<String>,
    /// La descripción del primer ítem que calza con lo buscado o, si no hay, la del primero.
    vendido: Option<String>,
    items: usize,
    total: String,
    moneda: &'static str,
    actualizado_en: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct ClienteResumido {
    id: String,
    nombre: String,
    identificador: String,
}

impl From<Cliente> for ClienteResumido {
    fn from(cliente: Cliente) -> Self {
        ClienteResumido {
            id: cliente.id,
            nombre: cliente.ficha.nombre,
            identificador: cliente.ficha.identificador,
        }
    }
}

/// Lo que se escribe en un borrador, con la misma forma en que se envía.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContenidoVisto {
    cliente_id: Option<String>,
    fecha: Option<String>,
    notas: String,
    descuento_global: Option<String>,
    items: Vec<ItemVisto>,
}

impl ContenidoVisto {
    pub fn nuevo(contenido: Contenido) -> Result<ContenidoVisto, ErrorMotor> {
        Ok(ContenidoVisto {
            cliente_id: contenido.cliente_id,
            fecha: escribir_fecha(contenido.fecha)?,
            notas: contenido.notas,
            descuento_global: contenido.descuento_global.map(escribir_decimal),
            items: contenido.items.into_iter().map(ItemVisto::from).collect(),
        })
    }
}

pub(crate) fn escribir_fecha(fecha: Option<Date>) -> Result<Option<String>, ErrorMotor> {
    let texto = fecha.map(|fecha| fecha.format(FECHA)).transpose();
    Ok(texto.map_err(|_| avisos::ERROR_INTERNO)?)
}

pub fn totales(perfil: &Perfil, contenido: &Contenido) -> Result<Totales, ErrorValidacion> {
    getfactura_domain::calcular(perfil, &contenido.items, contenido.descuento_global)
}

/// Un borrador usa los datos actuales de la empresa y del cliente.
fn que_falta(
    base: &Almacen,
    perfil: &Perfil,
    empresa: &str,
    borrador: &Borrador,
) -> Result<Vec<Faltante>, ErrorMotor> {
    let empresa = base.empresa(empresa)?.ficha;
    let cliente = borrador.cliente.as_ref().map(|cliente| &cliente.ficha);
    Ok(faltantes(perfil, &empresa, cliente, &borrador.contenido))
}

pub fn vista(
    base: &Almacen,
    perfil: &Perfil,
    empresa: &str,
    borrador: Borrador,
) -> Result<BorradorVisto, ErrorMotor> {
    let faltantes = que_falta(base, perfil, empresa, &borrador)?;
    let totales = totales(perfil, &borrador.contenido)?;
    let contenido = borrador.contenido;
    Ok(BorradorVisto {
        id: borrador.id,
        estado: borrador.estado.como_texto(),
        version: borrador.version,
        creado_en: instante(borrador.creado_en)?,
        actualizado_en: instante(borrador.actualizado_en)?,
        cliente_id: contenido.cliente_id,
        cliente: borrador.cliente.map(|cliente| ClienteDelBorrador {
            id: cliente.id,
            ficha: cliente.ficha.into(),
        }),
        fecha: escribir_fecha(contenido.fecha)?,
        notas: contenido.notas,
        descuento_global: contenido.descuento_global.map(escribir_decimal),
        items: contenido.items.into_iter().map(ItemVisto::from).collect(),
        totales: TotalesVistos::nuevos(totales, &perfil.moneda),
        faltantes: faltantes
            .into_iter()
            .map(|Faltante { campo, mensaje }| FaltanteVisto { campo, mensaje })
            .collect(),
    })
}

// ---- Lo que hace ----

impl Motor {
    pub fn calcular(&self, acceso: &Acceso, cuerpo: &[u8]) -> Result<TotalesVistos, ErrorMotor> {
        let calculo: Calculo = leer_json(cuerpo)?;
        calculo.totales(self.perfil_de(acceso)?)
    }

    pub fn crear_borrador(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        clave: Clave,
        ahora: i64,
    ) -> Result<Creado<BorradorVisto>, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: BorradorNuevo = leer_json(cuerpo)?;
        let repeticion = clave.repeticion(&acceso.usuario, cuerpo)?;
        let (base, empresa) = (&self.almacen, &acceso.empresa);
        let perfil = self.perfil_de(acceso)?;
        let contenido = datos.contenido()?.validar(perfil)?;
        let nuevo = base.crear_borrador(empresa, &contenido, &repeticion, ahora)?;
        Ok(Creado {
            valor: vista(base, perfil, empresa, nuevo.valor)?,
            repetido: nuevo.repetido,
        })
    }

    pub fn borrador(&self, acceso: &Acceso, id: &str) -> Result<BorradorVisto, ErrorMotor> {
        let (base, empresa) = (&self.almacen, &acceso.empresa);
        let perfil = self.perfil_de(acceso)?;
        vista(base, perfil, empresa, base.borrador(empresa, id)?)
    }

    pub fn editar_borrador(
        &self,
        acceso: &Acceso,
        id: &str,
        cuerpo: &[u8],
        ahora: i64,
    ) -> Result<BorradorVisto, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: BorradorEditado = leer_json(cuerpo)?;
        let (base, empresa) = (&self.almacen, &acceso.empresa);
        let perfil = self.perfil_de(acceso)?;
        let version = datos.version;
        let contenido = datos.contenido()?.validar(perfil)?;
        let borrador = base.editar_borrador(empresa, id, &contenido, version, ahora)?;
        vista(base, perfil, empresa, borrador)
    }

    pub fn cambiar_estado(
        &self,
        acceso: &Acceso,
        id: &str,
        cuerpo: &[u8],
        ahora: i64,
    ) -> Result<BorradorVisto, ErrorMotor> {
        acceso.exigir(Editar)?;
        let cambio: CambioDeEstado = leer_json(cuerpo)?;
        let pedido = Estado::desde_texto(&cambio.estado).ok_or(avisos::DATOS_INVALIDOS)?;
        let (base, empresa) = (&self.almacen, &acceso.empresa);
        let perfil = self.perfil_de(acceso)?;
        let borrador = base.borrador(empresa, id)?;
        if borrador.version != cambio.version {
            return Err(ErrorAlmacen::VersionDesactualizada.into());
        }
        let nuevo = borrador.estado.pasar_a(pedido)?;
        if nuevo == Estado::Completo {
            let faltan = que_falta(base, perfil, empresa, &borrador)?;
            if !faltan.is_empty() {
                let mensajes: Vec<_> = faltan.into_iter().map(|f| f.mensaje).collect();
                return Err(invalido("borrador_incompleto", mensajes.join(" ")).into());
            }
        }
        // `version` asegura que nada cambió desde que se leyó.
        let borrador = base.cambiar_estado(empresa, id, nuevo, cambio.version, ahora)?;
        vista(base, perfil, empresa, borrador)
    }

    pub fn borradores(
        &self,
        acceso: &Acceso,
        estado: Option<&str>,
        buscar: &str,
        pagina: u32,
    ) -> Result<ListaPaginada<BorradorResumido>, ErrorMotor> {
        let estado = estado
            .map(|texto| Estado::desde_texto(texto).ok_or(avisos::CONSULTA_INVALIDA))
            .transpose()?;
        if pagina == 0 {
            return Err(avisos::CONSULTA_INVALIDA.into());
        }
        let perfil = self.perfil_de(acceso)?;
        let lista = self
            .almacen
            .borradores(&acceso.empresa, estado, buscar, pagina)?;
        let calza = calza(buscar);
        let resumir = |borrador: Borrador| -> Result<BorradorResumido, ErrorMotor> {
            let total = totales(perfil, &borrador.contenido)?.total;
            let items = borrador.contenido.items;
            let cual = items.iter().find(|item| calza(&item.descripcion));
            let vendido = cual.or(items.first()).map(|item| item.descripcion.clone());
            Ok(BorradorResumido {
                id: borrador.id,
                estado: borrador.estado.como_texto(),
                cliente: borrador.cliente.map(ClienteResumido::from),
                fecha: escribir_fecha(borrador.contenido.fecha)?,
                vendido: vendido.filter(|descripcion| !descripcion.is_empty()),
                items: items.len(),
                total: monto(total, &perfil.moneda),
                moneda: perfil.moneda.codigo,
                actualizado_en: instante(borrador.actualizado_en)?,
            })
        };
        let datos: Result<_, _> = lista.datos.into_iter().map(resumir).collect();
        Ok(ListaPaginada {
            datos: datos?,
            pagina,
            hay_mas: lista.hay_mas,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn leer(item: serde_json::Value) -> ErrorValidacion {
        let bueno = json!({"descripcion": "a", "cantidad": "1", "precio_unitario": "1",
            "descuento": null, "impuesto": "iva"});
        let items = serde_json::from_value(json!([bueno, item])).expect("estructura");
        leer_items(items).expect_err("debía rechazarse")
    }

    #[test]
    fn un_item_que_no_se_entiende_dice_su_numero() {
        for (campo, valor, codigo) in [
            ("cantidad", json!("abc"), "cantidad_invalida"),
            ("precio_unitario", json!("1.000,5"), "precio_invalido"),
            (
                "descuento",
                json!({"tipo": "regalo", "valor": "1"}),
                "descuento_invalido",
            ),
            (
                "descuento",
                json!({"tipo": "monto", "valor": "x"}),
                "descuento_invalido",
            ),
        ] {
            let mut item = json!({"descripcion": "a", "cantidad": "1", "precio_unitario": "1",
                "descuento": null, "impuesto": "iva"});
            item[campo] = valor;
            let error = leer(item);
            assert_eq!(error.codigo, codigo);
            assert!(error.mensaje.starts_with("Ítem 2: "), "{}", error.mensaje);
        }
    }

    #[test]
    fn fechas_e_id_solo_con_su_forma() {
        assert!(leer_fecha("2028-02-29".into()).is_ok());
        for mala in [
            "2026-02-30",
            "2026-2-3",
            "+2026-02-03",
            "",
            "2026-12-23T00:00:00Z",
        ] {
            assert!(leer_fecha(mala.into()).is_err(), "{mala}");
        }
        let id = "a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03";
        assert_eq!(leer_cliente(id.to_uppercase()).as_deref(), Ok(id));
        for malo in ["", "1", &id.replace('-', ""), &format!("{{{id}}}")] {
            assert!(leer_cliente(malo.to_string()).is_err(), "{malo}");
        }
    }

    #[test]
    fn los_montos_llevan_los_decimales_de_la_moneda() {
        let con = |decimales| Moneda {
            codigo: "XXX",
            decimales,
        };
        assert_eq!(monto(Decimal::from(6), &con(2)), "6.00");
        assert_eq!(monto(Decimal::from(6), &con(0)), "6");
    }
}
