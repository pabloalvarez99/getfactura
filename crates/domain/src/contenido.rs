use rust_decimal::Decimal;
use time::Date;

use crate::calculo::{revisar_descuento_global, revisar_items};
use crate::texto::{limpiar_notas, quitar_invisibles};
use crate::{ErrorValidacion, Ficha, Perfil};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Descuento {
    Porcentaje(Decimal),
    Monto(Decimal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub descripcion: String,
    pub cantidad: Decimal,
    pub precio_unitario: Decimal,
    pub descuento: Option<Descuento>,
    /// Código de una regla del perfil.
    pub impuesto: String,
}

/// Lo que se edita de un borrador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contenido {
    pub cliente_id: Option<String>,
    pub fecha: Option<Date>,
    pub notas: String,
    pub descuento_global: Option<Decimal>,
    pub items: Vec<Item>,
}

/// Dato que falta para que el borrador quede completo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faltante {
    pub campo: &'static str,
    pub mensaje: String,
}

impl Contenido {
    /// Limpia los textos, revisa los límites e informa el primer error.
    pub fn validar(mut self, perfil: &Perfil) -> Result<Contenido, ErrorValidacion> {
        self.notas = limpiar_notas(&self.notas, 1000).map_err(|problema| {
            let mensaje = format!("El texto de las notas {problema}.");
            ErrorValidacion::nuevo("notas_invalidas", mensaje)
        })?;
        revisar_descuento_global(self.descuento_global)?;
        revisar_items(perfil, &self.items)?;
        for item in &mut self.items {
            item.descripcion = quitar_invisibles(&item.descripcion);
        }
        Ok(self)
    }
}

/// Lo que falta para pasar el borrador a completo.
pub fn faltantes(
    perfil: &Perfil,
    empresa: &Ficha,
    cliente: Option<&Ficha>,
    contenido: &Contenido,
) -> Vec<Faltante> {
    let nombres = &perfil.nombres;
    let mut revisiones = vec![
        (
            "cliente",
            cliente.is_none(),
            "elegir el cliente".to_string(),
        ),
        ("fecha", contenido.fecha.is_none(), "la fecha".to_string()),
        (
            "items",
            contenido.items.is_empty(),
            "agregar al menos un ítem".to_string(),
        ),
        (
            "empresa.actividad",
            empresa.actividad.is_empty(),
            format!("{} de la empresa", nombres.actividad),
        ),
        (
            "empresa.direccion",
            empresa.direccion.is_empty(),
            "la dirección de la empresa".to_string(),
        ),
        (
            "empresa.localidad",
            empresa.localidad.is_empty(),
            format!("{} de la empresa", nombres.localidad),
        ),
    ];
    if let Some(cliente) = cliente {
        revisiones.extend([
            (
                "cliente.actividad",
                cliente.actividad.is_empty(),
                format!("{} del cliente", nombres.actividad),
            ),
            (
                "cliente.direccion",
                cliente.direccion.is_empty(),
                "la dirección del cliente".to_string(),
            ),
            (
                "cliente.localidad",
                cliente.localidad.is_empty(),
                format!("{} del cliente", nombres.localidad),
            ),
        ]);
    }
    revisiones
        .into_iter()
        .filter(|(_, falta, _)| *falta)
        .map(|(campo, _, que)| Faltante {
            campo,
            mensaje: format!("Falta {que}."),
        })
        .collect()
}
