//! Borradores y sus ítems.

use getfactura_domain::{Contenido, Descuento, Estado, Item, leer_decimal};
use rusqlite::{Connection, Row, named_params, params};
use rust_decimal::Decimal;
use time::Date;
use time::macros::format_description;
use uuid::Uuid;

use crate::clientes::buscar_cliente;
use crate::{
    Almacen, Busqueda, COINCIDE, Cliente, Creado, ErrorAlmacen, LIMITE, Pagina, Repeticion,
    desde_fila, no_se_entiende, si_falta_referencia,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Borrador {
    pub id: String,
    pub estado: Estado,
    pub contenido: Contenido,
    /// El cliente con sus datos de hoy.
    pub cliente: Option<Cliente>,
    pub version: i64,
    pub creado_en: i64,
    pub actualizado_en: i64,
}

impl Almacen {
    pub fn crear_borrador(
        &self,
        empresa_id: &str,
        contenido: &Contenido,
        repeticion: &Repeticion,
        ahora: i64,
    ) -> Result<Creado<Borrador>, ErrorAlmacen> {
        self.crear_una_vez(
            repeticion,
            ahora,
            |tx| insertar_borrador(tx, empresa_id, contenido, ahora),
            |tx, id| buscar_borrador(tx, empresa_id, id),
        )
    }

    pub fn borrador(&self, empresa_id: &str, borrador_id: &str) -> Result<Borrador, ErrorAlmacen> {
        buscar_borrador(&self.con(), empresa_id, borrador_id)
    }

    /// Reemplaza todo el contenido. Solo en estado `borrador`.
    pub fn editar_borrador(
        &self,
        empresa_id: &str,
        borrador_id: &str,
        contenido: &Contenido,
        version: i64,
        ahora: i64,
    ) -> Result<Borrador, ErrorAlmacen> {
        self.escribir(|tx| {
            let actual = buscar_borrador(tx, empresa_id, borrador_id)?;
            if actual.version != version {
                return Err(ErrorAlmacen::VersionDesactualizada);
            }
            if actual.estado != Estado::Borrador {
                return Err(ErrorAlmacen::NoEditable);
            }
            tx.execute(
                "UPDATE borradores SET cliente_id = ?3, fecha = ?4, notas = ?5,
                     descuento_global = ?6, version = version + 1, actualizado_en = ?7
                 WHERE empresa_id = ?1 AND id = ?2",
                params![
                    empresa_id,
                    borrador_id,
                    contenido.cliente_id,
                    contenido.fecha.map(escribir_fecha),
                    contenido.notas,
                    contenido.descuento_global.map(|d| d.to_string()),
                    ahora,
                ],
            )
            .map_err(si_falta_referencia(ErrorAlmacen::ClienteInvalido))?;
            // `borrador_id` ya se comprobó que es de esta empresa.
            tx.execute(
                "DELETE FROM borrador_items WHERE borrador_id = ?1",
                [borrador_id],
            )?;
            guardar_items(tx, borrador_id, &contenido.items)?;
            buscar_borrador(tx, empresa_id, borrador_id)
        })
    }

    /// Quien llama ya revisó la transición y los faltantes; `version` asegura que nada cambió.
    pub fn cambiar_estado(
        &self,
        empresa_id: &str,
        borrador_id: &str,
        nuevo: Estado,
        version: i64,
        ahora: i64,
    ) -> Result<Borrador, ErrorAlmacen> {
        self.escribir(|tx| {
            if buscar_borrador(tx, empresa_id, borrador_id)?.version != version {
                return Err(ErrorAlmacen::VersionDesactualizada);
            }
            tx.execute(
                "UPDATE borradores SET estado = ?3, version = version + 1, actualizado_en = ?4
                 WHERE empresa_id = ?1 AND id = ?2",
                params![empresa_id, borrador_id, nuevo.como_texto(), ahora],
            )?;
            buscar_borrador(tx, empresa_id, borrador_id)
        })
    }

    /// Lo último editado primero. Busca por cliente y por cualquiera de sus ítems. Sin `estado`, los descartados no salen. `pagina` parte en 1.
    pub fn borradores(
        &self,
        empresa_id: &str,
        estado: Option<Estado>,
        buscar: &str,
        pagina: u32,
    ) -> Result<Pagina<Borrador>, ErrorAlmacen> {
        let busqueda = Busqueda::nueva(buscar);
        let con = self.con();
        let ids: Vec<String> = con
            .prepare(&format!(
                "SELECT b.id FROM borradores b
                 LEFT JOIN clientes c ON c.empresa_id = b.empresa_id AND c.id = b.cliente_id
                 WHERE b.empresa_id = :empresa
                   AND CASE WHEN :estado IS NULL THEN b.estado <> 'descartado'
                            ELSE b.estado = :estado END
                   AND (:nombre = '' OR {COINCIDE} OR EXISTS (
                       SELECT 1 FROM borrador_items i WHERE i.borrador_id = b.id
                         AND instr(para_buscar(i.descripcion), :nombre) > 0))
                 ORDER BY b.actualizado_en DESC, b.id LIMIT :limite OFFSET :desde"
            ))?
            .query_map(
                named_params! {
                    ":empresa": empresa_id,
                    ":estado": estado.map(Estado::como_texto),
                    ":nombre": busqueda.nombre,
                    ":identificador": busqueda.identificador,
                    ":limite": LIMITE,
                    ":desde": desde_fila(pagina),
                },
                |f| f.get(0),
            )?
            .collect::<Result<_, _>>()?;
        let ids = Pagina::cortar(ids);
        Ok(Pagina {
            datos: ids
                .datos
                .iter()
                .map(|id| buscar_borrador(&con, empresa_id, id))
                .collect::<Result<_, _>>()?,
            hay_mas: ids.hay_mas,
        })
    }
}

/// Devuelve su id.
pub(crate) fn insertar_borrador(
    con: &Connection,
    empresa_id: &str,
    contenido: &Contenido,
    ahora: i64,
) -> Result<String, ErrorAlmacen> {
    let id = Uuid::new_v4().to_string();
    // La clave foránea (empresa, cliente) rechaza un cliente de otra empresa.
    let creados = con
        .execute(
            "INSERT INTO borradores (id, empresa_id, cliente_id, estado, fecha, notas,
                 descuento_global, version, creado_en, actualizado_en)
             SELECT ?1, id, ?3, 'borrador', ?4, ?5, ?6, 1, ?7, ?7
             FROM empresas WHERE id = ?2",
            params![
                id,
                empresa_id,
                contenido.cliente_id,
                contenido.fecha.map(escribir_fecha),
                contenido.notas,
                contenido.descuento_global.map(|d| d.to_string()),
                ahora,
            ],
        )
        .map_err(si_falta_referencia(ErrorAlmacen::ClienteInvalido))?;
    if creados == 0 {
        return Err(ErrorAlmacen::NoEncontrado);
    }
    guardar_items(con, &id, &contenido.items)?;
    Ok(id)
}

fn guardar_items(con: &Connection, borrador_id: &str, items: &[Item]) -> Result<(), ErrorAlmacen> {
    let mut orden = con.prepare(
        "INSERT INTO borrador_items (borrador_id, posicion, descripcion, cantidad,
             precio_unitario, descuento_tipo, descuento_valor, impuesto)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for (posicion, item) in (1i64..).zip(items) {
        let (tipo, valor) = match item.descuento {
            Some(Descuento::Porcentaje(valor)) => (Some("porcentaje"), Some(valor)),
            Some(Descuento::Monto(valor)) => (Some("monto"), Some(valor)),
            None => (None, None),
        };
        orden.execute(params![
            borrador_id,
            posicion,
            item.descripcion,
            item.cantidad.to_string(),
            item.precio_unitario.to_string(),
            tipo,
            valor.map(|v| v.to_string()),
            item.impuesto,
        ])?;
    }
    Ok(())
}

pub(crate) fn buscar_borrador(
    con: &Connection,
    empresa_id: &str,
    borrador_id: &str,
) -> Result<Borrador, ErrorAlmacen> {
    let mut borrador = con
        .prepare("SELECT * FROM borradores WHERE empresa_id = ?1 AND id = ?2")?
        .query_and_then([empresa_id, borrador_id], leer_borrador)?
        .next()
        .ok_or(ErrorAlmacen::NoEncontrado)??;
    borrador.contenido.items = con
        .prepare("SELECT * FROM borrador_items WHERE borrador_id = ?1 ORDER BY posicion")?
        .query_and_then([borrador_id], leer_item)?
        .collect::<Result<_, _>>()?;
    borrador.cliente = borrador
        .contenido
        .cliente_id
        .as_deref()
        .map(|id| buscar_cliente(con, empresa_id, id))
        .transpose()?;
    Ok(borrador)
}

/// Sin cliente ni ítems: esos van en otras tablas.
fn leer_borrador(fila: &Row) -> Result<Borrador, ErrorAlmacen> {
    let estado: String = fila.get("estado")?;
    let fecha: Option<String> = fila.get("fecha")?;
    let descuento_global: Option<String> = fila.get("descuento_global")?;
    Ok(Borrador {
        id: fila.get("id")?,
        estado: Estado::desde_texto(&estado).ok_or_else(|| no_se_entiende("estado"))?,
        contenido: Contenido {
            cliente_id: fila.get("cliente_id")?,
            fecha: fecha.as_deref().map(leer_fecha).transpose()?,
            notas: fila.get("notas")?,
            descuento_global: descuento_global.as_deref().map(decimal).transpose()?,
            items: Vec::new(),
        },
        cliente: None,
        version: fila.get("version")?,
        creado_en: fila.get("creado_en")?,
        actualizado_en: fila.get("actualizado_en")?,
    })
}

fn leer_item(fila: &Row) -> Result<Item, ErrorAlmacen> {
    let tipo: Option<String> = fila.get("descuento_tipo")?;
    let valor: Option<String> = fila.get("descuento_valor")?;
    let descuento = match (tipo.as_deref(), valor.as_deref()) {
        (None, None) => None,
        (Some("porcentaje"), Some(valor)) => Some(Descuento::Porcentaje(decimal(valor)?)),
        (Some("monto"), Some(valor)) => Some(Descuento::Monto(decimal(valor)?)),
        _ => return Err(no_se_entiende("descuento")),
    };
    Ok(Item {
        descripcion: fila.get("descripcion")?,
        cantidad: decimal(&fila.get::<_, String>("cantidad")?)?,
        precio_unitario: decimal(&fila.get::<_, String>("precio_unitario")?)?,
        descuento,
        impuesto: fila.get("impuesto")?,
    })
}

fn decimal(texto: &str) -> Result<Decimal, ErrorAlmacen> {
    leer_decimal(texto).ok_or_else(|| no_se_entiende("decimal"))
}

/// `Date` se escribe como `2026-12-23`.
fn escribir_fecha(fecha: Date) -> String {
    fecha.to_string()
}

pub(crate) fn leer_fecha(texto: &str) -> Result<Date, ErrorAlmacen> {
    Date::parse(texto, format_description!("[year]-[month]-[day]"))
        .map_err(|_| no_se_entiende("fecha"))
}
